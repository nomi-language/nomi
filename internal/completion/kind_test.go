package completion

import (
	"go/ast"
	"go/parser"
	"go/token"
	"testing"
)

// Every Kind constant kind.go declares has a word, which the tour's editors
// show for it: kindWords holds as many kinds as kind.go declares, each
// with its own word.
func TestEveryKindHasAWord(t *testing.T) {
	f, err := parser.ParseFile(token.NewFileSet(), "kind.go", nil, 0)
	if err != nil {
		t.Fatal(err)
	}
	var declared []string
	for _, decl := range f.Decls {
		gen, ok := decl.(*ast.GenDecl)
		if !ok || gen.Tok != token.CONST {
			continue
		}
		for _, spec := range gen.Specs {
			vs := spec.(*ast.ValueSpec)
			if id, ok := vs.Type.(*ast.Ident); ok && id.Name == "Kind" {
				for _, name := range vs.Names {
					declared = append(declared, name.Name)
				}
			}
		}
	}
	if len(declared) != len(kindWords) {
		t.Errorf("kind.go declares %d kinds %v and kindWords words %d", len(declared), declared, len(kindWords))
	}
	seen := map[string]Kind{}
	for k, w := range kindWords {
		if w == "" {
			t.Errorf("kind %d has an empty word", k)
		}
		if other, dup := seen[w]; dup {
			t.Errorf("kinds %d and %d share the word %q", k, other, w)
		}
		seen[w] = k
	}
}
