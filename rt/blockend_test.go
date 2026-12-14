package rt

import (
	"context"
	"testing"
	"time"
)

// A block's normal end (ScopeFinish) lets a task that asked with
// SenderCloseAtBlockEnd finish, as std's `Actor.new` relies on, and fails
// with the first task failure no code observed. A block that unwinds
// (ScopeExit alone) does neither.

// reader spawns a task in fr's block that asks the block's end to close
// ch, then counts what it receives on ch until ch closes. It returns once
// the task has asked, as `Actor.new` does, and the task's handle and its
// count, which the task writes before it settles.
func reader(fr *Frame, ch Channel[int64], after func()) (Task[Unit], *int) {
	ready := ChannelBuffered[Unit](1)
	got := new(int)
	h := TaskSpawn(fr, Site{}, func(task *Frame) Unit {
		SenderCloseAtBlockEnd(task, ch.Sender)
		SenderSend(task, Site{}, ready.Sender, Unit{})
		for ReceiverReceive(task, Site{}, ch.Receiver).Tag == TagSome {
			*got++
		}
		after()
		return Unit{}
	})
	ReceiverReceive(fr, Site{}, ready.Receiver)
	return h, got
}

// TestScopeFinish_DrainsARegisteredTaskBeforeTheCancel: three messages
// still queued when the body ends are all handled, and the task ends on
// its own rather than by the cancel.
func TestScopeFinish_DrainsARegisteredTaskBeforeTheCancel(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	ch := ChannelBuffered[int64](8)
	h, got := reader(fr, ch, func() {})
	for i := range int64(3) {
		SenderSend(fr, Site{}, ch.Sender, i)
	}
	ScopeFinish(fr, Site{})
	ScopeExit(fr, Site{})
	if *got != 3 {
		t.Errorf("the task handled %d of 3 queued messages", *got)
	}
	if h.t.tag != TagCompleted {
		t.Errorf("the task settled as tag %d, want TagCompleted (%d)", h.t.tag, TagCompleted)
	}
}

// TestScopeExit_DoesNotDrainWhileUnwinding: ScopeExit alone, the unwinding
// path, closes nothing, so the task parked on its open channel is canceled.
func TestScopeExit_DoesNotDrainWhileUnwinding(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	ch := ChannelBuffered[int64](8)
	h, _ := reader(fr, ch, func() {})
	ScopeExit(fr, Site{})
	if h.t.tag != TagCanceled {
		t.Errorf("the task settled as tag %d, want TagCanceled (%d)", h.t.tag, TagCanceled)
	}
	if SenderSend(fr, Site{}, ch.Sender, 1).Tag != TagOk {
		t.Error("the unwinding block closed the task's channel")
	}
}

// TestScopeFinish_RaisesARegisteredTasksTrap: a registered task that
// traps while it handles what was queued fails the block at its end with
// the task's fault, as an await of the task would.
func TestScopeFinish_RaisesARegisteredTasksTrap(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	ch := ChannelBuffered[int64](1)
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
	settle(TaskSpawn(fr, Site{}, func(*Frame) Unit { Trap("first"); return Unit{} }))
	settle(TaskSpawn(fr, Site{}, func(*Frame) Unit { Trap("second"); return Unit{} }))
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
	h := TaskSpawn(fr, Site{}, func(*Frame) Unit { Trap("read"); return Unit{} })
	if o := TaskOutcomeOf(fr, Site{}, h); o.Tag != TagFailed {
		t.Fatalf("the trapping task's outcome is tag %d, want TagFailed", o.Tag)
	}
	if err := recoverFault(func() { ScopeFinish(fr, Site{}) }); err != nil {
		t.Errorf("the block failed with %q, a trap its body read as a value", err.Msg)
	}
	ScopeExit(fr, Site{})

	unwound := EnterScope(NewFrame(context.Background()))
	settle(TaskSpawn(unwound, Site{}, func(*Frame) Unit { Trap("unwound"); return Unit{} }))
	if err := recoverFault(func() { ScopeExit(unwound, Site{}) }); err != nil {
		t.Errorf("ScopeExit alone raised %q", err.Msg)
	}
}

// TestScopeFinish_ACanceledTaskIsSilent: a task the block's end cancels,
// and one its body canceled, fail nothing.
func TestScopeFinish_ACanceledTaskIsSilent(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	canceled := TaskSpawn(fr, Site{}, func(inner *Frame) Unit {
		TimerSleep(inner, Duration(time.Hour))
		return Unit{}
	})
	TaskCancel(canceled)
	settle(canceled)
	running := TaskSpawn(fr, Site{}, func(inner *Frame) Unit {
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

// TestSenderCloseAtBlockEnd_OutsideABlockTaskIsAFault: a call from a frame
// that is no block's task names the defect.
func TestSenderCloseAtBlockEnd_OutsideABlockTaskIsAFault(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	defer ScopeExit(fr, Site{})
	ch := ChannelBuffered[int64](1)
	err := recoverFault(func() { SenderCloseAtBlockEnd(fr, ch.Sender) })
	if err == nil || err.Msg != "Sender.close_at_block_end: not called from a concurrent block's task" {
		t.Errorf("the call from a block's own body answered %v", err)
	}
}
