package analysis_test

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/harvest"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/token"
)

func init() {
	harvest.Start(harvest.Check)
	analysis.ObserveSource = harvest.Source
}

// lex is lexer.Lex of a whole program that a test checks, which the harvest
// takes. lexWith is of one with other modules in memory, by their paths, and
// lexAt of one on disk, by its entry's path.
func lex(src string) []token.Token { return lexWith(src, nil) }

func lexWith(src string, modules map[string]string) []token.Token {
	harvest.Source(src, modules)
	return lexer.Lex(src)
}

func lexAt(path, src string) []token.Token {
	harvest.File(path, src)
	return lexer.Lex(src)
}
