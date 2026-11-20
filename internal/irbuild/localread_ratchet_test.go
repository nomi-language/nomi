package irbuild

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// maxLocalReadSites is how many distinct source sites of each known way a
// read's binding, found by its name, and the declaration the checker
// resolved the read to differ (verifyLocalRead, knownLocalReadClasses) the
// programs TestIRGolden_RecordsMatchTheVM runs reach. Each count only goes
// down. Every class's cause is in knownLocalReadClasses. A refinement
// rule's literal is read so only in std's own lowerings, which the census
// does not count, so the count is the same with the artifact cache empty,
// warm or off.
var maxLocalReadSites = map[localReadClass]int{
	localReadRefinementLiteral:     0,
	localReadDestructuredParameter: 0,
}

// localReadRatchet holds the local read census to maxLocalReadSites:
// every class knownLocalReadClasses lists.
func localReadRatchet() censusRatchet {
	r := censusRatchet{what: "local reads", held: map[string]bool{}, max: map[string]int{},
		fix: "read the binding the checker resolved"}
	for class := range knownLocalReadClasses {
		r.held[string(class)] = true
	}
	for class, n := range maxLocalReadSites {
		r.max[string(class)] = n
	}
	return r
}

// A callee's default lowered at a call site reads the callee's earlier
// parameter, and a recursive nested fn reads its own name in its body.
// Each read's binding is the declaration the checker resolved it to, so
// the program lowers with no class of difference listed.
func TestVerifyLocalRead_ADefaultAndANestedFnReadTheirDeclarations(t *testing.T) {
	path := filepath.Join(t.TempDir(), "main.nomi")
	src := `fn add(a: Int, b: Int = a + 1) -> Int
  a + b
end

fn main()
  fn count(n: Int) -> Int
    if n == 0 then 0 else count(n - 1) + 1
  end
  dbg add(2)
  dbg count(3)
end
`
	if err := os.WriteFile(path, []byte(src), 0o600); err != nil {
		t.Fatal(err)
	}
	p, err := Analyze(path)
	if err != nil {
		t.Fatalf("the front end rejects this, so the test checks nothing: %v", err)
	}
	saved := knownLocalReadClasses
	knownLocalReadClasses = map[localReadClass]string{}
	defer func() { knownLocalReadClasses = saved }()
	failure := func() (failure string) {
		defer func() {
			if r := recover(); r != nil {
				failure = fmt.Sprint(r)
			}
		}()
		if _, _, err := GenerateIR(p); err != nil {
			return err.Error()
		}
		return ""
	}()
	if failure != "" {
		t.Fatalf("the program does not lower with no class of difference listed: %s", failure)
	}
}

// maxSpellingResolutions is how many places of this package resolve a name
// by its spelling: calls of moduleScopeOf (the file a name binds in a
// file's module scope), of moduleScope (the same, a block's imports
// first) and of boundBySpelling (the builder's own bindings of a name).
// What a written name names is the checker's reference at it (identRef);
// the three value-name sites left are the fallbacks for an identifier the
// builder writes (scopeOfRef, namesLocal) and the bare callee
// ownModuleCall respells, and the rest resolve a type's qualifier written
// as a string (`json.Json` in a type, a dotted name). The count only goes
// down.
const maxSpellingResolutions = 16

// TestSpellingResolutionsOnlyGoDown counts the places that resolve a name
// by its spelling and fails when the count rises, or falls without its
// maximum following it.
func TestSpellingResolutionsOnlyGoDown(t *testing.T) {
	entries, err := os.ReadDir(".")
	if err != nil {
		t.Fatal(err)
	}
	resolvers := map[string]bool{"moduleScopeOf": true, "moduleScope": true, "boundBySpelling": true}
	fset := token.NewFileSet()
	var sites []string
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
			call, isCall := n.(*ast.CallExpr)
			if !isCall {
				return true
			}
			var callee string
			switch f := call.Fun.(type) {
			case *ast.Ident:
				callee = f.Name
			case *ast.SelectorExpr:
				callee = f.Sel.Name
			}
			if resolvers[callee] {
				sites = append(sites, fmt.Sprintf("%s: %s", fset.Position(call.Pos()), callee))
			}
			return true
		})
	}
	switch {
	case len(sites) > maxSpellingResolutions:
		t.Errorf("%d places resolve a name by its spelling, and at most %d may: read the checker's reference at the name (identRef):\n  %s",
			len(sites), maxSpellingResolutions, strings.Join(sites, "\n  "))
	case len(sites) < maxSpellingResolutions:
		t.Errorf("%d places resolve a name by its spelling: lower maxSpellingResolutions to %d", len(sites), len(sites))
	}
}
