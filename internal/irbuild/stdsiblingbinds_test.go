package irbuild

import (
	"fmt"
	"os"
	"path/filepath"
	"testing"

	"github.com/nomi-language/nomi/std"
)

// stdSiblingBindsPerModule is how many sibling bindings lowering one stdlib
// module once may make: newStdGen's (onces and prompt cases), the
// prebuild's and lowerStdlibModule's body loop. Each is one binding for the
// whole phase.
const stdSiblingBindsPerModule = 3

// TestStdSiblingBinds_OneStdlibLoweringBindsAFixedNumberPerModule holds the
// number of sibling bindings in one stdlib lowering to a constant per module
// lowering. A member of an import cycle is lowered once per pass over its
// cycle (lowerStdUnit), and each pass is one lowering of it.
//
// A binding rebuilds the local index, the underlay of every earlier module
// and every sibling's name, so rebinding once per BODY ATTEMPT in every
// fixed-point round, or once per body, costs well over a thousand bindings per
// lowering and a large share of every `nomi run`. The answer stays right and
// only the time is wrong, so no output check can see a regression here. See
// irPrebuildStdBodies.
//
// Sequential, not t.Parallel: the counters are process-wide, and a parallel
// test lowering a program in the same window would add its own bindings.
func TestStdSiblingBinds_OneStdlibLoweringBindsAFixedNumberPerModule(t *testing.T) {
	modules := 0
	for _, nodes := range std.Load().Nodes {
		if len(nodes) > 0 {
			modules++
		}
	}
	before, lowerings := stdSiblingBinds.Load(), stdModuleLowerings.Load()
	buildStdlibIndex()
	n := int(stdSiblingBinds.Load() - before)
	lowered := int(stdModuleLowerings.Load() - lowerings)
	// The positive control: every module with a body binds at least once, so
	// zero means the counter is not counting.
	if n < 1 {
		t.Fatalf("one stdlib lowering made %d sibling bindings; stdSiblingBinds is not counting, "+
			"so this test measures nothing", n)
	}
	if lowered < modules/2 {
		t.Fatalf("one stdlib lowering lowered %d module(s) of %d; stdModuleLowerings is not counting", lowered, modules)
	}
	if budget := stdSiblingBindsPerModule * lowered; n > budget {
		t.Fatalf("one stdlib lowering made %d sibling bindings over %d module lowerings; the budget is %d "+
			"(%d per lowering).\nA binding rebuilds the module's local index and the underlay of every "+
			"earlier module. Look for bindStdSiblings called per body or per fixed-point attempt "+
			"instead of once per phase (internal/irbuild/stdlib.go, irPrebuildStdBodies and "+
			"lowerStdlibModule's body loop).", n, lowered, budget, stdSiblingBindsPerModule)
	}
	t.Logf("%d sibling bindings over %d module lowerings of %d modules", n, lowered, modules)
}

// TestStdSiblingBinds_AProgramBindsEachModuleOnce holds the bindings a
// program's std instances make to one per std module, however many
// instances of the module's functions it asks for (stdInstances.siblings):
// a binding copies the whole index, and an instance's gen keeps it for as
// long as the program is held.
//
// Sequential for the counter, as the test above.
func TestStdSiblingBinds_AProgramBindsEachModuleOnce(t *testing.T) {
	const few, many = 2, 8
	program := func(types int) string {
		src, main := "", ""
		for i := range types {
			src += fmt.Sprintf("struct P%d\n    n: Int\nend\n\n", i)
			main += fmt.Sprintf("    dbg Vector.remove_at(Vector[P%d{n: 1}, P%d{n: 2}], 0)\n", i, i)
		}
		return src + "fn main()\n" + main + "end\n"
	}
	binds := func(types int) int {
		path := filepath.Join(t.TempDir(), "main.nomi")
		if err := os.WriteFile(path, []byte(program(types)), 0o600); err != nil {
			t.Fatal(err)
		}
		lower := func() {
			p, err := Analyze(path)
			if err != nil {
				t.Fatalf("the front end rejects this, so nothing is measured: %v", err)
			}
			if _, _, err := GenerateIR(p); err != nil {
				t.Fatal(err)
			}
		}
		lower() // what the process builds once
		before := stdSiblingBinds.Load()
		lower()
		return int(stdSiblingBinds.Load() - before)
	}
	a, b := binds(few), binds(many)
	if a < 1 {
		t.Fatalf("a program of %d instances made %d sibling bindings; it no longer asks for a std instance", few, a)
	}
	if b != a {
		t.Fatalf("instances at %d types made %d sibling bindings and at %d types %d: want one per std module", few, a, many, b)
	}
}
