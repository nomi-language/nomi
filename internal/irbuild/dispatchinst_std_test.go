package irbuild

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/vm"
)

// stdDispatchProgram implements std::testing::dispatch's Wraps, whose
// function has a type parameter of its own, and hands its implementor to
// the module's wrap_both, which calls the function on the value held as
// the interface. It also calls the function on the module's own
// implementor and on its own at a type the module never names.
const stdDispatchProgram = `import
    std::io
    std::testing::dispatch.{self, Wraps}
end

struct Twice
    n: Int
end

impl Wraps for Twice
    fn wrap<T>(_twice: Twice, value: T) -> List<T>
        [value, value]
    end
end

fn main()
    w: Wraps = Twice{n: 2}
    io.print(Debug.inspect(dispatch.wrap_both(w)))
    io.print(Debug.inspect(Wraps.wrap(dispatch.single(), 3)))
    io.print(Debug.inspect(Wraps.wrap(w, 4.5)))
end
`

// A std module lowered once for the process asks for every implementor's
// instance of a dispatched function in its bodies, which a program that
// links the module does not lower again. The program takes the asks from
// the kept lowering and serves them to its own implementors, so wrap_both
// runs the program's Twice. Lowered with the program (own) it is served as
// any ask the program makes.
func TestDispatchInst_AStdModulesAskReachesTheProgramsImplementor(t *testing.T) {
	const want = "([1, 1], [\"one\", \"one\"])\n[3]\n[4.5, 4.5]\n"
	for _, own := range []bool{false, true} {
		p, err := AnalyzeSource("dispatch", stdDispatchProgram)
		if err != nil {
			t.Fatalf("the front end rejects the program: %v", err)
		}
		p.noLinkStd = own
		// The refusal names each block's withheld generic function, which
		// only its instances run.
		res, _, err := GenerateIR(p)
		if err != nil {
			t.Fatal(err)
		}
		linked := false
		for _, m := range res.linkedMods {
			linked = linked || strings.HasSuffix(m.Name(), "testing/dispatch.nomi")
		}
		if linked == own {
			t.Fatalf("own %t: the program links the kept lowering of std/testing/dispatch: %t", own, linked)
		}
		var out bytes.Buffer
		mods := res.IRModules()
		if _, err := vm.NewProgram(mods[0], mods, &out).Run("main"); err != nil {
			t.Fatalf("own %t: run: %v\n%s", own, err, out.String())
		}
		if out.String() != want {
			t.Errorf("own %t: the program printed\n%s\nwant\n%s", own, out.String(), want)
		}
	}
}

// The ask of std::testing::dispatch's wrap_both reaches an implementor in
// another file of the program however the program is lowered and linked:
// whole, through objects encoded apart and linked by name, and each file
// lowered on its own (LowerFile) against the kept objects of the others,
// with no miss, so the file that declares the implementor serves the kept
// lowering's ask itself and the entry finds the instance in its object.
func TestDispatchInst_AStdModulesAskReachesAnImplementorInAFileLoweredOnItsOwn(t *testing.T) {
	dir := t.TempDir()
	files := map[string]string{
		"main.nomi": `import
    std::io
    std::testing::dispatch
    twice.Twice
end

fn main()
    io.print(Debug.inspect(dispatch.wrap_both(Twice{n: 2})))
end
`,
		"twice.nomi": `import std::testing::dispatch.Wraps

pub struct Twice
    n: Int
end

impl Wraps for Twice
    fn wrap<T>(_twice: Twice, value: T) -> List<T>
        [value, value]
    end
end
`,
	}
	for name, src := range files {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	const want = "([1, 1], [\"one\", \"one\"])\n"
	entry := filepath.Join(dir, "main.nomi")
	run := func(what string, res *Result) {
		t.Helper()
		var out bytes.Buffer
		mods := res.IRModules()
		if _, err := vm.NewProgram(mods[0], mods, &out).Run("main"); err != nil {
			t.Fatalf("%s: run: %v\n%s", what, err, out.String())
		}
		if out.String() != want {
			t.Errorf("%s: the program printed\n%s\nwant\n%s", what, out.String(), want)
		}
	}
	fe := frontend.New(frontend.Config{})
	proj, err := fe.CheckFile(entry, frontend.Mode{})
	if err != nil {
		t.Fatalf("the front end rejects the program: %v", err)
	}
	res, _, err := GenerateIR(fileProgram(entry, proj, false))
	if err != nil {
		t.Fatal(err)
	}
	run("whole", res)
	func() {
		defer LinkThroughObjects()()
		res, _, err := GenerateIR(fileProgram(entry, proj, false))
		if err != nil {
			t.Fatal(err)
		}
		run("through objects", res)
	}()
	kept, err := res.Keep()
	if err != nil {
		t.Fatal(err)
	}
	if kept, err = DecodeKeptLowering(kept.Encode()); err != nil {
		t.Fatal(err)
	}
	pi := fe.Interfaces()
	for _, key := range pi.Keys() {
		path := filepath.Join(dir, filepath.FromSlash(key)+".nomi")
		res, err := LowerFile(FileProgram(pi.Check(key), key, path, dir, false), kept, false)
		if err != nil {
			t.Fatalf("%s does not lower on its own: %v", key, err)
		}
		run(key+" lowered on its own", res)
	}
}
