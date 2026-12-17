package rt

import (
	"context"
	"testing"
	"testing/synctest"
	"time"
)

// TasksFirstEnded answers the task that ended first: among tasks that had
// ended before the call, the one that ended earliest, whatever its place in
// the list, and otherwise the first to end while it waits.
func TestTasksFirstEnded_AnswersTheFirstToEnd(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		block := EnterScope(NewFrame(context.Background()))
		defer ScopeExit(block, Site{})
		after := func(d time.Duration) func(*Frame) Unit {
			return func(*Frame) Unit {
				time.Sleep(d)
				return Unit{}
			}
		}
		slow := taskSpawn(block, Site{}, after(3*time.Second))
		late := taskSpawn(block, Site{}, after(2*time.Second))
		early := taskSpawn(block, Site{}, after(time.Second))
		ends := []TaskEnding{EndingOf(slow), EndingOf(late), EndingOf(early)}
		if got := TasksFirstEnded(block, Site{}, ends); got != 2 {
			t.Fatalf("waiting, the first to end answered %d, want 2", got)
		}
		time.Sleep(5 * time.Second)
		if got := TasksFirstEnded(block, Site{}, ends); got != 2 {
			t.Fatalf("all ended, the earliest answered %d, want 2", got)
		}
		if got := TasksFirstEnded(block, Site{}, ends[:2]); got != 1 {
			t.Fatalf("without the earliest, the next answered %d, want 1", got)
		}
	})
}

// A task ends however it ends: one that failed and one that was canceled
// end as one that completed does.
func TestTasksFirstEnded_AFailureAndACancelAreEnds(t *testing.T) {
	block := EnterScope(NewFrame(context.Background()))
	defer ScopeExit(block, Site{})
	failed := taskSpawn(block, Site{}, func(*Frame) Unit {
		Trap("boom")
		return Unit{}
	})
	running := taskSpawn(block, Site{}, sleeper)
	if got := TasksFirstEnded(block, Site{}, []TaskEnding{EndingOf(running), EndingOf(failed)}); got != 1 {
		t.Fatalf("a failed task answered %d, want 1", got)
	}
	if o := TaskOutcomeOf(block, Site{}, failed); o.Tag != TagFailed {
		t.Fatalf("the failure was read before the code read it: %v", o.Tag)
	}
	canceled := taskSpawn(block, Site{}, sleeper)
	TaskCancel(canceled)
	if got := TasksFirstEnded(block, Site{}, []TaskEnding{EndingOf(running), EndingOf(canceled)}); got != 1 {
		t.Fatalf("a canceled task answered %d, want 1", got)
	}
	TaskCancel(running)
}

// One task listed twice, and more tasks than a parker's own entries, wait
// as one listed once does.
func TestTasksFirstEnded_ATaskListedTwiceAndManyTasks(t *testing.T) {
	block := EnterScope(NewFrame(context.Background()))
	defer ScopeExit(block, Site{})
	var ends []TaskEnding
	var running []Task[Unit]
	for range 5 {
		h := taskSpawn(block, Site{}, sleeper)
		running = append(running, h)
		ends = append(ends, EndingOf(h), EndingOf(h))
	}
	go TaskCancel(running[3])
	if got := TasksFirstEnded(block, Site{}, ends); got != 6 {
		t.Fatalf("answered %d, want 6, the first listing of the task canceled", got)
	}
	for _, h := range running {
		TaskCancel(h)
	}
}

// A wait on no task is a fault, not a wait forever.
func TestTasksFirstEnded_NoTaskTraps(t *testing.T) {
	err := recoverFault(func() { TasksFirstEnded(NewFrame(context.Background()), Site{}, nil) })
	if err == nil || err.Msg != "Task.first_ended: no task to wait for" {
		t.Fatalf("got %v, want the no-task fault", err)
	}
}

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

// A wait on how tasks end is a cancellation point, as `Task.await` is: the
// waiter's cancel unwinds it while the task it waits for runs on.
func TestTasksFirstEnded_TheWaitersCancelUnwinds(t *testing.T) {
	outer := EnterScope(NewFrame(context.Background()))
	var got Outcome[Unit]
	func() {
		defer ScopeExit(outer, Site{})
		held := taskSpawn(outer, Site{}, sleeper)
		defer TaskCancel(held)
		waiter := taskSpawn(outer, Site{}, func(tf *Frame) Unit {
			TasksFirstEnded(tf, Site{}, []TaskEnding{EndingOf(held)})
			return Unit{}
		})
		TaskCancel(waiter)
		got = TaskOutcomeOf(outer, Site{}, waiter)
	}()
	if got.Tag != TagCanceled {
		t.Fatalf("the waiter settled %v, want Canceled", got.Tag)
	}
}
