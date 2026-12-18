package rt

import (
	"context"
	"testing"
	"testing/synctest"
	"time"
)

// TaskEndedWithin waits on the clock in force: a task that ends within the
// wait answers true when it ends, one that does not answers false once the
// wait has passed, and one that has ended answers true even for no wait.
func TestTaskEndedWithin_WaitsOnTheVirtualClock(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		block := EnterScope(NewFrame(context.Background()))
		defer ScopeExit(block, Site{})
		quick := taskSpawn(block, Site{}, func(*Frame) Unit {
			time.Sleep(time.Second)
			return Unit{}
		})
		start := time.Now()
		if !TaskEndedWithin(block, Site{}, EndingOf(quick), Duration(time.Minute)) {
			t.Fatal("a task that ends in a second did not end within a minute")
		}
		if waited := time.Since(start); waited != time.Second {
			t.Fatalf("the wait took %v, want 1s", waited)
		}
		if !TaskEndedWithin(block, Site{}, EndingOf(quick), 0) {
			t.Fatal("a task that has ended did not answer true for no wait")
		}
		held := taskSpawn(block, Site{}, sleeper)
		start = time.Now()
		if TaskEndedWithin(block, Site{}, EndingOf(held), Duration(2*time.Second)) {
			t.Fatal("a task that never ends ended within the wait")
		}
		if waited := time.Since(start); waited != 2*time.Second {
			t.Fatalf("the wait took %v, want 2s", waited)
		}
		TaskCancel(held)
	})
}

// A wait on how a task ends is a cancellation point, as `Task.await` is:
// the waiter's cancel unwinds it while the task it waits for runs on.
func TestTaskEndedWithin_TheWaitersCancelUnwinds(t *testing.T) {
	outer := EnterScope(NewFrame(context.Background()))
	var got Outcome[Unit]
	func() {
		defer ScopeExit(outer, Site{})
		held := taskSpawn(outer, Site{}, sleeper)
		defer TaskCancel(held)
		waiter := taskSpawn(outer, Site{}, func(tf *Frame) Unit {
			TaskEndedWithin(tf, Site{}, EndingOf(held), Duration(time.Hour))
			return Unit{}
		})
		TaskCancel(waiter)
		got = TaskOutcomeOf(outer, Site{}, waiter)
	}()
	if got.Tag != TagCanceled {
		t.Fatalf("the waiter settled %v, want Canceled", got.Tag)
	}
}
