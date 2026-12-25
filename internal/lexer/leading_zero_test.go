package lexer

import (
	"testing"

	"github.com/nomi-language/nomi/internal/token"
)

// A number that starts with a zero and another digit is one ILLEGAL token of
// the whole literal. Its problem names the number without the zeros, and the
// `0o` form of an integer whose digits can be octal.
func TestLeadingZeros(t *testing.T) {
	cases := []struct{ src, write string }{
		{"077", "`77`, or `0o77` for octal"},
		{"010", "`10`, or `0o10` for octal"},
		{"007", "`7`, or `0o7` for octal"},
		{"00", "`0`, or `0o0` for octal"},
		{"08", "`8`"},
		{"0189", "`189`"},
		{"0_77", "`77`, or `0o77` for octal"},
		{"0_8", "`8`"},
		{"01_000", "`1000`, or `0o1000` for octal"},
		{"007.5", "`7.5`"},
		{"00.5", "`0.5`"},
		{"00e1", "`0e1`"},
		{"01e5", "`1e5`"},
		{"010d", "`10d`"},
		{"00.50d", "`0.50d`"},
		{"05%", "`5%`"},
		{"00%", "`0%`"},
	}
	for _, c := range cases {
		toks := Lex(c.src)
		if len(toks) != 2 || toks[0].Type != token.ILLEGAL || toks[0].Lexeme != c.src {
			t.Errorf("Lex(%q) = %v, want one ILLEGAL token of the whole text", c.src, toks)
			continue
		}
		if want := "a number has no leading zeros: write " + c.write; toks[0].Problem != want {
			t.Errorf("Lex(%q): the problem is %q, want %q", c.src, toks[0].Problem, want)
		}
	}
}

// A lone zero, a zero before a `.`, an exponent or a suffix, a base prefix,
// and a zero anywhere but at the start are no leading zeros.
func TestZerosThatDoNotLead(t *testing.T) {
	cases := []struct {
		src string
		typ token.TokenType
	}{
		{"0", token.INT},
		{"100", token.INT},
		{"1_000", token.INT},
		{"0x1F", token.INT},
		{"0X01", token.INT},
		{"0b0101", token.INT},
		{"0o077", token.INT},
		{"0.5", token.FLOAT},
		{"0.05", token.FLOAT},
		{"0e0", token.FLOAT},
		{"0E5", token.FLOAT},
		{"1e05", token.FLOAT},
		{"0d", token.DECIMAL},
		{"0.50d", token.DECIMAL},
		{"0%", token.PERCENT_LITERAL},
		{"0.5%", token.PERCENT_LITERAL},
	}
	for _, c := range cases {
		assertTokens(t, c.src, []token.Token{tok(c.typ, c.src), tok(token.EOF, "")})
	}
}
