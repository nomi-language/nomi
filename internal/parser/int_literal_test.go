package parser

import (
	"errors"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// An Int is exact at any size, so an integer literal of any length is an
// IntLit, in every place a literal is read: an expression, a case arm's
// pattern, a nested pattern and a negative pattern. A value that fits int64
// is Value; a larger one is Big. A negative pattern is the negated value, so
// -9223372036854775808 is the int64 math.MinInt64.
func TestIntLiteralOfAnySize(t *testing.T) {
	cases := []struct {
		name, src, want string
		big             bool
	}{
		{"expression", "fn f() -> Int\n    186709961001538790100634132976990\nend", "186709961001538790100634132976990", true},
		{"underscores", "fn f() -> Int\n    9_223_372_036_854_775_808\nend", "9223372036854775808", true},
		{"the largest int64", "fn f() -> Int\n    9223372036854775807\nend", "9223372036854775807", false},
		{"hex", "fn f() -> Int\n    0xFFFFFFFFFFFFFFFFFF\nend", "4722366482869645213695", true},
		{"binary", "fn f() -> Int\n    0b11111111111111111111111111111111111111111111111111111111111111111\nend",
			"36893488147419103231", true},
		{"case arm", "fn f(n: Int) -> Int\n    case n\n        99999999999999999999 -> 1\n        _ -> 0\n    end\nend", "99999999999999999999", true},
		{"nested pattern", "fn f(p: (Int, Int)) -> Int\n    case p\n        (_, 99999999999999999999) -> 1\n        _ -> 0\n    end\nend", "99999999999999999999", true},
		{"negative pattern", "fn f(p: (Int, Int)) -> Int\n    case p\n        (_, -9223372036854775808) -> 1\n        _ -> 0\n    end\nend", "-9223372036854775808", false},
		{"negative pattern past int64", "fn f(n: Int) -> Int\n    case n\n        -9223372036854775809 -> 1\n        _ -> 0\n    end\nend", "-9223372036854775809", true},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			file, err := Parse(lexer.Lex(tc.src))
			if err != nil {
				t.Fatalf("the literal is rejected: %v", err)
			}
			var lits []*ast.IntLit
			for _, n := range file {
				ast.Inspect(n, func(n ast.Node) bool {
					if lit, ok := n.(*ast.IntLit); ok {
						lits = append(lits, lit)
					}
					return true
				})
			}
			var found *ast.IntLit
			for _, lit := range lits {
				if lit.Decimal() == tc.want {
					found = lit
				}
			}
			if found == nil {
				t.Fatalf("no literal of value %s among %d", tc.want, len(lits))
			}
			if (found.Big != nil) != tc.big {
				t.Errorf("Big set %v, want %v", found.Big != nil, tc.big)
			}
		})
	}
}

// A malformed literal is still reported as one.
func TestIntLiteralMalformed(t *testing.T) {
	err := parseError(t, "fn f() -> Int\n    0b1__1\nend")
	var pe ParseError
	if !errors.As(err, &pe) || pe.Message != `invalid integer "0b1__1"` {
		t.Errorf("error %v, want invalid integer \"0b1__1\"", err)
	}
}

// An integer literal is read in the base it is written in, and a zero that
// leads no other digit changes nothing.
func TestIntLiteralBases(t *testing.T) {
	for src, want := range map[string]int64{"0": 0, "0x1F": 31, "0b101": 5, "0o77": 63, "0O17": 15, "0o077": 63, "1_000": 1000} {
		file, err := Parse(lexer.Lex(src))
		if err != nil {
			t.Errorf("Parse(%q) rejects the literal: %v", src, err)
			continue
		}
		lit, ok := file[0].(*ast.ExprStmt).Expr.(*ast.IntLit)
		if !ok || lit.Value != want {
			t.Errorf("Parse(%q) = %+v, want the integer %d", src, lit, want)
		}
	}
}

// A number with a leading zero is one error, at the number, wherever a
// literal stands: in an expression and in every kind of pattern.
func TestLeadingZeroIsOneErrorAtTheNumber(t *testing.T) {
	const octal = "a number has no leading zeros: write `77`, or `0o77` for octal"
	cases := []struct {
		src, message string
		line, col    int
	}{
		{"fn f() -> Int\n    077\nend", octal, 2, 5},
		{"fn f() -> Int\n    -077\nend", octal, 2, 6},
		{"fn f() -> Int\n    1 + 077\nend", octal, 2, 9},
		{"fn f() -> List<Int>\n    [1, 077]\nend", octal, 2, 9},
		{"fn f() -> String\n    \"${077}\"\nend", octal, 2, 8},
		{"fn f() -> Date\n    Date.new(2026, 08, 5)\nend", "a number has no leading zeros: write `8`", 2, 20},
		{"fn f(n: Int = 077) -> Int\n    n\nend", octal, 1, 15},
		{"fn f(n: Int) -> Int\n    case n\n        077 -> 1\n        _ -> 0\n    end\nend", octal, 3, 9},
		{"fn f(n: Int) -> Int\n    case n\n        -077 -> 1\n        _ -> 0\n    end\nend", octal, 3, 10},
		{"fn f(n: Int) -> Int\n    case n\n        1 or 077 -> 1\n        _ -> 0\n    end\nend", octal, 3, 14},
		{"fn f(p: (Int, Int)) -> Int\n    case p\n        (_, -077) -> 1\n        _ -> 0\n    end\nend", octal, 3, 14},
		{"fn f(n: Int) -> Bool\n    n is 077\nend", octal, 2, 10},
	}
	for _, c := range cases {
		_, errs := ParseAll(lexer.Lex(c.src))
		if len(errs) != 1 {
			t.Errorf("ParseAll(%q): %d errors, want 1: %v", c.src, len(errs), errs)
			continue
		}
		var pe ParseError
		if !errors.As(errs[0], &pe) || pe.Message != c.message || pe.Line != c.line || pe.Col != c.col {
			t.Errorf("ParseAll(%q) = %v, want %q at %d:%d", c.src, errs[0], c.message, c.line, c.col)
		}
	}
}
