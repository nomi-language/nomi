package lexer

import (
	"testing"

	"github.com/nomi-language/nomi/internal/token"
)

// A lowercase name takes one `?` at its end when the character after it is
// not another `?`: the name of a function that returns Bool.
func TestQuestionMarkName(t *testing.T) {
	cases := []struct {
		src  string
		want []token.Token
	}{
		// The `?` is the name's.
		{"empty?", []token.Token{tok(token.IDENT, "empty?"), tok(token.EOF, "")}},
		{"empty?(xs)", []token.Token{
			tok(token.IDENT, "empty?"), tok(token.LPAREN, "("), tok(token.IDENT, "xs"), tok(token.RPAREN, ")"), tok(token.EOF, ""),
		}},
		{"List.empty?", []token.Token{
			tok(token.TYPE_IDENT, "List"), tok(token.DOT, "."), tok(token.IDENT, "empty?"), tok(token.EOF, ""),
		}},
		// `??` after a name is the try operator, not part of it.
		{"found??", []token.Token{tok(token.IDENT, "found"), tok(token.QUESTION, "??"), tok(token.EOF, "")}},
		// A `?` followed by a name's character still ends the name.
		{"a?b", []token.Token{tok(token.IDENT, "a?"), tok(token.IDENT, "b"), tok(token.EOF, "")}},
		// A type name takes no `?`: it is a lone `?`, which is no operator.
		{"Foo?", []token.Token{tok(token.TYPE_IDENT, "Foo"), tok(token.ILLEGAL, "?"), tok(token.EOF, "")}},
		// A keyword stays a keyword, and its `?` is a lone one.
		{"end?", []token.Token{tok(token.END, "end"), tok(token.ILLEGAL, "?"), tok(token.EOF, "")}},
	}
	for _, tc := range cases {
		t.Run(tc.src, func(t *testing.T) {
			assertTokens(t, tc.src, tc.want)
		})
	}
}
