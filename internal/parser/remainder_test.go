package parser

import (
	"errors"
	"testing"

	"github.com/nomi-language/nomi/internal/lexer"
)

// Nomi has no `%` operator. A `%` written as another language's remainder
// operator, after an operand, at the start of a line below one, or where an
// expression starts, is one error at the `%` that names the functions. A
// `%` in a string or a comment is text.
func TestPercentIsNotAnOperator(t *testing.T) {
	const want = "`%` is not an operator: write `Int.remainder(a, b)`, or `Int.modulo(a, b)` for a result that takes the divisor's sign"
	for _, c := range []struct {
		name, src string
		line, col int
	}{
		{"a binding", "fn f(a: Int) -> Int\n    x = a % 2\n    x\nend", 2, 11},
		{"an argument", "fn f(a: Int) -> Int\n    g(a % 2, 1)\nend", 2, 9},
		{"no spaces", "fn f(a: Int) -> Int\n    a%2\nend", 2, 6},
		{"two numbers with no spaces", "fn f() -> Int\n    7%3\nend", 2, 6},
		{"a number and a name with no spaces", "fn f(a: Int) -> Int\n    7%a\nend", 2, 6},
		{"a number and a group with no spaces", "fn f(a: Int) -> Int\n    10%(a + 1)\nend", 2, 7},
		{"after a call", "fn f?(a: Int) -> Bool\n    g(a) % 2 == 0\nend", 2, 10},
		{"in a lambda", "fn f(xs: List<Int>) -> List<Int>\n    xs |> Iter.filter(fn n -> n % 2 == 0)\nend", 2, 33},
		{"in an interpolation", "fn f(a: Int) -> String\n    \"${a % 2}\"\nend", 2, 10},
		{"a compound assignment", "fn f(a: Int) -> Int\n    a %= 2\n    a\nend", 2, 7},
		{"starting a line", "fn f(a: Int) -> Int\n    x = a\n        % 2\n    x\nend", 3, 9},
		{"with no left operand", "fn f() -> Int\n    x = % 2\n    x\nend", 2, 9},
		{"a subtests stage", "fn f()\n  x |> subtests % 2\nend", 2, 17},
	} {
		t.Run(c.name, func(t *testing.T) {
			_, err := Parse(lexer.Lex(c.src))
			if err == nil {
				t.Fatalf("Parse(%q): the parser accepts it, want %q", c.src, want)
			}
			var pe ParseError
			if !errors.As(err, &pe) {
				t.Fatalf("error is %T (%v), want ParseError", err, err)
			}
			if pe.Message != want {
				t.Errorf("message %q, want %q", pe.Message, want)
			}
			if pe.Line != c.line || pe.Col != c.col {
				t.Errorf("error at %d:%d, want %d:%d (the `%%`)", pe.Line, pe.Col, c.line, c.col)
			}
		})
	}
	for _, src := range []string{
		"fn f() -> String\n    \"50% off\"\nend",
		"fn f() -> Int\n    // 7 % 2 is no operator\n    1\nend",
		"fn f(a: Int) -> Int\n    Int.remainder(a, 2)\nend",
	} {
		if _, err := Parse(lexer.Lex(src)); err != nil {
			t.Errorf("Parse(%q): %v", src, err)
		}
	}
}
