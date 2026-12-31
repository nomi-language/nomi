package parser

import (
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/token"
)

// ObserveSource is harvest.Source, which the external test package sets:
// internal/harvest imports this package.
var ObserveSource = func(text string, modules map[string]string) {}

// lex is lexer.Lex of a whole file that a test parses, which the harvest takes
// (internal/harvest).
func lex(src string) []token.Token {
	ObserveSource(src, nil)
	return lexer.Lex(src)
}
