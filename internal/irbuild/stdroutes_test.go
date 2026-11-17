package irbuild

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/std"
)

// TestEveryStdRouteNamesAStdFunction: every std function the builder
// lowers by a route of its own (stdRoutes, testingCheck) is one a std
// module declares, read from the checker's definitions of that module, so
// a renamed or moved std function fails here instead of reaching the
// general call route.
func TestEveryStdRouteNamesAStdFunction(t *testing.T) {
	lib := std.All()
	declared := map[analysis.StdFunc]bool{}
	for _, fa := range lib.Files {
		if fa == nil {
			continue
		}
		for _, sym := range fa.Definitions {
			if sym != nil && sym.Kind == analysis.SymbolFunction {
				declared[analysis.StdFunc{Module: fa.Origin, Owner: sym.OwningType, Name: sym.Name}] = true
			}
		}
	}
	if len(declared) == 0 {
		t.Fatal("read no std function definitions, so this test checks nothing")
	}
	keys := []analysis.StdFunc{testingCheck}
	for id := range stdRoutes {
		keys = append(keys, id)
	}
	for _, id := range keys {
		if !declared[id] {
			t.Errorf("the builder routes %+v, which no std module declares", id)
		}
	}
}
