package analysis_test

import (
	"fmt"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

const captureTryDecls = `fn twice(n: Int) -> Result<Int, String>
    if n > 9 then Err("big") else Ok(n * 2)
end

fn half(n: Int) -> Option<Int>
    if Int.remainder(n, 2) == 0 then Some(n / 2) else None
end

fn load() -> Result<Int, String>
    Ok(3)
end

fn add(a: Int, b: Int) -> Result<Int, String>
    if b > 9 then Err("big") else Ok(a + b)
end

fn run(f: () -> Result<Int, String>) -> Result<Int, String>
    f()
end

fn each(f: (Int) -> Unit)
    f(1)
end

`

// A capture is a function written in place, so a `try` in its body leaves
// the capture, as one in a lambda's body leaves the lambda, and never the
// function around it. Each capture here is checked as its lambda twin is:
// to the same function type, with each `try` recorded as leaving a lambda,
// or to the same errors, codes included. A twin that is refused fails the
// test if it starts being admitted.
func TestCapture_TryLeavesTheCaptureAsALambdaDoes(t *testing.T) {
	const unitFn = "fn go()\n    %s\nend\n"
	const resultFn = "fn go() -> Result<Int, String>\n    %s\n    Ok(1)\nend\n"
	for _, tc := range []struct {
		name, enclosing, lambda, capture string
		// wantErr is the first error both twins report, "" when both are
		// admitted.
		wantErr string
	}{
		{"a Result, wrapped", unitFn,
			"Iter.map([1, 20], fn x -> Ok(try twice(x) + 1)) |> Iter.to_list() |> dbg",
			"Iter.map([1, 20], &Ok(try twice(&1) + 1)) |> Iter.to_list() |> dbg", ""},
		{"an Option, wrapped", unitFn,
			"Iter.map([2, 3], fn x -> Some(try half(x) + 1)) |> Iter.to_list() |> dbg",
			"Iter.map([2, 3], &Some(try half(&1) + 1)) |> Iter.to_list() |> dbg", ""},
		{"no parameters", unitFn,
			"dbg run(fn -> Ok(try load() + 1))",
			"dbg run(&Ok(try load() + 1))", ""},
		{"a partial's written argument", unitFn,
			"Iter.map([1, 20], fn x -> add(try load(), x)) |> Iter.to_list() |> dbg",
			"Iter.map([1, 20], &add(try load(), &1)) |> Iter.to_list() |> dbg", ""},
		{"a Result whose payload is the result", unitFn,
			"Iter.map([1, 20], fn x -> try twice(x)) |> Iter.to_list() |> dbg",
			"Iter.map([1, 20], &try twice(&1)) |> Iter.to_list() |> dbg",
			"`try` cannot propagate a Result out of a lambda whose result is Int: the lambda must produce a Result or an Option"},
		{"a Result whose payload is the result, in a function returning a Result", resultFn,
			"Iter.map([1, 20], fn x -> try twice(x)) |> Iter.to_list() |> dbg",
			"Iter.map([1, 20], &try twice(&1)) |> Iter.to_list() |> dbg",
			"`try` cannot propagate a Result out of a lambda whose result is Int: the lambda must produce a Result or an Option"},
		{"no parameters, the payload is the result", unitFn,
			"dbg run(fn -> try load())",
			"dbg run(&try load())",
			"`try` cannot propagate a Result out of a lambda whose result is Int: the lambda must produce a Result or an Option"},
		{"an Option where a Result is expected", unitFn,
			"f: (Int) -> Result<Int, String> = fn x -> Ok(try half(x))\n    dbg f(2)",
			"f: (Int) -> Result<Int, String> = &Ok(try half(&1))\n    dbg f(2)",
			"`try` on an Option cannot propagate out of a lambda whose result is Result<Int, String>: the lambda must produce an Option"},
		{"an error type the expected result does not carry", unitFn,
			"f: (Int) -> Result<Int, Int> = fn x -> Ok(try twice(x))\n    dbg f(2)",
			"f: (Int) -> Result<Int, Int> = &Ok(try twice(&1))\n    dbg f(2)",
			"inconsistent error types in `try` expressions: Int vs String"},
		{"a Unit result", unitFn,
			"each(fn x -> try twice(x))",
			"each(&try twice(&1))",
			"`try` cannot propagate a Result out of a lambda whose result is Int: the lambda must produce a Result or an Option"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lamFA, lamErrs := checkSourceWithStdlib(captureTryDecls + fmt.Sprintf(tc.enclosing, tc.lambda))
			capFA, capErrs := checkSourceWithStdlib(captureTryDecls + fmt.Sprintf(tc.enclosing, tc.capture))
			lamDiags, capDiags := codedDiags(lamErrs), codedDiags(capErrs)
			if !slices.Equal(lamDiags, capDiags) {
				t.Fatalf("the capture's errors differ from its lambda twin's:\ncapture: %q\nlambda:  %q", capDiags, lamDiags)
			}
			if tc.wantErr != "" {
				if len(capDiags) == 0 || !strings.HasPrefix(capDiags[0], "[] "+tc.wantErr) {
					t.Fatalf("errors = %q, want the first to read %q", capDiags, tc.wantErr)
				}
				return
			}
			expectNoStdlibErrors(t, capErrs)
			lamTy, capTy := onlyTypeOf[*ast.Lambda](t, lamFA), onlyTypeOf[*ast.Capture](t, capFA)
			if capTy != lamTy {
				t.Fatalf("the capture is %s, its lambda twin %s", capTy, lamTy)
			}
			for _, sym := range capFA.References {
				if sym != nil && sym.Kind == analysis.SymbolTryOp && sym.TryOp.Boundary != "lambda" {
					t.Fatalf("the `try` at %d:%d leaves %q, want the capture's lambda", sym.Pos.Line, sym.Pos.Col, sym.TryOp.Boundary)
				}
			}
		})
	}
}

// codedDiags is each error of errs, unused bindings aside, as its code and
// its text.
func codedDiags(errs []analysis.TypeError) []string {
	var out []string
	for _, e := range withoutUnusedBindingErrors(errs) {
		out = append(out, fmt.Sprintf("[%s] %s", e.Code, diagText(e)))
	}
	return out
}

// onlyTypeOf is the type the checker gave the one node of type N in fa.
func onlyTypeOf[N ast.Node](t *testing.T, fa *analysis.FileAnalysis) string {
	t.Helper()
	var got []string
	for n, ty := range fa.ExprTypes {
		if _, ok := n.(N); ok && ty != nil {
			got = append(got, ty.String())
		}
	}
	if len(got) != 1 {
		t.Fatalf("types of %T = %q, want one", *new(N), got)
	}
	return got[0]
}
