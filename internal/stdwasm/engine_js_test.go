//go:build js

package stdwasm

import (
	"testing"

	"github.com/nomi-language/nomi/rt"
)

// refusedGrowthTrap is the trap of a call that asked memory to grow past
// the limit and then trapped: the host engine does not see the refusal, so
// the trap is the module's own `unreachable`. It is the one way the
// engines differ.
var refusedGrowthTrap = []string{"unreachable"}

// TestImportServers_HoldNothingBetweenCalls holds the process's table of
// instances JavaScript can call to those a call is running in: an instance
// left open when its program ends would otherwise keep the whole program
// alive, and a page that runs a program many times would fill its memory.
func TestImportServers_HoldNothingBetweenCalls(t *testing.T) {
	var during int
	var seen []int64
	tick := ticking(&seen, -1)
	inst := holdingInstance(t, func(fr *rt.Frame, mem rt.WasmMemory, state rt.Value, args *rt.List[int64]) rt.Result[Answer, string] {
		during = len(importServers)
		return tick(fr, mem, state, args)
	}, nil, 0)
	if n := len(importServers); n != 0 {
		t.Errorf("%d instances are entered after one was made, want none", n)
	}
	if _, fail := call(inst, "tick_twice"); fail != nil {
		t.Fatalf("tick_twice failed: %v", fail)
	}
	if during != 1 {
		t.Errorf("%d instances were entered while an import ran, want 1", during)
	}
	if n := len(importServers); n != 0 {
		t.Errorf("%d instances are entered after the call, want none", n)
	}
}
