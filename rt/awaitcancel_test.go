package rt

import (
	"context"
	"testing"
	"testing/synctest"
	"time"
)

// std/tasks.nomi: awaiting a task you canceled propagates the cancellation.
// On the main line there is no owner to unwind to, so the program fails with
// AwaitedCanceledTaskText, not the stray-cancellation fault (which names a lowering bug). Inside a task the
// same await is the ordinary unwind, and the awaiter settles Canceled.
//
// Both awaits are covered, because each has its own TagCanceled arm.
func TestTaskAwait_ACanceledTaskOnTheMainLineReportsTheCancel(t *testing.T) {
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
				h := taskSpawn[Unit](block, Site{}, sleeper)
				TaskCancel(h)
				tc.await(block, h)
			})
			if err == nil {
				t.Fatal("awaiting a canceled task on the main line returned normally")
			}
			if err.Msg != AwaitedCanceledTaskText() {
				t.Errorf("the main line was told %q", err.Msg)
			}

			// Inside a task: the awaiter unwinds and settles Canceled.
			outer := EnterScope(NewFrame(context.Background()))
			var got Outcome[Unit]
			func() {
				defer ScopeExit(outer, Site{})
				awaiter := taskSpawn[Unit](outer, Site{}, func(tf *Frame) Unit {
					inner := EnterScope(tf)
					defer ScopeExit(inner, Site{})
					h := taskSpawn[Unit](inner, Site{}, sleeper)
					TaskCancel(h)
					tc.await(inner, h)
					return Unit{}
				})
				got = TaskOutcomeOf(outer, Site{}, awaiter)
			}()
			if got.Tag != TagCanceled {
				t.Errorf("a task awaiting a canceled task settled %v, want Canceled", got.Tag)
			}
		})
	}
}

// A host's stop ends the code it started, and the stop is not a value that
// code reads (spec §16 *Errors and cancellation*): `Task.outcome` on a main
// line whose host's deadline passed unwinds to the host. The host's end
// ends the main line's context and then the task's, and the main line may
// learn of either first, so each order is forced here: the task has settled
// Canceled before the main line reads it, and the main line's wait ends
// while the task has not settled. A `Task.outcome` that answered however
// the task settled, without asking whether its own frame was stopped,
// would answer `Canceled` in the first order and let the code after it run.
func TestTaskOutcome_OnAMainLineItsHostStoppedUnwinds(t *testing.T) {
	settled := func(h Task[Unit]) bool {
		h.t.end.mu.Lock()
		defer h.t.end.mu.Unlock()
		return h.t.end.count == 0
	}
	// unwound runs f on a main line whose host's deadline is an hour away,
	// and reports whether it unwound to the host.
	unwound := func(f func(fr *Frame)) (out bool) {
		host, cancel := context.WithTimeout(context.Background(), time.Hour)
		defer cancel()
		defer func() {
			if r := recover(); r != nil {
				if !Unwound(r) {
					panic(r)
				}
				out = true
			}
		}()
		f(NewHostFrame(host))
		return false
	}
	t.Run("the task settled first", func(t *testing.T) {
		synctest.Test(t, func(t *testing.T) {
			answered := false
			stopped := unwound(func(fr *Frame) {
				block := EnterScope(fr)
				defer ScopeExit(block, Site{})
				h := taskSpawn[Unit](block, Site{}, sleeper)
				// The main line is in no wait while the deadline passes, so
				// the task, woken from its own, settles before the read.
				time.Sleep(2 * time.Hour)
				if !settled(h) || h.t.tag != TagCanceled {
					t.Fatalf("the host's end left the task unsettled or not Canceled (tag %d)", h.t.tag)
				}
				TaskOutcomeOf(block, Site{}, h)
				answered = true
			})
			if answered {
				t.Error("Task.outcome answered on a main line its host had stopped, so the code after it ran")
			}
			if !stopped {
				t.Error("the main line did not unwind to its host")
			}
		})
	})
	t.Run("the main line's wait ended first", func(t *testing.T) {
		synctest.Test(t, func(t *testing.T) {
			gate := make(chan struct{})
			answered := false
			stopped := unwound(func(fr *Frame) {
				block := EnterScope(fr)
				defer ScopeExit(block, Site{})
				// A task in a call into Go that no cancel reaches: it settles
				// only once the main line has unwound.
				h := taskSpawn[Unit](block, Site{}, func(*Frame) Unit {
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
				t.Error("Task.outcome answered on a main line its host had stopped, so the code after it ran")
			}
			if !stopped {
				t.Error("the main line did not unwind to its host")
			}
		})
	})
}

// A task its awaiter canceled is still `Canceled` to that awaiter, whose
// own context has not ended: the read is how a program learns of a
// cancellation it asked for. And a task reading a canceled task after its
// own cancel unwinds, as it would at any other wait.
func TestTaskOutcome_ACanceledTaskIsAValueOnlyToALiveAwaiter(t *testing.T) {
	block := EnterScope(NewFrame(context.Background()))
	defer ScopeExit(block, Site{})
	h := taskSpawn[Unit](block, Site{}, sleeper)
	TaskCancel(h)
	if got := TaskOutcomeOf(block, Site{}, h); got.Tag != TagCanceled {
		t.Fatalf("a task its awaiter canceled read as tag %d, want Canceled", got.Tag)
	}

	reading := make(chan struct{})
	read := false
	awaiter := taskSpawn[Unit](block, Site{}, func(tf *Frame) Unit {
		<-reading
		TaskOutcomeOf(tf, Site{}, h)
		read = true
		return Unit{}
	})
	TaskCancel(awaiter)
	close(reading)
	if got := TaskOutcomeOf(block, Site{}, awaiter); got.Tag != TagCanceled {
		t.Errorf("a canceled task that read a canceled task settled tag %d, want Canceled", got.Tag)
	}
	if read {
		t.Error("a canceled task read a canceled task's outcome as a value and ran on")
	}
}

// sleeper blocks until its task is canceled, then takes the unwind.
func sleeper(tf *Frame) Unit {
	<-tf.Context().Done()
	CancelIfDone(tf)
	return Unit{}
}
