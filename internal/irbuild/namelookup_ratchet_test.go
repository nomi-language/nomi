package irbuild

import (
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"strings"
	"testing"
)

// The builder finds a declaration by the declaration the checker resolved,
// not by a name it spells again: a name looked up in this file's tables
// finds whatever this file binds it to, which is not always what the
// checker bound at the use (package doc, "Calls"). What still goes by name
// is counted here, and the counts only go down.
const (
	// maxNamedLookups is how many functions of this package find a
	// declaration from a name: those named `...Named` that take a string.
	maxNamedLookups = 13
	// maxNameTableReads is how many places read a name-keyed declaration
	// table by a name: `funcs[name]`, `types[name]`, `ifaces[name]`,
	// `onces[name]`.
	maxNameTableReads = 36
	// maxNameLookupCalls is how many calls reach a function in
	// nameLookups, which find a declaration from a name though their own
	// names do not say so.
	maxNameLookupCalls = 7
	// maxLookupTableReads is how many places read one of lookupTables by a
	// name: the generic templates, owner blocks, prelude anchors and block
	// imports, and the maps of a body's type scope.
	maxLookupTableReads = 29
	// maxUncheckedSynthesizedBodies is how many sites lower code the
	// checker never checked (calls of markUnchecked): madeIdent, which
	// every identifier the builder writes goes through.
	maxUncheckedSynthesizedBodies = 1
	// maxAnchorTableReads is how many places read one of anchorTables by a
	// name: a std declaration's representation found by its spelling.
	maxAnchorTableReads = 8
	// maxStdIndexReads is how many places read the std index by a spelling
	// (stdIndexTables) rather than by the identity a record carries
	// (`byID`, `byIface`).
	maxStdIndexReads = 36
	// maxIfaceNameLookupCalls is how many calls find an interface's def
	// from a name (ifaceNameLookups) rather than from the checker's record
	// of an impl block's interface (implBlockRecord) or of a type. The
	// classes left, by call:
	//
	//   - a bound's interface by its spelling: dictBoundIface's two
	//     callers and its two lookups (4);
	//   - a generic interface's template by name: ifaceTemplate at an
	//     impl header and in instimpl.go, and its own lookup (3);
	//   - the universal Debug of a type declared in a body, which has no
	//     record (FileBodies.BlockDebug): stdIfaceNamed at the impl
	//     header (1);
	//   - a checker-solved interface type projected by its name
	//     (projectStdIface) (1);
	//   - whether a name is shadowed, inside stdIfaceNamed and
	//     stdProgIfaceNamed and for a qualified call's bare owner
	//     (stdProgBareNames, stdProgBareConflict) (6).
	maxIfaceNameLookupCalls = 15
	// maxKindImports is how many calls translate a kind of another file's
	// gen into this gen's mirrors (kindImports).
	maxKindImports = 74
	// maxMirrorCacheWrites is how many places intern a mirror of another
	// file's declaration in this gen (mirrorCaches).
	maxMirrorCacheWrites = 5
)

// anchorTables are the name-keyed tables that bind a std or host
// declaration to its representation: a gen's std interface, generic struct
// and operator interface anchors, and a file's `host type`s and Go
// packages.
var anchorTables = map[string]bool{
	"stdIfaceByName": true,
	"genStructs":     true,
	"operAnchors":    true,
	"hostTypes":      true,
	"hostPkgs":       true,
}

// stdIndexTables are the std index's tables by spelling (`Owner.name`,
// `module.name`, `Type.name`) and a std gen's own `once`s by `Owner.name`.
var stdIndexTables = map[string]bool{
	"byType":   true,
	"byFile":   true,
	"byOnce":   true,
	"stdOnces": true,
}

// ifaceNameLookups are the functions that find an interface's def from
// its name in this gen's scope.
var ifaceNameLookups = map[string]bool{
	"ifaceNamed":        true,
	"stdIfaceNamed":     true,
	"stdProgIfaceNamed": true,
	"ifaceTemplate":     true,
	"dictBoundIface":    true,
}

// kindImports are the functions that translate a kind from the gen that
// declares it into a mirror in the asking gen.
var kindImports = map[string]bool{
	"importKind":          true,
	"importKinds":         true,
	"importNamed":         true,
	"importIfaceKind":     true,
	"importIfaceInstKind": true,
}

// mirrorCaches are the tables a gen interns its mirrors of other files'
// declarations in.
var mirrorCaches = map[string]bool{
	"foreignDefs":     true,
	"foreignIfaces":   true,
	"foreignInstDefs": true,
}

// nameLookups are the functions that take a spelled name and answer the
// declaration it names in the builder's own tables, whose names the
// `...Named` rule misses.
var nameLookups = map[string]bool{
	"ownerDecl":          true,
	"stdNameTaken":       true,
	"blockLocalTemplate": true,
}

// lookupTables are the name-keyed tables beside the four declaration
// tables: generic templates, inherent blocks by owner, prelude anchors,
// block imports, and a body's type scope (the `defs`, `imported`,
// `importedIfaces`, `templates` and `aliases` of a blockTypeDecls).
var lookupTables = map[string]bool{
	"genericTemplates": true,
	"ownerImpls":       true,
	"preludeByName":    true,
	"blockImports":     true,
	"defs":             true,
	"imported":         true,
	"importedIfaces":   true,
	"templates":        true,
	"aliases":          true,
}

// TestNameLookupsOnlyGoDown counts the builder's lookups of a declaration
// by a spelled name and fails when a count rises, or falls without its
// maximum following it.
func TestNameLookupsOnlyGoDown(t *testing.T) {
	entries, err := os.ReadDir(".")
	if err != nil {
		t.Fatal(err)
	}
	fset := token.NewFileSet()
	var named, reads, calls, lookupReads, unchecked []string
	var anchorReads, stdIndexReads, imports, mirrorWrites, ifaceLookups []string
	tables := map[string]bool{"funcs": true, "types": true, "ifaces": true, "onces": true}
	for _, e := range entries {
		name := e.Name()
		if e.IsDir() || !strings.HasSuffix(name, ".go") || strings.HasSuffix(name, "_test.go") {
			continue
		}
		file, err := parser.ParseFile(fset, name, nil, 0)
		if err != nil {
			t.Fatal(err)
		}
		ast.Inspect(file, func(n ast.Node) bool {
			switch n := n.(type) {
			case *ast.FuncDecl:
				if strings.HasSuffix(n.Name.Name, "Named") && takesString(n.Type) {
					named = append(named, name+": "+n.Name.Name)
				}
			case *ast.CallExpr:
				if sel, ok := n.Fun.(*ast.SelectorExpr); ok {
					switch {
					case sel.Sel.Name == "markUnchecked":
						unchecked = append(unchecked, fset.Position(n.Pos()).String())
					case nameLookups[sel.Sel.Name]:
						calls = append(calls, fset.Position(n.Pos()).String()+" "+sel.Sel.Name)
					case kindImports[sel.Sel.Name]:
						imports = append(imports, fset.Position(n.Pos()).String()+" "+sel.Sel.Name)
					case ifaceNameLookups[sel.Sel.Name]:
						ifaceLookups = append(ifaceLookups, fset.Position(n.Pos()).String()+" "+sel.Sel.Name)
					}
				}
			case *ast.AssignStmt:
				for _, lhs := range n.Lhs {
					if ix, ok := lhs.(*ast.IndexExpr); ok {
						if sel, ok := ix.X.(*ast.SelectorExpr); ok && mirrorCaches[sel.Sel.Name] {
							mirrorWrites = append(mirrorWrites, fset.Position(ix.Pos()).String()+" "+sel.Sel.Name)
						}
					}
				}
			case *ast.IndexExpr:
				if sel, ok := n.X.(*ast.SelectorExpr); ok {
					at := fset.Position(n.Pos()).String() + " " + sel.Sel.Name
					switch {
					case tables[sel.Sel.Name]:
						reads = append(reads, fset.Position(n.Pos()).String())
					case lookupTables[sel.Sel.Name]:
						lookupReads = append(lookupReads, at)
					case anchorTables[sel.Sel.Name]:
						anchorReads = append(anchorReads, at)
					case stdIndexTables[sel.Sel.Name]:
						stdIndexReads = append(stdIndexReads, at)
					}
				}
			}
			return true
		})
	}
	check := func(what string, got []string, max int, constant string) {
		switch {
		case len(got) > max:
			t.Errorf("%d %s, and at most %d may be: find the declaration by the one the checker resolved (the call's analysis.Callee, a reference's symbol), not by its name:\n  %s",
				len(got), what, max, strings.Join(got, "\n  "))
		case len(got) < max:
			t.Errorf("%d %s: lower %s to %d", len(got), what, constant, len(got))
		}
	}
	check("functions find a declaration from a name", named, maxNamedLookups, "maxNamedLookups")
	check("reads of a name-keyed declaration table", reads, maxNameTableReads, "maxNameTableReads")
	check("calls of a lookup by name (nameLookups)", calls, maxNameLookupCalls, "maxNameLookupCalls")
	check("reads of a name-keyed lookup table (lookupTables)", lookupReads, maxLookupTableReads, "maxLookupTableReads")
	check("sites lower code the checker never checked (markUnchecked)", unchecked, maxUncheckedSynthesizedBodies, "maxUncheckedSynthesizedBodies")
	check("reads of a std or host anchor by name (anchorTables)", anchorReads, maxAnchorTableReads, "maxAnchorTableReads")
	check("reads of the std index by spelling (stdIndexTables)", stdIndexReads, maxStdIndexReads, "maxStdIndexReads")
	check("calls that import another gen's kind (kindImports)", imports, maxKindImports, "maxKindImports")
	check("calls that find an interface by name (ifaceNameLookups)", ifaceLookups, maxIfaceNameLookupCalls, "maxIfaceNameLookupCalls")
	check("writes of a mirror cache (mirrorCaches)", mirrorWrites, maxMirrorCacheWrites, "maxMirrorCacheWrites")
}

func takesString(ft *ast.FuncType) bool {
	if ft.Params == nil {
		return false
	}
	for _, p := range ft.Params.List {
		if id, ok := p.Type.(*ast.Ident); ok && id.Name == "string" {
			return true
		}
	}
	return false
}
