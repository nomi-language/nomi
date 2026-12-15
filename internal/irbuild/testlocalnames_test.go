package irbuild

import (
	"bytes"
	"os"
	"os/exec"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/std"
)

// testLocalNamesSource declares a type in an attached test and one in a
// test block, and instantiates a generic type's functions at each, so the
// instances' linkage names spell the two types.
const testLocalNamesSource = `struct Crate<T>
    item: T

    //! enum Tick
    //!     Tick
    //! end
    //!
    //! assert Crate.size(Crate.wrap(Tick.Tick)) == 1
    //
    fn wrap(item: T) -> Crate<T>
        Crate{item:}
    end

    fn size(crate: Crate<T>) -> Int
        _ = crate.item
        1
    end
end

test "a type declared in a test"
    struct Point
        x: Int
    end

    assert Crate.size(Crate.wrap(Point{x: 1})) == 1
end
`

// TestLinkNames_TypesDeclaredInTestsAreNamedByPath lowers a file twice,
// each from its own analysis, so each lowering has its own nodes. A
// linkage name that spelled a type declared in a test by its node's
// address would differ between the two, and a program lowered in one
// process would not link with an object another process lowered. Both
// lowerings must encode to the same objects, and no linkage name may hold
// an address.
func TestLinkNames_TypesDeclaredInTestsAreNamedByPath(t *testing.T) {
	lower := func() []*ir.Module {
		p, err := AnalyzeSource("crates", testLocalNamesSource)
		if err != nil {
			t.Fatalf("the front end rejects the fixture: %v", err)
		}
		res, refusal, err := GenerateIR(p)
		if err != nil || refusal != nil {
			t.Fatalf("the fixture does not lower: %v %v", err, refusal)
		}
		return res.IR
	}
	first, second := lower(), lower()
	if len(first) != len(second) {
		t.Fatalf("%d modules, then %d", len(first), len(second))
	}
	spelled := 0
	for i := range first {
		for _, s := range ir.ModuleSymbols(first[i]) {
			if strings.Contains(s.Link(), "0x") {
				t.Errorf("%s's linkage name holds an address: %s", s.Name(), s.Link())
			}
			if strings.Contains(s.Link(), "/test/Tick") || strings.Contains(s.Link(), `test "a type declared in a test"/Point`) {
				spelled++
			}
		}
		a, err := ir.EncodeObject(first[i])
		if err != nil {
			t.Fatal(err)
		}
		b, err := ir.EncodeObject(second[i])
		if err != nil {
			t.Fatal(err)
		}
		if !bytes.Equal(a, b) {
			t.Errorf("module %s encodes to other bytes when lowered again (%d bytes, then %d)", first[i].Name(), len(a), len(b))
		}
	}
	// The positive control: the instances exist and name the two types by
	// their paths, so the comparison compared them.
	if spelled < 2 {
		t.Errorf("%d linkage names spell the types the tests declare; the fixture instantiates nothing at them", spelled)
	}
}

// stdNamesChildEnv marks the child of TestLinkNames_StdNamesWhatACheckOfBodiesAdds.
const stdNamesChildEnv = "NOMI_IRBUILD_STDNAMES_CHILD"

// TestLinkNames_StdNamesWhatACheckOfBodiesAdds holds the std names to the
// order a process does things in. A std module's bodies and attached tests
// join its nodes when they are checked (std.StdLib.Bodies), after a
// process may have asked for a std name. The names asked after must be
// the ones a process that checked every body first would give, the
// declarations inside bodies and attached tests included. It runs in a
// child, whose stdlib has every module built (TestMain) and no bodies
// checked, since this binary's other tests check bodies in their own
// order.
func TestLinkNames_StdNamesWhatACheckOfBodiesAdds(t *testing.T) {
	if os.Getenv(stdNamesChildEnv) == "" {
		cmd := exec.Command(os.Args[0], "-test.run=^TestLinkNames_StdNamesWhatACheckOfBodiesAdds$", "-test.count=1", "-test.v")
		cmd.Env = append(os.Environ(), stdNamesChildEnv+"=1")
		out, err := cmd.CombinedOutput()
		if err != nil {
			t.Fatalf("the child failed: %v\n%s", err, out)
		}
		for _, line := range strings.Split(string(out), "\n") {
			if strings.Contains(line, "checking every body added") {
				t.Log(strings.TrimSpace(line))
			}
		}
		return
	}
	lib := std.Shared()
	if n := len(lib.BodiesChecked()); n > 0 {
		t.Fatalf("%d modules' bodies are checked before the first name is asked, so the order is not the one tested", n)
	}
	before := stdLinkNames()
	if err := lib.AllBodies(); err != nil {
		t.Fatal(err)
	}
	after := stdLinkNames()
	added, inAttached := 0, 0
	for name, nodes := range lib.Nodes {
		for n, path := range analysis.DeclarationNames(nodes) {
			got, ok := after[n]
			switch {
			case !ok:
				t.Errorf("std/%s.%s has no name after its module's bodies are checked", name, path)
			case got.String() != "std/"+name+"."+path:
				t.Errorf("std/%s.%s is named %s", name, path, got)
			}
			if _, asked := before[n]; !asked {
				added++
				if strings.Contains(path, "/test/") {
					inAttached++
				}
			}
		}
	}
	// The positive control: checking bodies added declarations, some in
	// attached tests, so the names were asked before they existed.
	if added == 0 || inAttached == 0 {
		t.Fatalf("checking every body added %d declarations, %d in attached tests; the test asked about none", added, inAttached)
	}
	t.Logf("checking every body added %d declarations, %d in attached tests", added, inAttached)
}
