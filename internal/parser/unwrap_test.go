package parser

import (
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// `must` parses before every literal, so the formatter can drop the
// parentheses of `must (0d)` without changing what the source means. The
// checker refuses the result, since no literal is a Result or an Option.
func TestUnwrap_PrecedesEveryLiteral(t *testing.T) {
	for _, src := range []string{
		"must 1", "must 1.5", "must 0d", "must 'a'", `must "x"`, `must "x${y}"`, `must """x"""`,
		"must `raw`", `must Sql"x"`, "must Regex`x`",
	} {
		n := parseExpr(t, src)
		if c, ok := n.(*ast.Capture); ok {
			n = c.Body
		}
		if _, ok := n.(*ast.Unwrap); !ok {
			t.Errorf("%s: %T at the top, want an Unwrap", src, n)
		}
	}
}

// A `not` at the start of a line is a negation that starts a statement: a
// line that ends in a call ends its statement.
func TestUnwrap_DoesNotJoinLines(t *testing.T) {
	nodes := parse(t, "a = must f(x)\nnot done\n(g)\n")
	if len(nodes) != 3 {
		t.Fatalf("%d statements", len(nodes))
	}
	b, ok := nodes[0].(*ast.Binding)
	if !ok || tryShape(b.Value) != "(must f(x))" {
		t.Errorf("first statement: %#v", nodes[0])
	}
	if es, ok := nodes[1].(*ast.ExprStmt); !ok || tryShape(es.Expr) != "(not done)" {
		t.Errorf("second statement: %#v", nodes[1])
	}
}

// `&must Vector.get(v, &1)` is a capture whose body unwraps the call, not a
// partial application, so its `&1` stays the capture's parameter.
func TestUnwrap_CaptureBody(t *testing.T) {
	c, ok := parseExpr(t, "&must Vector.get(v, &1)").(*ast.Capture)
	if !ok {
		t.Fatalf("not a capture")
	}
	u, ok := c.Body.(*ast.Unwrap)
	if !ok || c.PartialCall() != nil {
		t.Fatalf("body: %#v", c.Body)
	}
	if _, param := u.Expr.(*ast.Call).Args[1].(*ast.PlaceholderParam); !param {
		t.Errorf("`&1` is not the capture's parameter")
	}
}

// A `case` arm whose body is a `must` or `try` ends at the end of its line,
// so the next arm's `.Variant{...}` or `.Variant(...)` pattern starts an arm
// rather than continuing the body as a field access.
func TestUnwrap_EndsACaseArmBeforeADotPattern(t *testing.T) {
	for _, word := range []string{"must", "try"} {
		for _, next := range []string{".B{x:}", ".B(x)", ".C"} {
			for _, gap := range []string{"\n", "\n\n"} {
				src := "case t\n    .A(n) ->\n        " + word + " Some(n)" + gap + "    " + next + " ->\n        x\nend\n"
				nodes, err := Parse(lexer.Lex(src))
				if err != nil {
					t.Errorf("%q: %v", src, err)
					continue
				}
				c, ok := nodes[0].(*ast.ExprStmt).Expr.(*ast.Case)
				if !ok {
					t.Errorf("%q: %T, want a case", src, nodes[0].(*ast.ExprStmt).Expr)
					continue
				}
				if len(c.Branches) != 2 {
					t.Errorf("%q: %d arms, want 2", src, len(c.Branches))
				}
			}
		}
	}
}
