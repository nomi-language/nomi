package lexer

import (
	"testing"

	"github.com/nomi-language/nomi/internal/token"
)

// A name that does not start with an uppercase letter takes the one `?`
// right after it, whatever follows: `found?` is a name, never a try on
// `found`. A reserved word or a type name takes none, so its `?` is an
// ILLEGAL token, which the parser reports.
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
		{"found?", []token.Token{tok(token.IDENT, "found?"), tok(token.EOF, "")}},
		{"resp.body?", []token.Token{
			tok(token.IDENT, "resp"), tok(token.DOT, "."), tok(token.IDENT, "body?"), tok(token.EOF, ""),
		}},
		{"_?", []token.Token{tok(token.IDENT, "_?"), tok(token.EOF, "")}},
		// The name looks no further than its own `?`: a second one is
		// ILLEGAL.
		{"found??", []token.Token{tok(token.IDENT, "found?"), tok(token.ILLEGAL, "?"), tok(token.EOF, "")}},
		// After a parenthesis the `?` is ILLEGAL.
		{"(found)?", []token.Token{
			tok(token.LPAREN, "("), tok(token.IDENT, "found"), tok(token.RPAREN, ")"), tok(token.ILLEGAL, "?"), tok(token.EOF, ""),
		}},
		// A `?` followed by a name's character still ends the name.
		{"a?b", []token.Token{tok(token.IDENT, "a?"), tok(token.IDENT, "b"), tok(token.EOF, "")}},
		// A type name takes no `?`.
		{"Foo?", []token.Token{tok(token.TYPE_IDENT, "Foo"), tok(token.ILLEGAL, "?"), tok(token.EOF, "")}},
		// A reserved word stays a reserved word, and takes no `?`.
		{"end?", []token.Token{tok(token.END, "end"), tok(token.ILLEGAL, "?"), tok(token.EOF, "")}},
		{"then?", []token.Token{tok(token.THEN, "then"), tok(token.ILLEGAL, "?"), tok(token.EOF, "")}},
		{"self?", []token.Token{tok(token.SELF, "self"), tok(token.ILLEGAL, "?"), tok(token.EOF, "")}},
	}
	for _, tc := range cases {
		t.Run(tc.src, func(t *testing.T) {
			assertTokens(t, tc.src, tc.want)
		})
	}
}

// Every reserved word is read before a `?` could join it, and NameEnd,
// which other packages find a name's extent by, agrees.
func TestReservedWordsTakeNoQuestionMark(t *testing.T) {
	for _, word := range ReservedWords() {
		tokens := Lex(word + "?")
		if len(tokens) < 2 || tokens[0].Lexeme != word || tokens[1].Type != token.ILLEGAL {
			t.Errorf("%s?: got %v, want the reserved word and an ILLEGAL `?`", word, tokens)
		}
		if end := NameEnd(word+"?", 0, len(word)); end != len(word) {
			t.Errorf("NameEnd(%q) = %d, want %d", word+"?", end, len(word))
		}
	}
}
