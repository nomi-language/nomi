package lexer

import (
	"testing"

	"github.com/nomi-language/nomi/internal/token"
)

// A base-10 integer or float literal with no exponent and a `%` right after
// it is one PERCENT_LITERAL token with the `%` in it.
func TestPercentLiterals(t *testing.T) {
	for _, src := range []string{"250%", "12.5%", "1_000%", "0%", "0.5%"} {
		assertTokens(t, src, []token.Token{
			tok(token.PERCENT_LITERAL, src),
			tok(token.EOF, ""),
		})
	}
	// Under a minus the minus is its own token, as for every number.
	assertTokens(t, "-50%", []token.Token{
		tok(token.MINUS, "-"),
		tok(token.PERCENT_LITERAL, "50%"),
		tok(token.EOF, ""),
	})
	assertTokens(t, "x * 15%", []token.Token{
		tok(token.IDENT, "x"),
		tok(token.STAR, "*"),
		tok(token.PERCENT_LITERAL, "15%"),
		tok(token.EOF, ""),
	})
}

// A `%` after a space is the PERCENT token, which no operator spells, and so
// is a `%` after anything but a number.
func TestPercentAfterASpaceIsNoLiteral(t *testing.T) {
	assertTokens(t, "250 %", []token.Token{
		tok(token.INT, "250"),
		tok(token.PERCENT, "%"),
		tok(token.EOF, ""),
	})
	assertTokens(t, "a%{", []token.Token{
		tok(token.IDENT, "a"),
		tok(token.PERCENT, "%"),
		tok(token.LBRACE, "{"),
		tok(token.EOF, ""),
	})
	assertTokens(t, "(x)%[", []token.Token{
		tok(token.LPAREN, "("),
		tok(token.IDENT, "x"),
		tok(token.RPAREN, ")"),
		tok(token.PERCENT, "%"),
		tok(token.LBRACKET, "["),
		tok(token.EOF, ""),
	})
	assertTokens(t, "%{", []token.Token{
		tok(token.PERCENT, "%"),
		tok(token.LBRACE, "{"),
		tok(token.EOF, ""),
	})
}

// A `%` right after a number with an exponent, or after one in another base,
// makes one ILLEGAL token that says why it is no percent literal.
func TestPercentAfterANumberThatCannotBeOne(t *testing.T) {
	cases := []struct{ src, problem string }{
		{"1e3%", "a percent literal has no exponent: write the number in full before the `%`"},
		{"2.5E-1%", "a percent literal has no exponent: write the number in full before the `%`"},
		{"0x10%", "a percent literal is written in base 10, as in `250%`"},
		{"0b11%", "a percent literal is written in base 10, as in `250%`"},
		{"0o17%", "a percent literal is written in base 10, as in `250%`"},
	}
	for _, c := range cases {
		toks := Lex(c.src)
		if len(toks) != 2 || toks[0].Type != token.ILLEGAL || toks[0].Lexeme != c.src {
			t.Fatalf("Lex(%q) = %v, want one ILLEGAL token of the whole text", c.src, toks)
		}
		if toks[0].Problem != c.problem {
			t.Errorf("Lex(%q): the problem is %q, want %q", c.src, toks[0].Problem, c.problem)
		}
	}
}
