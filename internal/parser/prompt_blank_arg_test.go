package parser

import (
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// A bare `//!` line between two arguments of a call in an attached test is
// a blank line there, which means nothing between a list's items. The
// lexer emits no blank line after a comma in source, but the prompt's
// parser makes one of each bare `//!` line, so the argument list steps over
// it as every other list does. `nomi fmt` writes one beside an argument
// that is a pipeline over several lines.
func TestParse_PromptBlankLineBetweenArguments(t *testing.T) {
	src := "//! assert f(\n" +
		"//!     w,\n" +
		"//!\n" +
		"//!     Iter.from(1)\n" +
		"//!     |> Iter.take(3),\n" +
		"//!\n" +
		"//!     z,\n" +
		"//! ) == 1\n" +
		"pub fn f(a: Int, b: Int, c: Int) -> Int\n" +
		"    a\n" +
		"end\n"
	nodes, _, err := ParseFile(lexer.Lex(src))
	if err != nil {
		t.Fatalf("ParseFile: %v", err)
	}
	var tests []ast.AttachedTest
	for _, n := range nodes {
		tests = append(tests, ast.AttachedTestsOf(n)...)
	}
	if len(tests) != 1 || tests[0].Body == nil || len(tests[0].Body.Stmts) != 1 {
		t.Fatalf("want one attached test of one statement, got %d tests", len(tests))
	}
	var call *ast.Call
	ast.Inspect(tests[0].Body, func(n ast.Node) bool {
		if c, ok := n.(*ast.Call); ok && call == nil {
			call = c
		}
		return true
	})
	if call == nil || len(call.Args) != 3 {
		t.Fatalf("want a call of three arguments, got %#v", call)
	}
}
