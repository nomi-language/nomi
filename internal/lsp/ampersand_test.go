package lsp

import (
	"testing"

	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/token"
)

// A `&` reaches the editor as a syntax error that carries AmpersandCode, as
// a type error carries its code.
func TestParseDiagnostics_AnAmpersandCarriesItsCode(t *testing.T) {
	_, errs := parser.ParseAll(lexer.Lex("fn main()\n    f = &g(&1)\nend\n"))
	if len(errs) == 0 {
		t.Fatal("the parser accepts `&g(&1)`")
	}
	diags := parseErrorsToDiagnostics(errs)
	if len(diags) != 1 {
		t.Fatalf("got %d diagnostics, want 1: %+v", len(diags), diags)
	}
	d := diags[0]
	if d.Code == nil || d.Code.Value != token.AmpersandCode || d.Message != token.AmpersandProblem {
		t.Fatalf("got code %+v and message %q, want %q and %q", d.Code, d.Message, token.AmpersandCode, token.AmpersandProblem)
	}
}
