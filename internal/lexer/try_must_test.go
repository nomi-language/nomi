package lexer

import (
	"testing"

	"github.com/nomi-language/nomi/internal/token"
)

// `try` and `must` are reserved words with tokens of their own, and a
// longer name that starts with one is an ordinary name.
func TestTryAndMustAreKeywords(t *testing.T) {
	for word, want := range map[string]token.TokenType{"try": token.TRY, "must": token.MUST} {
		tokens := Lex(word + " parse(text)")
		if tokens[0].Type != want || !IsReservedWord(word) || !IsKeyword(want) {
			t.Errorf("%s: got %s, reserved %v, want the keyword %s", word, tokens[0].Type, IsReservedWord(word), want)
		}
	}
	for _, name := range []string{"try_send", "option_from", "trying", "must_have", "mustard", "try?"} {
		tokens := Lex(name)
		if name == "try?" {
			// A reserved word takes no `?`: this is the keyword and an
			// ILLEGAL `?`.
			if tokens[0].Type != token.TRY || tokens[1].Type != token.ILLEGAL {
				t.Errorf("try?: got %v", tokens)
			}
			continue
		}
		if tokens[0].Type != token.IDENT || tokens[0].Lexeme != name {
			t.Errorf("%s: got %s %q, want an IDENT", name, tokens[0].Type, tokens[0].Lexeme)
		}
	}
}
