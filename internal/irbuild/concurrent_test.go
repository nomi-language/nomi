package irbuild

import (
	"slices"
	"testing"
)

// `concurrent { }` and `std/tasks`. See concurrent.go.

// TestConcurrent_TaskRowNamesRTsOwnType is the shape guard on the
// (std/tasks, Task) stdGenHostSpecs row.
func TestConcurrent_TaskRowNamesRTsOwnType(t *testing.T) {
	if taskSpec == nil {
		t.Fatal("stdGenHostSpecs has no (std/tasks, Task) row, so no Task<T> forms and taskHandleKind panics")
	}
	if want := []string{"T"}; !slices.Equal(taskSpec.params, want) {
		t.Errorf("the row declares params %v, want %v — genHostNames writes the argument list from them", taskSpec.params, want)
	}
	// NO BOUND, asserted rather than assumed: `bounds: nil` demands a
	// declaration with no constraint at all, and a std edit adding one must
	// produce no anchor rather than lower past a constraint nothing discharges.
	if taskSpec.bounds != nil {
		t.Error("the Task row declares a bound; nothing in this builder discharges one")
	}
	// AND THE END-TO-END POSITIVE: a program mentioning `Task<Int>` gets a kind,
	// which the three checks above do not establish between them.
	g := &gen{}
	handle := g.taskHandleKind(kindInt)
	if got := handle.nomi(); got != "Task<Int>" {
		t.Errorf("Task<Int> renders as %q, want rt.Task[int64]", got)
	}
	if payload, isTask := taskElem(handle); !isTask || payload != kindInt {
		t.Errorf("taskElem(Task<Int>) = (%v, %v), want (Int, true)", payload.nomi(), isTask)
	}
	_ = g
}
