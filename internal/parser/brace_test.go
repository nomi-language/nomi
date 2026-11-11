package parser

import (
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// A `{` where an expression starts opens a struct or a block by what
// follows it (braceOpensStruct, spec §3 *Braces*).
func TestBrace_StructOrBlock(t *testing.T) {
	for _, tc := range []struct{ src, want string }{
		{"q = {a: 1}", "struct"},
		{"q = {a:}", "struct"},
		{"q = {a:, b: 2}", "struct"},
		{"q = {\n    a: 1,\n    b: 2,\n}", "struct"},
		{"q = {\n    // first\n    a:,\n}", "struct"},
		{"q = {..p, a: 1}", "struct-update"},
		{"q = {a: f(x: 1), b: 2}", "struct"},
		{"q = {a: x == 1, b: y >= 2}", "struct"},
		{"q = {a: [1, 2], b: 1..=3}", "struct"},
		{"q = {a: \"x = ${y}\"}", "struct"},
		{"q = {f: if Some(n) = m { n } else { 0 }, g: 0}", "struct variant-pattern Some block block"},
		{"q = {a: Int = 1\n    a + 1\n}", "block"},
		{"q = {m: Map<String, Int> = %{}\n    m\n}", "block map"},
		{"q = {a: (Int, Int) = (1, 2)\n    a\n}", "block tuple"},
		{"q = {a}", "block"},
		{"q = {}", "block"},
		{"q = {f(a)}", "block"},
		{"q = {\n    a = 1\n    a\n}", "block"},
	} {
		wantKinds(t, tc.src, tc.want)
	}
}

// Where a block is the only reading, a `{` is a block whatever follows it.
func TestBrace_BodiesAreBlocks(t *testing.T) {
	nodes := parse(t, "fn f(a: Int) -> Int {a}\n")
	fn, ok := nodes[0].(*ast.FuncDef)
	if !ok {
		t.Fatalf("got %T, want a function", nodes[0])
	}
	if len(fn.Body.Stmts) != 1 {
		t.Fatalf("body = %#v, want a block of one statement", fn.Body)
	}
	if es, ok := fn.Body.Stmts[0].(*ast.ExprStmt); !ok || !isIdent(es.Expr) {
		t.Fatalf("body statement = %T, want the name `a`", fn.Body.Stmts[0])
	}
}

// A struct's arguments and patterns pun a field as `name:`, and a lambda,
// an arm and a call argument take a struct as any expression does.
func TestBrace_Puns(t *testing.T) {
	for _, src := range []string{
		"q = P{x:, y:}",
		"q = f({x:, y: 2})",
		"q = Response.json(body, status:)",
		"q = fn a -> {a:}",
		"q = case p {\n    P{x:, y: 0} -> x\n    {x:} -> x\n}",
		"{x:, y: b} = p",
		"q = &{x: &1, y: 7}",
	} {
		if _, err := Parse(lexer.Lex(src)); err != nil {
			t.Errorf("Parse(%q): %v", src, err)
		}
	}
	call := parseExpr(t, "f(status:)").(*ast.Call)
	arg := call.Args[0].(*ast.NamedArg)
	if id, ok := arg.Value.(*ast.Ident); !ok || id.Name != "status" {
		t.Fatalf("`status:` = %#v, want the name `status`", arg.Value)
	}
}

// The forms the brace replaced are errors whose help writes the new one.
func TestBrace_OldFormsAreErrors(t *testing.T) {
	for _, tc := range []struct{ src, want string }{
		{"q = .{a: 1}", "an anonymous struct is written with its brace alone"},
		{"fn f(p: .{a: Int}) -> Int { p.a }", "an anonymous struct is written with its brace alone"},
		{"q = case p {\n    .{a:} -> a\n}", "an anonymous struct is written with its brace alone"},
		{"q = P{a}", "a field is written `a: value`, or `a:` for `a: a`"},
		{"q = {a, b: 1}", "a field is written `a: value`, or `a:` for `a: a`"},
		{"q = case p {\n    P{a} -> a\n}", "a field is written `a: value`, or `a:` for `a: a`"},
		{"fn f(p: {}) -> Int { 1 }", "an anonymous struct has at least one field"},
	} {
		wantParseError(t, tc.src, tc.want)
	}
	_, err := Parse(lexer.Lex("q = P{a}"))
	pe, ok := err.(ParseError)
	if !ok || len(pe.Hints) != 1 || pe.Hints[0] != "write `P{a:}`" || pe.Fix == nil {
		t.Fatalf("P{a}: %#v, want the help `write P{a:}` and a fix", err)
	}
}

// Every field written as its name alone is reported in one pass: the parse
// reads each as the pun its fix writes and goes on, in a named or
// anonymous literal, a pattern and a destructure, two on one line or
// several in one statement. A `{x}` the parse only tried as a pattern
// (`if True {x}`) reports nothing.
func TestBrace_EveryBarePunInOnePass(t *testing.T) {
	src := `fn one(x: Int, y: Int) -> P {
    P{x, y}
}

fn two(x: Int, y: Int) -> P {
    a = P{
        x,
        y,
    }
    case a {
        P{x, y: _} -> P{x: 1, y}
    }
}

fn three(x: Int) -> Int {
    q = {x, y: 1}
    {x, y} = q
    if True {x} else {y}
}
`
	_, errs := ParseAll(lexer.Lex(src))
	type at struct {
		line, col int
		name      string
	}
	want := []at{{2, 7, "x"}, {2, 10, "y"}, {7, 9, "x"}, {8, 9, "y"}, {11, 11, "x"}, {11, 31, "y"}, {16, 10, "x"}, {17, 6, "x"}, {17, 9, "y"}}
	if len(errs) != len(want) {
		t.Fatalf("%d errors, want %d: %v", len(errs), len(want), errs)
	}
	for i, w := range want {
		e := errs[i]
		msg := "a field is written `" + w.name + ": value`, or `" + w.name + ":` for `" + w.name + ": " + w.name + "`"
		if e.Line != w.line || e.Col != w.col || e.Message != msg {
			t.Errorf("error %d: %d:%d %q, want %d:%d %q", i, e.Line, e.Col, e.Message, w.line, w.col, msg)
		}
	}
	// A strict parse stops at the first.
	_, err := Parse(lexer.Lex(src))
	if pe, ok := err.(ParseError); !ok || pe.Line != 2 || pe.Col != 7 {
		t.Fatalf("Parse: %v, want the error at 2:7", err)
	}
}

// isIdent reports whether n is a name.
func isIdent(n ast.Node) bool {
	_, ok := n.(*ast.Ident)
	return ok
}
