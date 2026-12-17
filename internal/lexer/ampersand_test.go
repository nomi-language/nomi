package lexer

import (
	"testing"

	"github.com/nomi-language/nomi/internal/token"
)

// A `&` in code that starts no `&&&` or `&&` is one ILLEGAL token, with an
// `&1`'s digits in it, that says how to pass a function and carries
// AmpersandCode. A `&` in a string or a comment is text.
func TestAmpersand_EachIsOneErrorToken(t *testing.T) {
	cases := []struct {
		src     string
		lexemes []string
	}{
		{"&f(&1)", []string{"&", "&1"}},
		{"&(&12 + 1)", []string{"&", "&12"}},
		{"xs & ys", []string{"&"}},
		{"&Point{x: &1, y: &2}", []string{"&", "&1", "&2"}},
		{`s = "a & b" // & here`, nil},
		{"&&& 1", nil},
	}
	for _, tc := range cases {
		var got []string
		for _, tok := range Lex(tc.src) {
			if tok.Type != token.ILLEGAL {
				continue
			}
			if tok.Problem != token.AmpersandProblem || tok.Code != token.AmpersandCode {
				t.Errorf("Lex(%q): ILLEGAL %q has problem %q and code %q", tc.src, tok.Lexeme, tok.Problem, tok.Code)
			}
			got = append(got, tok.Lexeme)
		}
		if len(got) != len(tc.lexemes) {
			t.Errorf("Lex(%q): error tokens %q, want %q", tc.src, got, tc.lexemes)
			continue
		}
		for i := range got {
			if got[i] != tc.lexemes[i] {
				t.Errorf("Lex(%q): error tokens %q, want %q", tc.src, got, tc.lexemes)
				break
			}
		}
	}
}
