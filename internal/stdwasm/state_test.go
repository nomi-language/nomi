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

// threadingInstance is an instance of the state fixture whose tick is
// imp, the state given to no `_initialize`.
func threadingInstance(t *testing.T, imp Import, stops map[string][]int64) rt.WasmInstance {
	t.Helper()
	inst, fail := instantiateThreading(mustCompile(t, "state"), DefaultLimit, map[string]Import{"env.tick": imp}, stops, nil)
	if fail != nil {
		t.Fatalf("instantiate: %q", slice(fail))
	}
	t.Cleanup(func() { Drop(inst) })
	return inst
}

// The state a call is given is what its first import takes, each import's
// returned state is what the next takes, and the call returns the last;
// the next call starts from the state the program passes it.
func TestState_EachImportTakesTheStateTheLastOneReturned(t *testing.T) {
	var seen []int64
	inst := threadingInstance(t, ticking(&seen, -1), nil)
	fr := rt.NewFrame(context.Background())
	res, state := callWith(fr, inst, "tick_twice", nil, int64(0))
	if res.Tag != rt.TagOk || state != int64(2) {
		t.Fatalf("tick_twice from 0 = %+v, state %v; want Ok and 2", res, state)
	}
	res, state = callWith(fr, inst, "tick_twice", nil, state)
	if res.Tag != rt.TagOk || state != int64(4) {
		t.Fatalf("tick_twice from 2 = %+v, state %v; want Ok and 4", res, state)
	}
	if want := []int64{0, 1, 2, 3}; !reflect.DeepEqual(seen, want) {
		t.Errorf("the imports were given %v, want %v", seen, want)
	}
	if held := instanceOf(inst).state; held != nil {
		t.Errorf("the instance holds the state %v between calls", held)
	}
}

// A call that traps after an import returned gives back the state that
// import left, and the instance holds none after it.
func TestState_ATrapGivesBackTheStateTheLastImportLeft(t *testing.T) {
	var seen []int64
	inst := threadingInstance(t, ticking(&seen, -1), nil)
	res, state := callWith(rt.NewFrame(context.Background()), inst, "tick_then_trap", nil, int64(5))
	if want := []string{"trapped", "unreachable"}; res.Tag == rt.TagOk || !reflect.DeepEqual(slice(res.Err), want) {
		t.Errorf("tick_then_trap = %+v, want %q", res, want)
	}
	if state != int64(6) {
		t.Errorf("after the trap the state is %v, want 6, as the tick left it", state)
	}
	if held := instanceOf(inst).state; held != nil {
		t.Errorf("the dead instance holds the state %v", held)
	}
}

// An import that returns Err leaves the state as it was before it: the
// call gives back what the import before it left.
func TestState_AnImportsErrLeavesTheState(t *testing.T) {
	var seen []int64
	inst := threadingInstance(t, ticking(&seen, 1), nil)
	res, state := callWith(rt.NewFrame(context.Background()), inst, "tick_twice", nil, int64(0))
	if want := []string{"trapped", "import_failed", "env.tick", "no tick at 1"}; res.Tag == rt.TagOk || !reflect.DeepEqual(slice(res.Err), want) {
		t.Errorf("tick_twice = %+v, want %q", res, want)
	}
	if state != int64(1) {
		t.Errorf("after the second tick's Err the state is %v, want 1, as the first left it", state)
	}
}

// An operation on an instance that trapped before, or was dropped, runs
// no import and gives back the state it was given.
func TestState_AnInstanceThatCannotRunGivesItBack(t *testing.T) {
	var seen []int64
	inst := threadingInstance(t, ticking(&seen, -1), nil)
	fr := rt.NewFrame(context.Background())
	callWith(fr, inst, "tick_then_trap", nil, int64(0))
	seen = nil
	res, state := callWith(fr, inst, "tick_twice", nil, int64(9))
	if want := []string{"dead", "unreachable"}; res.Tag == rt.TagOk || !reflect.DeepEqual(slice(res.Err), want) || state != int64(9) || seen != nil {
		t.Errorf("a call of the dead instance = %+v, state %v, imports given %v; want %q, 9 and none", res, state, seen, want)
	}
	got := RunOn(fr, inst, "upper", "x", int64(9), collect[rt.Bytes]).(finished[rt.Bytes])
	if got.result.Tag == rt.TagOk || got.state != int64(9) {
		t.Errorf("run of the dead instance = %+v, state %v; want an Err and 9", got.result, got.state)
	}

	dropped := threadingInstance(t, ticking(&seen, -1), nil)
	Drop(dropped)
	if res, state := callWith(fr, dropped, "tick_twice", nil, int64(3)); res.Tag == rt.TagOk || !reflect.DeepEqual(slice(res.Err), []string{"dropped"}) || state != int64(3) {
		t.Errorf("a call of the dropped instance = %+v, state %v; want dropped and 3", res, state)
	}
}

// While the calling task is stopping, an import with no answer declared
// for then runs and threads the state as at any other time, and finish
// gets it on a frame that does not stop; one with an answer declared
// answers it, runs nothing, and leaves the state.
func TestState_AStoppingTasksImportsThreadIt(t *testing.T) {
	var seen []int64
	stopped := stoppingFrame(t)
	running := threadingInstance(t, ticking(&seen, -1), nil)
	var finishedOn *rt.Frame
	got := Call(stopped, running, "tick_twice", nil, int64(0), func(fr *rt.Frame, result rt.Result[*rt.List[int64], *rt.List[string]], state rt.Value) rt.Value {
		finishedOn = fr
		return finished[*rt.List[int64]]{result, state}
	}).(finished[*rt.List[int64]])
	if got.result.Tag != rt.TagOk || got.state != int64(2) {
		t.Errorf("tick_twice while stopping = %+v, state %v; want Ok and 2", got.result, got.state)
	}
	if finishedOn == nil || finishedOn.Stopping() {
		t.Error("finish ran on a frame that stops")
	}

	seen = nil
	answering := threadingInstance(t, ticking(&seen, -1), map[string][]int64{"env.tick": {}})
	res, state := callWith(stopped, answering, "tick_twice", nil, int64(0))
	if res.Tag != rt.TagOk || state != int64(0) || seen != nil {
		t.Errorf("tick_twice while stopping, with an answer declared = %+v, state %v, imports given %v; want Ok, 0 and none", res, state, seen)
	}
}

// `_initialize` threads the one state instantiate is given, and with none
// an import it calls fails the instantiation.
func TestState_InitializeThreadsOnlyAStateItIsGiven(t *testing.T) {
	m := mustCompile(t, "initialize")
	var seen []int64
	inst, fail := instantiateThreading(m, DefaultLimit, map[string]Import{"env.tick": ticking(&seen, -1)}, nil, list[rt.Value](int64(7)))
	if fail != nil {
		t.Fatalf("instantiate with a state: %q", slice(fail))
	}
	Drop(inst)
	if !reflect.DeepEqual(seen, []int64{7}) {
		t.Errorf("_initialize's import was given %v, want [7]", seen)
	}
	_, fail = instantiateThreading(m, DefaultLimit, map[string]Import{"env.tick": ticking(&seen, -1)}, nil, nil)
	want := []string{"trapped", "import_failed", "env.tick", "it ran in the module's _initialize, before any call gave it state"}
	if !reflect.DeepEqual(slice(fail), want) {
		t.Errorf("instantiate with no state: %q, want %q", slice(fail), want)
	}
}
