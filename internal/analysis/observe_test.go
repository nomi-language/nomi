package analysis

import (
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/token"
)

// ObserveSource is harvest.Source, which the external test package sets:
// internal/harvest imports this package.
var ObserveSource = func(text string, modules map[string]string) {}

// lex is lexer.Lex of a whole program that a test checks, which the harvest
// takes (internal/harvest). lexWith is of one with other modules in memory.
func lex(src string) []token.Token { return lexWith(src, nil) }

func lexWith(src string, modules map[string]string) []token.Token {
	ObserveSource(src, modules)
	return lexer.Lex(src)
}
