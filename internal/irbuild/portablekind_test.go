package irbuild

import (
	goast "go/ast"
	"go/parser"
	"go/token"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// TestEveryKindHasAStableSpelling spells a kind of every tag native.go
// declares twice, each time from new defs for the same declarations, and
// requires the two spellings to be equal and to hold no address. A key
// built from an address names a different symbol in each process, so
// modules encoded apart stop linking and a kept program stops matching
// (internal/irbuild package doc, "Linkage names"). The tags are read from
// native.go's source, so a tag added there with no row here fails.
func TestEveryKindHasAStableSpelling(t *testing.T) {
	point := &ast.StructDef{Name: "Point"}
	shape := &ast.InterfaceDef{Name: "Shape"}
	pick := &ast.FuncDef{Name: "pick"}
	defer holdDeclKeys(map[ast.Node]declName{
		point: {module: "app", path: "Point"},
		shape: {module: "app", path: "Shape"},
		pick:  {module: "app", path: "pick"},
	})()
	comp := func(nomi string, parts ...kind) *compKind { return &compKind{nomi: nomi, parts: parts} }
	// Each row builds its kind from new defs on every call.
	rows := map[string]func() kind{
		"tagInvalid": func() kind { return kindInvalid },
		"tagUnit":    func() kind { return kindUnit },
		"tagInt":     func() kind { return kindInt },
		"tagFloat":   func() kind { return kindFloat },
		"tagString":  func() kind { return kindString },
		"tagBool":    func() kind { return kindBool },
		"tagNever":   func() kind { return kindNever },
		"tagNamed":   func() kind { return named(&typeDef{nomi: "Point", decl: point}) },
		"tagIface":   func() kind { return kind{tag: tagIface, iface: &ifaceDef{nomi: "Shape", decl: shape}} },
		"tagTypeParam": func() kind {
			return typeParamKind(&typeParamDef{nomi: "T", decl: pick})
		},
		"tagFunc": func() kind {
			return kind{tag: tagFunc, comp: comp("(Int) -> Point", kindInt, named(&typeDef{decl: point}))}
		},
		"tagList":  func() kind { return kind{tag: tagList, comp: comp("List<Point>", named(&typeDef{decl: point}))} },
		"tagTuple": func() kind { return kind{tag: tagTuple, comp: comp("(Int, String)", kindInt, kindString)} },
		"tagAnonStruct": func() kind {
			c := comp("{x: Int}", kindInt)
			c.names = []string{"x"}
			return kind{tag: tagAnonStruct, comp: c}
		},
		"tagMap": func() kind {
			return kind{tag: tagMap, comp: comp("Map<String, Point>", kindString, named(&typeDef{decl: point}))}
		},
		"tagSeq": func() kind { return kind{tag: tagSeq, comp: comp("Iter<Point>", named(&typeDef{decl: point}))} },
	}
	tags := kindTagsInSource(t)
	if len(tags) < 10 {
		t.Fatalf("found %d kind tags in native.go (%v), fewer than it declares: the scan is broken", len(tags), tags)
	}
	for _, tag := range tags {
		row, ok := rows[tag]
		if !ok {
			t.Errorf("%s has no row: add one that builds a kind of it, and give writePortableKind a spelling for it from its declaration", tag)
			continue
		}
		first, second := portableArgsKey([]kind{row()}), portableArgsKey([]kind{row()})
		if first != second || strings.Contains(first, "0x") {
			t.Errorf("%s spells as %q and, from new defs for the same declarations, %q: a kind's spelling must come from its declarations, never an address", tag, first, second)
		}
	}
}

// TestADeclarationNoLoweringHoldsHasNoSpelling: writeDeclKey refuses a
// declaration that is neither std's nor held by a lowering, since the only
// spelling it has is an address.
func TestADeclarationNoLoweringHoldsHasNoSpelling(t *testing.T) {
	defer func() {
		r := recover()
		msg, _ := r.(string)
		if !strings.Contains(msg, "no lowering holds a linkage path for the StructDef declared at line 7") {
			t.Fatalf("writeDeclKey answered an unheld declaration with %v, want a panic naming it", r)
		}
	}()
	key := declKey(&ast.StructDef{Name: "Loose", Line: 7})
	t.Fatalf("writeDeclKey spelled an unheld declaration as %q", key)
}

// kindTagsInSource is the name of every tag constant native.go declares:
// the const block that declares tagInvalid.
func kindTagsInSource(t *testing.T) []string {
	t.Helper()
	f, err := parser.ParseFile(token.NewFileSet(), "native.go", nil, parser.SkipObjectResolution)
	if err != nil {
		t.Fatal(err)
	}
	for _, decl := range f.Decls {
		gd, ok := decl.(*goast.GenDecl)
		if !ok || gd.Tok != token.CONST {
			continue
		}
		var names []string
		for _, spec := range gd.Specs {
			for _, n := range spec.(*goast.ValueSpec).Names {
				names = append(names, n.Name)
			}
		}
		if len(names) > 0 && names[0] == "tagInvalid" {
			return names
		}
	}
	t.Fatal("native.go declares no const block that starts with tagInvalid")
	return nil
}
