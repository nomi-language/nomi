package irbuild

import (
	"bytes"
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/expectation"
	"github.com/nomi-language/nomi/internal/ir"
)

// TestStdObjects_LinkAsTheSharedLowering holds the shared stdlib, the
// modules lowered once per process and kept in the std bundle, to linking
// by name. Its input is every shared module as the bundle holds it, the
// whole stdlib (readSharedSection), where a process holds only the modules
// its programs reach. ir.CheckLinkage must find nothing: no symbol two
// modules name lacks a linkage name, and no linkage name has two bodies.
// Each module is then encoded on its own (ir.EncodeObject) and decoded with
// one ir.Linker, and the linked modules written as one image must be the
// bundle's modules written so, byte for byte. So no function is dropped as
// defined twice, no
// symbol is split into a copy per module, and every function the stdlib
// index names by its module and place (a stdFunc's irBody and slots, a
// stdOnce's cell) is at that place in the linked modules.
//
// There is no known-gaps list: every shared module links apart, so a
// failure here is a new gap. Command:
//
//	go test ./internal/irbuild -run '^TestStdObjects_' -count=1
//
// TestStdObjects_ProgramsLinkAsTheirWholeLowering holds programs linked
// with these modules the same way.
func TestStdObjects_LinkAsTheSharedLowering(t *testing.T) {
	stdlibFirstLowering()
	recs, err := readSharedSection(stdBundleState.shared)
	if err != nil {
		t.Fatalf("this process's std bundle does not decode: %v", err)
	}
	var mods []*ir.Module
	for _, rec := range recs {
		if rec.mod != nil {
			mods = append(mods, rec.mod)
		}
	}
	if len(mods) < 20 {
		t.Fatalf("the bundle holds %d shared modules with IR, so the comparison compares little", len(mods))
	}
	if err := ir.CheckLinkage(mods, nil); err != nil {
		t.Fatalf("the shared stdlib's modules do not link apart: %v", err)
	}
	l := ir.NewLinker()
	linked := make([]*ir.Module, len(mods))
	for i, m := range mods {
		data, err := ir.EncodeObject(m)
		if err != nil {
			t.Fatalf("%s does not encode as an object: %v", m.Name(), err)
		}
		im, err := l.Decode(data)
		if err != nil {
			t.Fatalf("%s's object does not decode: %v", m.Name(), err)
		}
		linked[i] = im.Modules[0]
	}
	if diffs := newFuncObjects().linkedDifferences(mods, linked); len(diffs) > 0 {
		t.Errorf("the shared stdlib linked by name differs from its lowering:\n%s", strings.Join(diffs, "\n"))
	}
	if got, want := stdModulesImage(t, linked), stdModulesImage(t, mods); !bytes.Equal(got, want) {
		t.Errorf("the shared stdlib linked by name is not its lowering as one image (%d bytes against %d)", len(got), len(want))
	}
	t.Logf("the %d shared std modules with IR (of %d shared modules) link apart as their lowering", len(mods), len(recs))
}

// TestStdObjects_ProgramsLinkAsTheirWholeLowering lowers programs whole and
// links them through objects as the object harness does
// (relinkThroughObjects: each of the program's modules, each shared std
// module, each listed std module it links and its std instances encoded on
// its own and decoded with one ir.Linker). The linked program must define
// the same functions and cells as the whole one, module by module and by
// linkage name, less one an earlier module already defines (the linker
// keeps the first), and each function's IR, encoded on its own, must be the
// same bytes. Its inputs are every program irbuild.expect records (about 8
// seconds for all of them, so there is no sample). A program the front end
// refuses has nothing to link and is counted apart.
//
// That the linked programs run as the whole ones is held elsewhere:
// TestObjectsLinkToTheSameProgram (internal/expectation) runs the corpus,
// the tour and the failure fixtures linked this way against their records,
// and `make check-full`'s objects-irbuild step runs every irbuild.expect
// program so. There is no known-gaps list. Under NOMI_LINK_OBJECTS=1 every
// lowering is already linked, so there is no whole one and the test skips.
func TestStdObjects_ProgramsLinkAsTheirWholeLowering(t *testing.T) {
	if testing.Short() {
		t.Skip("lowers every irbuild.expect program; -short")
	}
	if linksThroughObjects() {
		t.Skip("every lowering already links through objects, so there is no whole lowering to compare with")
	}
	set := goldenSet(t, irbuildGoldenPopulation)
	root, err := expectation.Root()
	if err != nil {
		t.Fatal(err)
	}
	objects := newFuncObjects()
	linked, refused, dropped := 0, 0, 0
	for _, c := range set.Cases {
		path, err := goldenCaseEntry(t, c, root)
		if err != nil {
			t.Errorf("%s: %v", c.ID, err)
			continue
		}
		p, err := Analyze(path)
		if err != nil {
			refused++
			continue
		}
		res, _, err := GenerateIR(p)
		if err != nil {
			t.Errorf("%s: the program does not lower: %v", c.ID, err)
			continue
		}
		whole := res.IRModules()
		if err := relinkThroughObjects(res); err != nil {
			t.Errorf("%s: the program does not link through objects: %v", c.ID, err)
			continue
		}
		after := res.IRModules()
		if diffs := objects.linkedDifferences(whole, after); len(diffs) > 0 {
			t.Errorf("%s: linked through objects, the program differs from its whole lowering:\n%s", c.ID, strings.Join(diffs, "\n"))
		}
		dropped += funcCount(whole) - funcCount(after)
		linked++
	}
	if linked < len(set.Cases)/2 {
		t.Fatalf("linked %d of %d programs (%d refused by the front end); the enumeration is wrong", linked, len(set.Cases), refused)
	}
	t.Logf("%d of %d programs linked through objects as their whole lowering (%d bodies defined twice, kept once); %d refused by the front end",
		linked, len(set.Cases), dropped, refused)
}

// funcObjects is each lowered function's IR encoded on its own, cached by
// function: a shared std module is the same in every program's whole
// lowering.
type funcObjects map[*ir.Func][]byte

func newFuncObjects() funcObjects { return funcObjects{} }

// lowered is f's object, encoded once.
func (o funcObjects) lowered(f *ir.Func) ([]byte, error) {
	if data, ok := o[f]; ok {
		return data, nil
	}
	data, err := funcObject(f)
	if err == nil {
		o[f] = data
	}
	return data, err
}

// funcObject is f written as an object of one function: its IR and every
// symbol, type and string it reaches, a symbol by its name and linkage name.
func funcObject(f *ir.Func) ([]byte, error) {
	m := ir.NewModule("function")
	m.AddFunc(f)
	return ir.EncodeObject(m)
}

// linkedDifferences compares a lowering's modules, whole, with their copies
// linked by name, linked, module by module: the same functions and cells in
// the same order, less one whose linkage name an earlier module defines (the
// linker keeps the first, and ir.CheckLinkage has required two bodies of one
// name to be the same code), each function with the same name, linkage name
// and IR. It answers each difference, at most twenty.
func (o funcObjects) linkedDifferences(whole, linked []*ir.Module) []string {
	if len(whole) != len(linked) {
		return []string{fmt.Sprintf("%d modules linked, %d lowered", len(linked), len(whole))}
	}
	var out []string
	note := func(format string, args ...any) {
		if len(out) < 20 {
			out = append(out, fmt.Sprintf(format, args...))
		}
	}
	// definedBy is the module each linkage name's kept definition is in.
	definedBy := map[string]int{}
	keeps := func(i int, sym *ir.Symbol) bool {
		link := sym.Link()
		if link == "" {
			return true
		}
		if at, ok := definedBy[link]; ok && at != i {
			return false
		}
		definedBy[link] = i
		return true
	}
	for i, m := range whole {
		var funcs []*ir.Func
		for _, f := range m.Funcs() {
			if keeps(i, f.Sym()) {
				funcs = append(funcs, f)
			}
		}
		cells := 0
		for _, c := range m.Cells() {
			if keeps(i, c.Sym()) {
				cells++
			}
		}
		if got := len(linked[i].Cells()); got != cells {
			note("module %s: %d cells linked, %d lowered and kept", m.Name(), got, cells)
		}
		got := linked[i].Funcs()
		if len(got) != len(funcs) {
			note("module %s: %d functions linked, %d lowered and kept", m.Name(), len(got), len(funcs))
			continue
		}
		for j, f := range funcs {
			g := got[j]
			if f.Sym().Name() != g.Sym().Name() || f.Sym().Link() != g.Sym().Link() {
				note("module %s function %d: linked as %s (%q), lowered as %s (%q)",
					m.Name(), j, g.Sym().Name(), g.Sym().Link(), f.Sym().Name(), f.Sym().Link())
				continue
			}
			want, err := o.lowered(f)
			if err != nil {
				note("module %s function %s does not encode: %v", m.Name(), f.Sym().Name(), err)
				continue
			}
			have, err := funcObject(g)
			if err != nil {
				note("module %s function %s does not encode once linked: %v", m.Name(), g.Sym().Name(), err)
				continue
			}
			if !bytes.Equal(have, want) {
				note("module %s function %s (%q): its IR differs once linked", m.Name(), f.Sym().Name(), f.Sym().Link())
			}
		}
	}
	return out
}

// funcCount is how many functions mods define.
func funcCount(mods []*ir.Module) int {
	n := 0
	for _, m := range mods {
		n += len(m.Funcs())
	}
	return n
}
