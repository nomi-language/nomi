package stdwasm

import (
	"context"
	"fmt"
	"reflect"
	"testing"

	"github.com/nomi-language/nomi/rt"
)

// ticking is an import that adds one to an int64 state, recording the
// state each call was given in seen, and answers Err instead when the
// state it is given is failAt.
func ticking(seen *[]int64, failAt int64) Import {
	return func(_ *rt.Frame, _ rt.WasmMemory, state rt.Value, _ *rt.List[int64]) rt.Result[Answer, string] {
		n := state.(int64)
		*seen = append(*seen, n)
		if n == failAt {
			return rt.Err[Answer](fmt.Sprintf("no tick at %d", n))
		}
		return rt.Ok[Answer, string](Answer{F1: n + 1})
	}
}

// holdingInstance is an instance of the state fixture whose tick is imp,
// holding the state start.
func holdingInstance(t *testing.T, imp Import, stops map[string][]int64, start int64) rt.WasmInstance {
	t.Helper()
	inst, fail := instantiateHolding(mustCompile(t, "state"), DefaultLimit, map[string]Import{"env.tick": imp}, stops, start)
	if fail != nil {
		t.Fatalf("instantiate: %q", slice(fail))
	}
	t.Cleanup(func() { Drop(inst) })
	return inst
}

// The instance holds its state across calls: each import takes the state
// the last one left, in this call or an earlier one, and Drop hands back
// the last.
func TestState_PersistsAcrossCalls(t *testing.T) {
	var seen []int64
	inst := holdingInstance(t, ticking(&seen, -1), nil, 0)
	fr := rt.NewFrame(context.Background())
	for i := range 2 {
		if res := Call(fr, inst, "tick_twice", nil); res.Tag != rt.TagOk {
			t.Fatalf("call %d of tick_twice = %+v, want Ok", i+1, res)
		}
	}
	if want := []int64{0, 1, 2, 3}; !reflect.DeepEqual(seen, want) {
		t.Errorf("the imports were given %v, want %v", seen, want)
	}
	if got := Drop(inst); got != int64(4) {
		t.Errorf("Drop answers %v, want 4", got)
	}
}

// A call that traps after an import returned leaves the state that import
// set, and Drop of the dead instance hands it back.
func TestState_ATrapLeavesTheStateTheLastImportSet(t *testing.T) {
	var seen []int64
	inst := holdingInstance(t, ticking(&seen, -1), nil, 5)
	res := Call(rt.NewFrame(context.Background()), inst, "tick_then_trap", nil)
	if want := []string{"trapped", "unreachable"}; res.Tag == rt.TagOk || !reflect.DeepEqual(slice(res.Err), want) {
		t.Errorf("tick_then_trap = %+v, want %q", res, want)
	}
	if got := Drop(inst); got != int64(6) {
		t.Errorf("after the trap Drop answers %v, want 6, as the tick left it", got)
	}
}

// An import that returns Err leaves the state as it was before it.
func TestState_AnImportsErrLeavesTheState(t *testing.T) {
	var seen []int64
	inst := holdingInstance(t, ticking(&seen, 1), nil, 0)
	res := Call(rt.NewFrame(context.Background()), inst, "tick_twice", nil)
	if want := []string{"trapped", "import_failed", "env.tick", "no tick at 1"}; res.Tag == rt.TagOk || !reflect.DeepEqual(slice(res.Err), want) {
		t.Errorf("tick_twice = %+v, want %q", res, want)
	}
	if got := Drop(inst); got != int64(1) {
		t.Errorf("after the second tick's Err Drop answers %v, want 1, as the first left it", got)
	}
}

// An instance that trapped keeps its state: a later call or run runs no
// import and changes nothing, and Drop hands the state back. A dropped
// instance runs no import either.
func TestState_ADeadInstanceKeepsIt(t *testing.T) {
	var seen []int64
	inst := holdingInstance(t, ticking(&seen, -1), nil, 0)
	fr := rt.NewFrame(context.Background())
	Call(fr, inst, "tick_then_trap", nil)
	seen = nil
	if res := Call(fr, inst, "tick_twice", nil); res.Tag == rt.TagOk || !reflect.DeepEqual(slice(res.Err), []string{"dead", "unreachable"}) || seen != nil {
		t.Errorf("a call of the dead instance = %+v, imports given %v; want dead and none", res, seen)
	}
	if res := RunOn(fr, inst, "upper", "x"); res.Tag == rt.TagOk || seen != nil {
		t.Errorf("a run of the dead instance = %+v, imports given %v; want an Err and none", res, seen)
	}
	if got := Drop(inst); got != int64(1) {
		t.Errorf("Drop of the dead instance answers %v, want 1", got)
	}
	if res := Call(fr, inst, "tick_twice", nil); res.Tag == rt.TagOk || !reflect.DeepEqual(slice(res.Err), []string{"dropped"}) || seen != nil {
		t.Errorf("a call of the dropped instance = %+v, imports given %v; want dropped and none", res, seen)
	}
}

// Dropping an instance twice hands back the same state both times.
func TestState_DropTwiceAnswersTheSameState(t *testing.T) {
	var seen []int64
	inst := holdingInstance(t, ticking(&seen, -1), nil, 0)
	Call(rt.NewFrame(context.Background()), inst, "tick_twice", nil)
	first, second := Drop(inst), Drop(inst)
	if first != int64(2) || second != int64(2) {
		t.Errorf("two drops answer %v and %v, want 2 both times", first, second)
	}
}

// While the calling task is stopping, an import with no answer declared
// for then runs and replaces the state as at any other time; one with an
// answer declared answers it, runs nothing, and leaves the state.
func TestState_AStoppingTasksImportsReplaceIt(t *testing.T) {
	var seen []int64
	stopped := stoppingFrame(t)
	running := holdingInstance(t, ticking(&seen, -1), nil, 0)
	if res := Call(stopped, running, "tick_twice", nil); res.Tag != rt.TagOk {
		t.Errorf("tick_twice while stopping = %+v, want Ok", res)
	}
	if got := Drop(running); got != int64(2) {
		t.Errorf("after tick_twice while stopping Drop answers %v, want 2", got)
	}

	seen = nil
	answering := holdingInstance(t, ticking(&seen, -1), map[string][]int64{"env.tick": {}}, 0)
	if res := Call(stopped, answering, "tick_twice", nil); res.Tag != rt.TagOk || seen != nil {
		t.Errorf("tick_twice while stopping, with an answer declared = %+v, imports given %v; want Ok and none", res, seen)
	}
	if got := Drop(answering); got != int64(0) {
		t.Errorf("after the declared answers Drop answers %v, want 0", got)
	}
}

// `_initialize` runs with the state the instance starts with, and the
// state its imports return is the one the instance holds after.
func TestState_InitializeSeesAndReplacesIt(t *testing.T) {
	var seen []int64
	inst, fail := instantiateHolding(mustCompile(t, "initialize"), DefaultLimit, map[string]Import{"env.tick": ticking(&seen, -1)}, nil, int64(7))
	if fail != nil {
		t.Fatalf("instantiate: %q", slice(fail))
	}
	if !reflect.DeepEqual(seen, []int64{7}) {
		t.Errorf("_initialize's import was given %v, want [7]", seen)
	}
	if got := Drop(inst); got != int64(8) {
		t.Errorf("Drop answers %v, want 8, as _initialize's import left it", got)
	}
}
