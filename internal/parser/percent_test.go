package parser

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// A percent literal parses to a PercentLit holding its text, `%` included,
// and under a minus to a Unary over one.
func TestPercentLiteral(t *testing.T) {
	for _, src := range []string{"250%", "12.5%", "1_000%"} {
		lit, ok := parseExpr(t, src).(*ast.PercentLit)
		if !ok || lit.Lexeme != src {
			t.Errorf("%q: got %#v, want a PercentLit of %q", src, parseExpr(t, src), src)
		}
	}
	u, ok := parseExpr(t, "-50%").(*ast.Unary)
	if !ok || u.Op != "-" {
		t.Fatalf("-50%%: got %T, want a Unary minus", parseExpr(t, "-50%"))
	}
	if lit, ok := u.Right.(*ast.PercentLit); !ok || lit.Lexeme != "50%" {
		t.Errorf("-50%%: the operand is %#v, want a PercentLit of 50%%", u.Right)
	}
	bin, ok := parseExpr(t, "price * 15%").(*ast.Binary)
	if !ok || bin.Op != "*" {
		t.Fatalf("price * 15%%: got %T, want a Binary", parseExpr(t, "price * 15%"))
	}
	if _, ok := bin.Right.(*ast.PercentLit); !ok {
		t.Errorf("price * 15%%: the right operand is %T, want a PercentLit", bin.Right)
	}
}

// A percent literal is a pattern at the top of an arm, under a minus, and in
// a tuple, a list and a payload, where a negated one holds the sign in its
// text as a negated decimal literal does.
func TestPercentLiteralPatterns(t *testing.T) {
	cases := []struct{ src, want string }{
		{"case x\n  50% -> 1\n  _ -> 0\nend", "50%"},
		{"case x\n  -25% -> 1\n  _ -> 0\nend", "-25%"},
		{"case x\n  (50%, _) -> 1\n  _ -> 0\nend", "50%"},
		{"case x\n  [-50%, _] -> 1\n  _ -> 0\nend", "-50%"},
		{"case x\n  Some(5%) -> 1\n  _ -> 0\nend", "5%"},
	}
	for _, c := range cases {
		var found []string
		ast.Inspect(parseExpr(t, c.src), func(n ast.Node) bool {
			if lit, ok := n.(*ast.PercentLit); ok {
				found = append(found, lit.Lexeme)
			}
			return true
		})
		if len(found) != 1 || found[0] != c.want {
			t.Errorf("%q: the percent patterns are %q, want [%s]", c.src, found, c.want)
		}
	}
}

// The number before a percent literal's `%` follows the Int and Float rule
// for `_` separators, and a `%` after a space, after an exponent or after a
// number in another base is no percent literal: each is an error that says
// why.
func TestPercentLiteralRefusals(t *testing.T) {
	cases := []struct{ src, want string }{
		{"x = 1__0%", `invalid percent literal "1__0%"`},
		{"x = case y\n    1_%  -> 1\n    _ -> 2\nend", `invalid percent literal "1_%"`},
		{"x = 250 % 2", "`%` is not an operator"},
		{"x = 1e3%", "a percent literal has no exponent"},
		{"x = 0xFF%", "a percent literal is written in base 10"},
	}
	for _, c := range cases {
		if err := parseError(t, c.src); !strings.Contains(err.Error(), c.want) {
			t.Errorf("Parse(%q): got %v, want an error containing %s", c.src, err, c.want)
		}
	}
}
