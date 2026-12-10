package lsp

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

const typeBodyRenameSource = `struct Box<T>
    v: T

    fn get(b: Box<T>) -> T
        b.v
    end
end
`

// A generic type's parameter is one symbol in its fields and in the
// functions of its body: renaming it from its declaration, from a field
// or from a function edits each of the four places once.
func TestTypeBody_RenamingATypeParameterEditsTheBodysFunctions(t *testing.T) {
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(typeBodyRenameSource))
	fa := buildFile(nodes)
	for _, at := range []analysis.Pos{{Line: 1, Col: 12}, {Line: 2, Col: 8}, {Line: 4, Col: 19}, {Line: 4, Col: 26}} {
		sym := fa.SymbolAt(at)
		if sym == nil {
			t.Errorf("no symbol at %v", at)
			continue
		}
		target := sym
		if target.Resolved != nil {
			target = target.Resolved
		}
		edits := buildRenameEdits(fa, target, symbolIdentity(sym), "U")
		if len(edits) != 4 {
			t.Errorf("from %v: got %d edits, want 4 (the parameter, the field's type, the function's two uses): %+v", at, len(edits), edits)
		}
	}
}
