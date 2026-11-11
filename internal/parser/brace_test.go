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

// isIdent reports whether n is a name.
func isIdent(n ast.Node) bool {
	_, ok := n.(*ast.Ident)
	return ok
}
