package rt

import (
	"context"
	"runtime"
	"testing"
	"time"
)

// A block's normal end (ScopeFinish) lets a task TaskScopeServe started
// finish, as std::concurrency's `ConcurrentScope.serve` relies on, and fails with the
// first task failure no code observed. A block that unwinds (ScopeExit
// alone) does neither.

// reader starts a task in fr's block with TaskScopeServe, whose inbox is ch,
// that counts what it takes from ch until ch closes. It returns the
// task's handle, found through the block's request, and its count, which
// the task writes before it settles.
func reader(fr *Frame, ch *queue, after func()) (*taskEnd, *int) {
	got := new(int)
	if !TaskScopeServe(fr, Site{}, TaskScopeOfBlock(fr), Closer{q: ch}, func(task *Frame) Unit {
		for takeOpt[int64](task, Site{}, ch).Tag == TagSome {
			*got++
		}
		after()
		return Unit{}
	}, nil) {
		panic("TaskScopeServe refused a block that has not ended")
	}
	served := fr.scope.served.list
	return served[len(served)-1].task, got
}

// TestScopeFinish_DrainsARegisteredTaskBeforeTheCancel: three messages
// still queued when the body ends are all handled, and the task ends on
// its own rather than by the cancel.
func TestScopeFinish_DrainsARegisteredTaskBeforeTheCancel(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	ch := newQueue(8)
	h, got := reader(fr, ch, func() {})
	for i := range int64(3) {
		testPut(fr, Site{}, ch, i)
	}
	ScopeFinish(fr, Site{})
	ScopeExit(fr, Site{})
	if *got != 3 {
		t.Errorf("the task handled %d of 3 queued messages", *got)
	}
	if h.tag != TagCompleted {
		t.Errorf("the task settled as tag %d, want TagCompleted (%d)", h.tag, TagCompleted)
	}
}

// TestScopeFinish_ACancelThatStoppedTheTaskFirstUnwinds: a cancel from
// outside the block stops its task, which settles before the block's end
// waits for it. The block unwinds as canceled, rather than finishing with
// its task stopped halfway.
func TestScopeFinish_ACancelThatStoppedTheTaskFirstUnwinds(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	task := NewFrame(ctx)
	task.inTask = true
	fr := EnterScope(task)
	h := TaskScopeStart(fr, Site{}, TaskScopeOfBlock(fr), func(task *Frame) Unit {
		<-task.Context().Done()
		CancelIfDone(task)
		return Unit{}
	})
	cancel()
	waitLatches(nil, wait{kind: waitTask}, &h.t.end)
	defer func() {
		if _, stopped := recover().(canceled); !stopped {
			t.Error("the block finished normally, with its task stopped by the block's own cancel")
		}
		ScopeExit(fr, Site{})
	}()
	ScopeFinish(fr, Site{})
}

// TestScopeExit_DoesNotDrainWhileUnwinding: ScopeExit alone, the unwinding
// path, closes nothing, so the task parked on its open inbox is canceled.
func TestScopeExit_DoesNotDrainWhileUnwinding(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	ch := newQueue(8)
	h, _ := reader(fr, ch, func() {})
	ScopeExit(fr, Site{})
	if h.tag != TagCanceled {
		t.Errorf("the task settled as tag %d, want TagCanceled (%d)", h.tag, TagCanceled)
	}
	if !testPut(fr, Site{}, ch, int64(1)) {
		t.Error("the unwinding block closed the task's inbox")
	}
}

// TestScopeFinish_RaisesARegisteredTasksTrap: a registered task that
// traps while it handles what was queued fails the block at its end with
// the task's fault, as an await of the task would.
func TestScopeFinish_RaisesARegisteredTasksTrap(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	ch := newQueue(1)
	reader(fr, ch, func() { Trap("boom") })
	err := recoverFault(func() { ScopeFinish(fr, Site{}) })
	ScopeExit(fr, Site{})
	if err == nil {
		t.Fatal("ScopeFinish returned normally after a registered task trapped")
	}
	if err.Msg != "boom" || !err.Awaited {
		t.Errorf("the block failed with %q (awaited %v), want the task's %q as awaited", err.Msg, err.Awaited, "boom")
	}
}

// TestTaskScopeServe_RecordsItsTrapBeforeItLeavesTheList: a served task that
// traps is listed in its block until its failure is recorded, so a block
// that ends as the task traps finds one or the other (ScopeFinish). The
// task leaves the list on its own goroutine, so many rounds look for a
// moment at which neither holds.
func TestTaskScopeServe_RecordsItsTrapBeforeItLeavesTheList(t *testing.T) {
	for range 2000 {
		fr := EnterScope(NewFrame(context.Background()))
		ch := newQueue(1)
		reader(fr, ch, func() { Trap("boom") })
		ch.close()
		for listed := true; listed; runtime.Gosched() {
			fr.scope.served.mu.Lock()
			listed = len(fr.scope.served.list) > 0
			fr.scope.served.mu.Unlock()
		}
		recorded := len(fr.scope.failuresSoFar())
		ScopeExit(fr, Site{})
		if recorded != 1 {
			t.Fatal("the task left the block's list before its trap was recorded")
		}
	}
}

// settle waits for h's task to end without reading its outcome, so the
// task stays unobserved.
func settle[T any](h Task[T]) {
	for {
		h.t.end.mu.Lock()
		done := h.t.end.count == 0
		h.t.end.mu.Unlock()
		if done {
			return
		}
		time.Sleep(time.Millisecond)
	}
}

// TestScopeFinish_RaisesTheFirstUnobservedTrap: tasks whose handles nobody
// read trapped, and the block fails at its normal end with the first trap,
// not the later one.
func TestScopeFinish_RaisesTheFirstUnobservedTrap(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	settle(taskSpawn(fr, Site{}, func(*Frame) Unit { Trap("first"); return Unit{} }))
	settle(taskSpawn(fr, Site{}, func(*Frame) Unit { Trap("second"); return Unit{} }))
	err := recoverFault(func() { ScopeFinish(fr, Site{}) })
	ScopeExit(fr, Site{})
	if err == nil || err.Msg != "first" || !err.Awaited {
		t.Errorf("the block's normal end answered %v, want the first trap as awaited", err)
	}
}

// TestScopeFinish_ATrapReadByOutcomeIsObserved: a trap Task.outcome turned
// into a value does not fail the block, and neither does one ScopeExit
// alone meets on an unwind.
func TestScopeFinish_ATrapReadByOutcomeIsObserved(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	h := taskSpawn(fr, Site{}, func(*Frame) Unit { Trap("read"); return Unit{} })
	if o := TaskOutcomeOf(fr, Site{}, h); o.Tag != TagFailed {
		t.Fatalf("the trapping task's outcome is tag %d, want TagFailed", o.Tag)
	}
	if err := recoverFault(func() { ScopeFinish(fr, Site{}) }); err != nil {
		t.Errorf("the block failed with %q, a trap its body read as a value", err.Msg)
	}
	ScopeExit(fr, Site{})

	unwound := EnterScope(NewFrame(context.Background()))
	settle(taskSpawn(unwound, Site{}, func(*Frame) Unit { Trap("unwound"); return Unit{} }))
	if err := recoverFault(func() { ScopeExit(unwound, Site{}) }); err != nil {
		t.Errorf("ScopeExit alone raised %q", err.Msg)
	}
}

// TestScopeFinish_ACanceledTaskIsSilent: a task the block's end cancels,
// and one its body canceled, fail nothing.
func TestScopeFinish_ACanceledTaskIsSilent(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	canceled := taskSpawn(fr, Site{}, func(inner *Frame) Unit {
		TimerSleep(inner, Duration(time.Hour))
		return Unit{}
	})
	TaskCancel(canceled)
	settle(canceled)
	running := taskSpawn(fr, Site{}, func(inner *Frame) Unit {
		TimerSleep(inner, Duration(time.Hour))
		return Unit{}
	})
	if err := recoverFault(func() { ScopeFinish(fr, Site{}) }); err != nil {
		t.Errorf("the block failed with %q over canceled tasks", err.Msg)
	}
	ScopeExit(fr, Site{})
	if canceled.t.tag != TagCanceled || running.t.tag != TagCanceled {
		t.Errorf("the tasks settled as tags %d and %d, want TagCanceled (%d)", canceled.t.tag, running.t.tag, TagCanceled)
	}
}

// TestTaskScopeServe_OnAnEndedBlockStartsNothing: a block whose context has
// ended starts no task and registers no request.
func TestTaskScopeServe_OnAnEndedBlockStartsNothing(t *testing.T) {
	main := NewFrame(context.Background())
	block := EnterScope(main)
	kept := TaskScopeOfBlock(block)
	ScopeExit(block, Site{})
	ch := newQueue(1)
	ran := false
	if TaskScopeServe(main, Site{}, kept, Closer{q: ch}, func(*Frame) Unit {
		ran = true
		return Unit{}
	}, nil) {
		t.Error("TaskScopeServe started a task on a block that had ended")
	}
	if ran || len(block.scope.served.list) != 0 {
		t.Errorf("ran %v, %d requests registered", ran, len(block.scope.served.list))
	}
}

// TestScopeFinish_WaitsForAStartedTask: a task TaskScopeStart started runs to
// its end before the block's normal end cancels the rest, and the end
// waits for it before it closes a served inbox, so the task's send reaches
// a server still reading.
func TestScopeFinish_WaitsForAStartedTask(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	ch := newQueue(1)
	_, got := reader(fr, ch, func() {})
	gate := make(chan struct{})
	h := TaskScopeStart(fr, Site{}, TaskScopeOfBlock(fr), func(task *Frame) Unit {
		<-gate
		testPut(task, Site{}, ch, int64(1))
		return Unit{}
	})
	go close(gate)
	ScopeFinish(fr, Site{})
	ScopeExit(fr, Site{})
	if h.t.tag != TagCompleted {
		t.Errorf("the started task settled as tag %d, want TagCompleted (%d)", h.t.tag, TagCompleted)
	}
	if *got != 1 {
		t.Errorf("the server handled %d of the started task's 1 message", *got)
	}
}

// TestScopeExit_CancelsAStartedTask: a block that unwinds waits for no
// started task; it cancels it.
func TestScopeExit_CancelsAStartedTask(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	h := TaskScopeStart(fr, Site{}, TaskScopeOfBlock(fr), func(task *Frame) Unit {
		TimerSleep(task, Duration(time.Hour))
		return Unit{}
	})
	ScopeExit(fr, Site{})
	if h.t.tag != TagCanceled {
		t.Errorf("the started task settled as tag %d, want TagCanceled (%d)", h.t.tag, TagCanceled)
	}
}
