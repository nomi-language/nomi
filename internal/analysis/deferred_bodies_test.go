package analysis

import (
	"errors"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// TestCheckDeferredBodies_TestsGoWhereTheSourceHasThem holds a stdlib
// module built from its interface (BuildStdDeclarations), its bodies then
// grafted and checked (GraftBodies, CheckDeferredBodies), to the same
// module built from its source and checked as std.Load checks it, by the
// whole dump. The module declares a subtype, whose impl the synthesis
// appends after the module's own nodes, and a test after its declarations,
// which the interface does not hold: the deferred check walks and checks
// the test before the synthesized impl, as the build from source does, so
// the module scope's children and the diagnostics come in one order. The
// stdlib here is the module and an empty prelude, so the module has
// diagnostics (no Option, no Bool), which the dumps compare too.
func TestCheckDeferredBodies_TestsGoWhereTheSourceHasThem(t *testing.T) {
	sources := map[string]string{
		"prelude": "",
		"m": `pub subtype Small Int
    when fn n -> n
end

test "a small"
    s: Small = must Small.option_from(1)
    assert s
end
`,
	}
	parse := func(name string) []ast.Node {
		nodes, errs := parser.ParseWithRecovery(lexer.Lex(sources[name]))
		nodes = ast.LowerTypeBodies(nodes)
		if len(errs) > 0 {
			t.Fatalf("std/%s does not parse: %v", name, errs)
		}
		return nodes
	}
	ifaces := map[string][]ast.Node{}
	loader := func(fromInterfaces bool) FileLoader {
		return func(_ string, path []string) ([]ast.Node, error) {
			if len(path) > 1 && path[0] == "std" {
				path = path[1:]
			}
			if _, ok := sources[path[0]]; len(path) != 1 || !ok {
				return nil, errors.New("no such module")
			}
			nodes := parse(path[0])
			if !fromInterfaces {
				return nodes, nil
			}
			ifaces[path[0]] = ExtractInterface("std/"+path[0], "", nodes).Nodes
			return ifaces[path[0]], nil
		}
	}
	entry := func() []ast.Node {
		var out []ast.Node
		for i, name := range []string{"m", "prelude"} {
			out = append(out, &ast.ImportStmt{Line: i + 1, Col: 1, ModulePath: []ast.Node{
				&ast.Ident{Name: "std", Line: i + 1, Col: 8},
				&ast.Ident{Name: name, Line: i + 1, Col: 12},
			}})
		}
		return out
	}

	_, full, fullNodes := BuildProjectWithCache(entry(), nil, nil, nil, "", loader(false))
	var wantErrs []TypeError
	for _, key := range []string{"std/m", "std/prelude"} {
		errs := append([]TypeError(nil), full[key].TypeErrors...)
		errs = append(errs, CheckTypes(full[key], fullNodes[key])...)
		if key == "std/m" {
			wantErrs = errs
		}
	}
	lazy, lazyNodes := BuildStdDeclarations(entry(), loader(true))
	fa := lazy["std/m"]
	if fa == nil || full["std/m"] == nil {
		t.Fatal("std/m was not built")
	}
	tests, err := GraftBodies(ifaces["m"], parse("m"))
	if err != nil {
		t.Fatal(err)
	}
	if len(tests) != 1 {
		t.Fatalf("the source has %d test declarations, want 1", len(tests))
	}
	_, errs, ok := fa.CheckDeferredBodies(lazyNodes["std/m"], tests)
	if !ok {
		t.Fatal("std/m was not built from its interface")
	}
	got := DumpFileForTest(fa, errs, "")
	want := DumpFileForTest(full["std/m"], wantErrs, "")
	if got != want {
		t.Errorf("std/m checked from its interface dumps other than from its source:\ngot:\n%s\nwant:\n%s", got, want)
	}
}
