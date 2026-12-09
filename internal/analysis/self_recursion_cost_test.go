package analysis

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// The unconditional-recursion rule answers mayCall and mayExit once per
// node. mustCall asks both of every operand it passes, and each answer
// walks the operand's subtree, so a chain of n operators or n nested `if`s
// cost n² node visits: a 20000-term string concatenation spent seconds here.
func TestSelfRecursion_VisitsEachNodeOnce(t *testing.T) {
	const n = 2000
	for _, tc := range []struct{ name, body string }{
		{"a concatenation", `"a"` + strings.Repeat(` + "a"`, n)},
		{"a sum", "1" + strings.Repeat(" + 1", n)},
		{"nested ifs", strings.Repeat("if True then ", 200) + "1" + strings.Repeat(" else 2", 200)},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := "fn f() -> Int\n  _x = " + tc.body + "\n  f()\nend\n"
			fa, _ := checkSourceWithModules(t, src, nil)
			sym := fa.ModuleScope.Lookup("f")
			fn, ok := sym.Node.(*ast.FuncDef)
			if !ok {
				t.Fatalf("no fn f: %#v", sym)
			}
			r := &selfRecursion{fa: fa, decl: fn, name: fn.Name, params: fn.Params, body: fn.Body, owner: fn.Name, certain: true, origin: true}
			(&fileRecursion{funcs: map[ast.Node]*selfRecursion{}}).add(r)
			if _, ok := r.summary().has(callFact{callee: r, args: identityArgs(0)}); !ok {
				t.Fatal("f calls itself on every path and the rule does not see it")
			}
			nodes := 0
			var count func(ast.Node)
			count = func(x ast.Node) {
				nodes++
				ast.Children(x, count)
			}
			count(fn.Body)
			if r.walked > 2*nodes {
				t.Errorf("%d answers computed for %d nodes", r.walked, nodes)
			}
		})
	}
}

// Each function's summary is computed once for its file, so a function that
// calls the next one twice, down a chain of n, is walked once and not 2ⁿ
// times, and a cycle through n functions carries one fact per function, not
// one per function it passes. The rule panics past its budget, so work that
// grows without limit fails here at once.
func TestSelfRecursion_EachBodyIsWalkedOnce(t *testing.T) {
	const n = 1000
	for _, tc := range []struct {
		name  string
		last  string // the last function's body
		calls int    // how many times each function calls the next
		want  []string
	}{
		{"a chain that returns", "x", 2, nil},
		{"a cycle", "f0(x)", 1, []string{"f0 calls f1, which calls f2"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var src strings.Builder
			for i := range n - 1 {
				fmt.Fprintf(&src, "fn f%d(x: Int) -> Int\n", i)
				for range tc.calls - 1 {
					fmt.Fprintf(&src, "    _ = f%d(x)\n", i+1)
				}
				fmt.Fprintf(&src, "    f%d(x)\nend\n\n", i+1)
			}
			fmt.Fprintf(&src, "fn f%d(x: Int) -> Int\n    %s\nend\n", n-1, tc.last)
			fa, _ := checkSourceWithModules(t, src.String(), nil)
			nodes := 0
			var count func(ast.Node)
			count = func(x ast.Node) {
				nodes++
				ast.Children(x, count)
			}
			file := &fileRecursion{funcs: map[ast.Node]*selfRecursion{}}
			for i := range n {
				fn, ok := fa.ModuleScope.Lookup(fmt.Sprintf("f%d", i)).Node.(*ast.FuncDef)
				if !ok {
					t.Fatalf("no fn f%d", i)
				}
				count(fn.Body)
				file.add(&selfRecursion{fa: fa, decl: fn, name: fn.Name, params: fn.Params, body: fn.Body,
					owner: fn.Name, line: fn.Line, col: fn.Col, certain: true, origin: true})
			}
			file.budget = 4 * nodes
			errs := file.report()
			if len(errs) != len(tc.want) {
				t.Fatalf("%d errors, want %d: %v", len(errs), len(tc.want), errs)
			}
			for i, e := range errs {
				if !strings.HasPrefix(e.Message, tc.want[i]) || e.Code != UnconditionalRecursionCode {
					t.Errorf("error %q (%s), want one starting %q", e.Message, e.Code, tc.want[i])
				}
			}
			t.Logf("%d steps for %d nodes", file.work, nodes)
		})
	}
}
