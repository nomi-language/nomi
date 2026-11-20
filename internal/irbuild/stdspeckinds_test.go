package irbuild

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/std"
)

// TestStdSpecSpellingsAreTheirKinds holds each std spec row's stated kinds to
// the types std's declarations write.
//
// A row's validation compares spellings only (typeText), so it resolves no
// type and needs no other row admitted first. What the spelling stands for is
// checked here instead: the checker's type for each annotation std writes,
// projected with no gen (projectShared), must be the kind the row builds its
// def with. A row whose spelling matches std while its kind says something
// else (`zone: String` stored as an Int) fails here, and nowhere else.
func TestStdSpecSpellingsAreTheirKinds(t *testing.T) {
	lib := std.Load()
	checked := 0
	same := func(where string, fa *analysis.FileAnalysis, te ast.TypeExpr, want kind) {
		t.Helper()
		checked++
		got, recorded := fa.TypeExprTypes[te]
		if !recorded {
			t.Errorf("%s: the checker recorded no type for `%s`", where, typeText(te))
			return
		}
		if k := projectShared(got); k != want {
			t.Errorf("%s: std writes `%s`, which projects as %s; the row's kind is %s",
				where, typeText(te), k.nomi(), want.nomi())
		}
	}

	defs := stdStructDefs()
	for i := range stdStructSpecs {
		s := &stdStructSpecs[i]
		fa := lib.Files[strings.TrimPrefix(s.origin, "std/")]
		decl := stdStructDeclIn(fa, s)
		if decl == nil || len(decl.Fields) != len(s.fields) {
			t.Errorf("%s.%s: no declaration of the row's shape (TestStdStructSpecsMatchStdSource says why)", s.origin, s.nomi)
			continue
		}
		for j, f := range decl.Fields {
			same(s.origin+"."+s.nomi+"."+f.Name, fa, f.TypeAnnotation, s.fields[j].kindOf(defs))
		}
	}
	t.Logf("%d written types checked", checked)
}
