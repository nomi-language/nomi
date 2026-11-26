package rt

import (
	"context"
	"testing"
	"testing/synctest"
	"time"
)

// std/tasks.nomi: awaiting a task you cancelled propagates the cancellation.
// On the main line there is no owner to unwind to, so the program fails with
// AwaitedCancelledTaskText — not the deadline text (no deadline exists) and not
// the stray-cancellation fault (which names a lowering bug). Inside a task the
// same await is the ordinary unwind, and the awaiter settles Cancelled.
//
// Both awaits are covered, because each has its own TagCancelled arm.
func TestTaskAwait_ACancelledTaskOnTheMainLineReportsTheCancel(t *testing.T) {
	for _, tc := range []struct {
		name  string
		await func(fr *Frame, h Task[Unit])
	}{
		{"await", func(fr *Frame, h Task[Unit]) { TaskAwait(fr, Site{}, h) }},
		{"await_all", func(fr *Frame, h Task[Unit]) { TaskAwaitAll(fr, Site{}, listFromSlice([]Task[Unit]{h})) }},
	} {
		t.Run(tc.name, func(t *testing.T) {
			block := EnterScope(NewFrame(context.Background()))
			err := recoverFault(func() {
				defer ScopeExit(block, Site{})
				h := TaskSpawn[Unit](block, Site{}, sleeper)
				TaskCancel(h)
				tc.await(block, h)
			})
			if err == nil {
				t.Fatal("awaiting a cancelled task on the main line returned normally")
			}
			if err.Msg != AwaitedCancelledTaskText() {
				t.Errorf("the main line was told %q", err.Msg)
			}

			// Inside a task: the awaiter unwinds and settles Cancelled.
			outer := EnterScope(NewFrame(context.Background()))
			var got Outcome[Unit]
			func() {
				defer ScopeExit(outer, Site{})
				awaiter := TaskSpawn[Unit](outer, Site{}, func(tf *Frame) Unit {
					inner := EnterScope(tf)
					defer ScopeExit(inner, Site{})
					h := TaskSpawn[Unit](inner, Site{}, sleeper)
					TaskCancel(h)
					tc.await(inner, h)
					return Unit{}
				})
				got = TaskOutcomeOf(outer, Site{}, awaiter)
			}()
			if got.Tag != TagCancelled {
				t.Errorf("a task awaiting a cancelled task settled %v, want Cancelled", got.Tag)
			}
		})
	}
}

// A deadline that passes stops the code under it, and its timeout is not a
// value that code reads (spec §16 *Errors and cancellation*): `Task.outcome`
// on the main line, under the deadline that also stopped the task, ends with
// the deadline's error. The deadline ends the main line's context and then
// the task's, and the main line may learn of either first, so each order is
// forced here: the task has settled Cancelled before the main line reads it,
// and the main line's wait ends while the task has not settled. A
// `Task.outcome` that answered however the task settled, without asking
// whether its own frame was stopped, would answer `Cancelled` in the first
// order and let the code after it run.
func TestTaskOutcome_UnderADeadlineThatPassedAnswersTheDeadline(t *testing.T) {
	settled := func(h Task[Unit]) bool {
		h.t.end.mu.Lock()
		defer h.t.end.mu.Unlock()
		return h.t.end.count == 0
	}
	t.Run("the task settled first", func(t *testing.T) {
		synctest.Test(t, func(t *testing.T) {
			fr, release := EnterDeadline(NewFrame(context.Background()), ContextWithTimeout(ContextRoot(), Duration(time.Hour)))
			defer release()
			answered := false
			err := recoverFault(func() {
				block := EnterScope(fr)
				defer ScopeExit(block, Site{})
				h := TaskSpawn[Unit](block, Site{}, sleeper)
				// The main line is in no wait while the deadline passes, so
				// the task, woken from its own, settles before the read.
				time.Sleep(2 * time.Hour)
				if !settled(h) || h.t.tag != TagCancelled {
					t.Fatalf("the deadline left the task unsettled or not Cancelled (tag %d)", h.t.tag)
				}
				TaskOutcomeOf(block, Site{}, h)
				answered = true
			})
			if answered {
				t.Error("Task.outcome answered under a deadline that had passed, so the code after it ran")
			}
			if err == nil || err.Msg != MainDeadlineFault {
				t.Errorf("the main line ended with %v, want the deadline's error", err)
			}
		})
	})
	t.Run("the main line's wait ended first", func(t *testing.T) {
		synctest.Test(t, func(t *testing.T) {
			fr, release := EnterDeadline(NewFrame(context.Background()), ContextWithTimeout(ContextRoot(), Duration(time.Hour)))
			defer release()
			gate := make(chan struct{})
			answered := false
			err := recoverFault(func() {
				block := EnterScope(fr)
				defer ScopeExit(block, Site{})
				// A task in a call into Go that no cancel reaches: it settles
				// only once the main line has unwound.
				h := TaskSpawn[Unit](block, Site{}, func(*Frame) Unit {
					<-gate
					return Unit{}
				})
				defer func() {
					if settled(h) {
						t.Error("the task settled before the main line's wait ended")
					}
					close(gate)
				}()
				TaskOutcomeOf(block, Site{}, h)
				answered = true
			})
			if answered {
				t.Error("Task.outcome answered under a deadline that had passed, so the code after it ran")
			}
			if err == nil || err.Msg != MainDeadlineFault {
				t.Errorf("the main line ended with %v, want the deadline's error", err)
			}
		})
	})
}

// A task its awaiter cancelled is still `Cancelled` to that awaiter, whose
// own context has not ended: the read is how a program learns of a
// cancellation it asked for. And a task reading a cancelled task after its
// own cancel unwinds, as it would at any other wait.
func TestTaskOutcome_ACancelledTaskIsAValueOnlyToALiveAwaiter(t *testing.T) {
	block := EnterScope(NewFrame(context.Background()))
	defer ScopeExit(block, Site{})
	h := TaskSpawn[Unit](block, Site{}, sleeper)
	TaskCancel(h)
	if got := TaskOutcomeOf(block, Site{}, h); got.Tag != TagCancelled {
		t.Fatalf("a task its awaiter cancelled read as tag %d, want Cancelled", got.Tag)
	}

	reading := make(chan struct{})
	read := false
	awaiter := TaskSpawn[Unit](block, Site{}, func(tf *Frame) Unit {
		<-reading
		TaskOutcomeOf(tf, Site{}, h)
		read = true
		return Unit{}
	})
	TaskCancel(awaiter)
	close(reading)
	if got := TaskOutcomeOf(block, Site{}, awaiter); got.Tag != TagCancelled {
		t.Errorf("a cancelled task that read a cancelled task settled tag %d, want Cancelled", got.Tag)
	}
	if read {
		t.Error("a cancelled task read a cancelled task's outcome as a value and ran on")
	}
}

// sleeper blocks until its task is cancelled, then takes the unwind.
func sleeper(tf *Frame) Unit {
	<-tf.Context().Done()
	CancelIfDone(tf)
	return Unit{}
}
