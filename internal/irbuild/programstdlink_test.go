package irbuild

import (
	"bytes"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/artifactcache"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/std"
)

const linkedStdProgram = `import std::uuid.Uuid

fn main()
    id = Uuid.nil()
    dbg Uuid.version(id)
    dbg "${id}"
end
`

// lowerLinkedStdProgram lowers linkedStdProgram once and runs it, answering
// its modules and its output.
func lowerLinkedStdProgram(t *testing.T) (*Result, string) {
	t.Helper()
	return lowerStdProgram(t, false)
}

// lowerStdProgram is lowerLinkedStdProgram, lowering the listed modules with
// the program when own is set.
func lowerStdProgram(t *testing.T, own bool) (*Result, string) {
	t.Helper()
	if linksThroughObjects() {
		// Each program then links its own decoded copy of the kept modules.
		t.Skip("lowerings link through objects")
	}
	res := lowerProgram(t, linkedStdProgram, own)
	return res, runLowered(t, res)
}

// lowerProgram lowers src, with the listed modules it reaches when own is
// set.
func lowerProgram(t *testing.T, src string, own bool) *Result {
	t.Helper()
	p, err := AnalyzeSource("linked", src)
	if err != nil {
		t.Fatalf("the front end rejects the program: %v", err)
	}
	p.noLinkStd = own
	res, _, err := GenerateIR(p)
	if err != nil {
		t.Fatal(err)
	}
	return res
}

// runLowered runs res's `main` and answers what it printed.
func runLowered(t *testing.T, res *Result) string {
	t.Helper()
	var out bytes.Buffer
	mods := res.IRModules()
	m := vm.NewProgram(mods[0], mods, &out)
	if _, err := m.Run("main"); err != nil {
		t.Fatalf("run: %v\n%s", err, out.String())
	}
	return out.String()
}

// moduleNamed is the module of mods whose name ends in suffix, or nil.
func moduleNamed(mods []*ir.Module, suffix string) *ir.Module {
	for _, m := range mods {
		if strings.HasSuffix(filepath.ToSlash(m.Name()), suffix) {
			return m
		}
	}
	return nil
}

// The listed std modules are lowered once for the process and linked by
// name into every program that reaches them: two such programs link the
// same modules, neither lowers a body of std/uuid itself, and both print
// what the program lowered with its listed modules printed.
func TestLinkedStd_ProgramsShareOneLoweringOfTheirListedModules(t *testing.T) {
	_, want := lowerStdProgram(t, true)
	a, outA := lowerLinkedStdProgram(t)
	b, outB := lowerLinkedStdProgram(t)
	if outA != want || outB != want {
		t.Fatalf("a linked program printed\n%s\nand\n%s\nwhere the program lowered with its listed modules printed\n%s", outA, outB, want)
	}
	keptA := moduleNamed(a.irLibraries, "uuid.nomi")
	keptB := moduleNamed(b.irLibraries, "uuid.nomi")
	if keptA == nil || keptA != keptB {
		t.Fatalf("std/uuid's module is %p in one program and %p in the next; both link the one kept lowering", keptA, keptB)
	}
	for _, res := range []*Result{a, b} {
		if m := moduleNamed(res.IR, "uuid.nomi"); m != nil && len(m.Funcs()) > 0 {
			t.Fatalf("the program lowered %d of std/uuid's bodies itself (%s); a linked module's bodies are the kept lowering's",
				len(m.Funcs()), m.Funcs()[0].Name())
		}
	}
	// The program's call reaches the kept function: one symbol, by name.
	var call *ir.Symbol
	for _, f := range a.IR[0].Funcs() {
		for _, blk := range f.Blocks() {
			for _, in := range blk.Instrs() {
				if c, ok := in.(*ir.Call); ok && strings.HasPrefix(c.Callee().Link(), "std/uuid.Uuid") && strings.HasSuffix(c.Callee().Link(), ".nil") {
					call = c.Callee()
				}
			}
		}
	}
	if call == nil || keptA.FuncFor(call) == nil {
		t.Fatalf("main's call of Uuid.nil names %v, which the kept std/uuid does not define", call)
	}
}

// The listed modules a program links are named by declaration, so a
// program that lowers its own copy names them as the kept one does.
func TestLinkedStd_NamesDoNotDependOnTheLowering(t *testing.T) {
	first, _ := lowerStdProgram(t, true)
	linked, _ := lowerLinkedStdProgram(t)
	names := func(mods []*ir.Module) map[string]bool {
		out := map[string]bool{}
		for _, m := range mods {
			for _, f := range m.Funcs() {
				if l := f.Sym().Link(); strings.HasPrefix(l, "std/uuid.") {
					out[l] = true
				}
			}
		}
		return out
	}
	kept := names(linked.irLibraries)
	for l := range names(first.IRModules()) {
		if !kept[l] && !strings.Contains(l, "<") {
			t.Errorf("%s is defined by a program that lowers std/uuid itself and not by the kept lowering", l)
		}
	}
	if len(kept) == 0 {
		t.Fatal("the kept lowering defines no std/uuid function")
	}
}

// linkedBodiesChildEnv marks the re-executed test binary as the child of
// TestLinkedStd_ChecksOnlyTheBodiesItLowers.
const linkedBodiesChildEnv = "NOMI_IRBUILD_LINKED_BODIES_CHILD"

// A program that links a listed std module checks that module's bodies only
// when it lowers something of the module (gen.needBodies): a call of a
// function that is not generic leaves std/fs unchecked, and a generic
// function's instance at a program's type and a field default each have
// their module checked and run as they do where the program lowers the
// modules itself.
//
// It runs in a child process, whose stdlib has checked no body yet, over the
// bundle this process leaves in the cache: a process that lowers the listed
// modules itself checks every one.
func TestLinkedStd_ChecksOnlyTheBodiesItLowers(t *testing.T) {
	if linksThroughObjects() {
		t.Skip("lowerings link through objects")
	}
	if os.Getenv(linkedBodiesChildEnv) == "" {
		if artifactcache.Root() == "" {
			t.Skip("no cache to hand the child a kept lowering through")
		}
		if k := keptListedStd(); k.err != nil {
			t.Fatal(k.err)
		}
		cmd := exec.Command(os.Args[0], "-test.run=^TestLinkedStd_ChecksOnlyTheBodiesItLowers$", "-test.count=1", "-test.v")
		cmd.Env = append(os.Environ(), linkedBodiesChildEnv+"=1")
		out, err := cmd.CombinedOutput()
		if err != nil || !strings.Contains(string(out), "--- PASS: TestLinkedStd_ChecksOnlyTheBodiesItLowers") {
			t.Fatalf("the child failed: %v\n%s", err, out)
		}
		return
	}

	checked := func(module string) bool { return slices.Contains(std.Shared().BodiesChecked(), module) }
	linked := func(src string, modules ...string) *Result {
		t.Helper()
		res := lowerProgram(t, src, false)
		for _, m := range modules {
			if moduleNamed(res.linkedMods, "/"+m+".nomi") == nil {
				t.Fatalf("the program does not link std/%s's kept lowering, so what it checks says nothing", m)
			}
		}
		return res
	}

	linked(`import std::fs

fn main()
    dbg Result.ok?(fs.read_text("notes.txt"))
end
`, "fs")
	if checked("fs") {
		t.Errorf("a program that links std/fs and lowers nothing of it checked its bodies (checked: %v)", std.Shared().BodiesChecked())
	}

	const lowersSome = `import std::csv
import std::html.Html

struct Pet
    name: String
end

fn main()
    pets = [Pet{name: "Rex"}, Pet{name: "Tom & Co"}]
    dbg Html.each(pets, fn pet -> Html.text(pet.name))
    dbg csv.Options{lazy_quotes: True}
end
`
	for _, m := range []string{"csv", "html"} {
		if checked(m) {
			t.Fatalf("std/%s's bodies are checked before a program lowers any, so the test shows nothing of it", m)
		}
	}
	got := runLowered(t, linked(lowersSome, "csv", "html"))
	for _, m := range []string{"csv", "html"} {
		if !checked(m) {
			t.Errorf("the program lowered part of std/%s without checking its bodies", m)
		}
	}
	if want := runLowered(t, lowerProgram(t, lowersSome, true)); got != want || !strings.Contains(got, "Tom &amp; Co") || !strings.Contains(got, "delimiter: Codepoint(44)") {
		t.Errorf("the linked program printed\n%s\nwhere the program lowered with its listed modules printed\n%s", got, want)
	}
}
