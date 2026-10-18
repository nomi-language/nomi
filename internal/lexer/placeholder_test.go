package lexer

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/token"
)

// `&` and a number from 1 is one placeholder token; `&0` and a leading zero
// are errors that say how to write one, and a bare `&` and `&&` keep their
// own errors.
func TestPlaceholderTokens(t *testing.T) {
	assertTokens(t, "&1 + &12", []token.Token{
		tok(token.PLACEHOLDER, "&1"),
		tok(token.PLUS, "+"),
		tok(token.PLACEHOLDER, "&12"),
		tok(token.EOF, ""),
	})
	for _, src := range []string{"&0", "&01"} {
		toks := Lex(src)
		if toks[0].Type != token.ILLEGAL || !strings.Contains(toks[0].Problem, "numbered from 1") {
			t.Errorf("Lex(%q) = %v, want an ILLEGAL token saying a placeholder is numbered from 1", src, toks[0])
		}
	}
	if toks := Lex("a && b"); toks[1].Type != token.ILLEGAL || !strings.Contains(toks[1].Problem, "a and b") {
		t.Errorf("`&&` lexes as %v, want its own error", toks[1])
	}
	if toks := Lex("& x"); toks[0].Type != token.ILLEGAL || toks[0].Lexeme != "&" {
		t.Errorf("a bare `&` lexes as %v, want ILLEGAL", toks[0])
	}
}
