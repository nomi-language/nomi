package parser_test

import (
	"github.com/nomi-language/nomi/internal/harvest"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/token"
)

func init() {
	harvest.Start(harvest.Check)
	parser.ObserveSource = harvest.Source
}

// lex is lexer.Lex of a whole file that a test parses, which the harvest takes.
func lex(src string) []token.Token {
	harvest.Source(src, nil)
	return lexer.Lex(src)
}
