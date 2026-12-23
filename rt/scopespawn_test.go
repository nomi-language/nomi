package rt

import (
	"context"
	"testing"
)

// An Owner kept past its block starts nothing: Task.spawn on it answers a
// task already settled Canceled, without running the body and without a
// trap, read from a frame outside any block.
func TestOwnerSpawn_OnAnEndedBlockAnswersACanceledTask(t *testing.T) {
	main := NewFrame(context.Background())
	block := EnterScope(main)
	kept := ScopeOwner(block)
	ScopeExit(block, Site{})

	ran := false
	var got Outcome[Unit]
	if err := recoverFault(func() {
		h := OwnerSpawn(main, Site{}, kept, func(*Frame) Unit {
			ran = true
			return Unit{}
		})
		got = TaskOutcomeOf(main, Site{}, h)
	}); err != nil {
		t.Fatalf("spawn on an ended block trapped: %s", err.Msg)
	}
	if ran {
		t.Error("the body ran on a block that had ended")
	}
	if got.Tag != TagCanceled {
		t.Errorf("the task settled %v, want Canceled", got.Tag)
	}
}

// A task started through an Owner from inside a task of another block
// belongs to the Owner's block: it runs after the inner block has ended,
// and the outer block waits for it.
func TestOwnerSpawn_TheTaskIsTheNamedBlocks(t *testing.T) {
	outer := EnterScope(NewFrame(context.Background()))
	sc := ScopeOwner(outer)
	gate := make(chan struct{})
	done := false
	var h Task[Unit]
	func() {
		defer ScopeExit(outer, Site{})
		inner := EnterScope(outer)
		h = OwnerSpawn(inner, Site{}, sc, func(*Frame) Unit {
			<-gate
			done = true
			return Unit{}
		})
		ScopeFinish(inner, Site{})
		ScopeExit(inner, Site{})
		close(gate)
		if got := TaskOutcomeOf(outer, Site{}, h); got.Tag != TagCompleted {
			t.Errorf("the task settled %v after the inner block ended, want Completed", got.Tag)
		}
	}()
	if !done {
		t.Error("the outer block ended before its task did")
	}
}

// taskSpawn is `Task.spawn(scope, body)` for the block fr runs in, fr a
// block's frame or one of its tasks', as these tests write a spawn.
func taskSpawn[T any](fr *Frame, site Site, body func(*Frame) T) Task[T] {
	return OwnerSpawn(fr, site, ScopeOwner(fr), body)
}
