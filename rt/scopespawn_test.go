package rt

import (
	"context"
	"testing"
)

// A Scope kept past its block starts nothing: Owner.spawn on it answers a
// task already settled Canceled, without running the body and without a
// trap, read from a frame outside any block.
func TestScopeSpawn_OnAnEndedBlockAnswersACanceledTask(t *testing.T) {
	main := NewFrame(context.Background())
	block := EnterScope(main)
	kept := ScopeOf(block)
	ScopeExit(block, Site{})

	ran := false
	var got Outcome[Unit]
	if err := recoverFault(func() {
		h := ScopeSpawn(main, Site{}, kept, func(*Frame) Unit {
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

// A task started through a Scope from inside a task of another block
// belongs to the Scope's block: it runs after the inner block has ended,
// and the outer block waits for it.
func TestScopeSpawn_TheTaskIsTheNamedBlocks(t *testing.T) {
	outer := EnterScope(NewFrame(context.Background()))
	sc := ScopeOf(outer)
	gate := make(chan struct{})
	done := false
	var h Task[Unit]
	func() {
		defer ScopeExit(outer, Site{})
		inner := EnterScope(outer)
		h = ScopeSpawn(inner, Site{}, sc, func(*Frame) Unit {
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
	return ScopeSpawn(fr, site, ScopeOf(fr), body)
}

// taskSpawnAll is `Task.spawn_all(scope, ...)` for the block fr runs in.
func taskSpawnAll[T, U any](fr *Frame, site Site, src Seq[T], f func(*Frame, T) U, maxRunning int64) *List[Task[U]] {
	return TaskSpawnAll(fr, site, ScopeOf(fr), src, f, maxRunning)
}

// A batch on a block that has ended starts nothing: every handle is a task
// already settled Canceled.
func TestTaskSpawnAll_OnAnEndedBlockAnswersCanceledTasks(t *testing.T) {
	main := NewFrame(context.Background())
	block := EnterScope(main)
	kept := ScopeOf(block)
	ScopeExit(block, Site{})
	ran := false
	hs := TaskSpawnAll(main, Site{}, kept, ListSeq(listFromSlice([]int64{1, 2})), func(*Frame, int64) Unit {
		ran = true
		return Unit{}
	}, 2)
	if hs.Len != 2 || ran {
		t.Fatalf("%d handles, ran %v", hs.Len, ran)
	}
	for c := hs; c != nil; c = c.Tail {
		if c.Head.t.tag != TagCanceled {
			t.Errorf("a handle settled %v, want Canceled", c.Head.t.tag)
		}
	}
}
