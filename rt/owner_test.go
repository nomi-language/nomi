package rt

import (
	"context"
	"slices"
	"testing"
	"time"
)

// What an Owner does alike whether it is a block's, a program's or an
// actor's: a task on an actor's owner is the actor's helper, and a flush
// waits for the tasks `Task.spawn` started and for nothing else.

// loggedSleep is a task body that sleeps until it is canceled and then records
// name.
func loggedSleep(log *closeLog, name string, started chan<- struct{}) func(*Frame) Unit {
	return func(f *Frame) Unit {
		defer log.add(name)
		close(started)
		TimerSleep(f, Duration(time.Hour))
		return Unit{}
	}
}

// TestDrain_ATaskOnAnActorsOwnerIsCanceledJustBeforeTheActor: a task a pool
// owns runs through the drain's grace period, which does not wait for it,
// and through the close of a worker started after the pool. It is canceled
// and ends just before the pool closes.
func TestDrain_ATaskOnAnActorsOwnerIsCanceledJustBeforeTheActor(t *testing.T) {
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	o := newTestOwner(fr, Duration(5*time.Second))

	var log closeLog
	pool := serveActor(t, fr, o, "pool", &log, nil, nil)
	started := make(chan struct{})
	var task Task[Unit]
	serveActor(t, fr, o, "worker", &log, nil, func(*Frame) {
		if hasEnded(&task.t.taskEnd) {
			t.Error("the pool's task ended before the worker did")
		}
	})
	task = OwnerSpawn(fr, Site{}, OwnerOfActor(pool.closer()), loggedSleep(&log, "task", started))
	<-started
	if !flushNow(fr, o.o.(*supervisor)) {
		t.Error("the grace period waits for a task on an actor's owner")
	}

	begin := time.Now()
	DrainSupervisors()
	if elapsed := time.Since(begin); elapsed > 2*time.Second {
		t.Errorf("the drain took %v: it waited for the pool's task", elapsed)
	}

	if got, want := log.all(), []string{"worker", "task", "pool"}; !slices.Equal(got, want) {
		t.Errorf("the tasks ended in the order %v, want %v", got, want)
	}
	if task.t.tag != TagCanceled {
		t.Errorf("the pool's task settled as tag %d, want TagCanceled (%d)", task.t.tag, TagCanceled)
	}
}

// TestScopeFinish_ATaskOnAnActorsOwnerEndsWithItsActor: in a block, a task
// on an actor's owner ends when the actor does, though its handle is
// discarded.
func TestScopeFinish_ATaskOnAnActorsOwnerEndsWithItsActor(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	var log closeLog
	actor := scopeActor(t, fr, Closer{}, "actor", &log)
	started := make(chan struct{})
	h := OwnerStart(fr, Site{}, OwnerOfActor(actor.closer()), loggedSleep(&log, "task", started))
	<-started

	actor.inbox.close()

	if got := TaskOutcomeOf(fr, Site{}, h); got.Tag != TagCanceled {
		t.Errorf("the task settled as tag %d, want TagCanceled (%d)", got.Tag, TagCanceled)
	}
	ScopeFinish(fr, Site{})
	ScopeExit(fr, Site{})
	if got, want := log.all(), []string{"actor", "task"}; !slices.Equal(got, want) {
		t.Errorf("the tasks ended in the order %v, want %v", got, want)
	}
}

// TestOwnerFlush_WaitsForSpawnedTasksOnly: on each of the three kinds of
// owner, a flush returns once the owner's spawned task has ended, while an
// actor and a stream's producer on the same owner still run.
func TestOwnerFlush_WaitsForSpawnedTasksOnly(t *testing.T) {
	check := func(t *testing.T, fr *Frame, o Owner) {
		t.Helper()
		var log closeLog
		actor := &testActor{name: "actor", inbox: newQueue(1)}
		stream := newQueue(1)
		if !OwnerServe(fr, Site{}, o, actor.closer(), actor.body(&log, nil, nil), nil) ||
			!OwnerServe(fr, Site{}, o, Closer{q: stream}, func(f *Frame) Unit {
				takeOpt[int64](f, Site{}, stream)
				return Unit{}
			}, nil) {
			t.Fatal("the owner refused an actor or a stream")
		}
		release := make(chan struct{})
		h := OwnerSpawn(fr, Site{}, o, func(*Frame) Unit {
			<-release
			return Unit{}
		})
		if got := OwnerUnfinished(o); got != 1 {
			t.Errorf("%d tasks are unfinished, want 1", got)
		}
		time.AfterFunc(10*time.Millisecond, func() { close(release) })
		OwnerFlush(fr, o)
		if h.t.tag != TagCompleted {
			t.Errorf("the flush returned with the task at tag %d, want TagCompleted (%d)", h.t.tag, TagCompleted)
		}
		if actor.inbox.isClosed() || stream.isClosed() {
			t.Error("the flush closed the actor or the stream")
		}
	}
	t.Run("a program's owner", func(t *testing.T) {
		fr, cleanup := supervisorFixture(t)
		defer cleanup()
		check(t, fr, newTestOwner(fr, Duration(time.Second)))
	})
	t.Run("a block's owner", func(t *testing.T) {
		fr := EnterScope(NewFrame(context.Background()))
		defer ScopeExit(fr, Site{})
		check(t, fr, ScopeOwner(fr))
	})
	t.Run("an actor's owner", func(t *testing.T) {
		fr := EnterScope(NewFrame(context.Background()))
		defer ScopeExit(fr, Site{})
		var log closeLog
		check(t, fr, OwnerOfActor(scopeActor(t, fr, Closer{}, "parent", &log).closer()))
	})
}

// TestOwnerServe_ABlockRunsTheEndedFunctionHoweverTheTaskEnds: a block that
// cancels an actor's task runs its ended function too.
func TestOwnerServe_ABlockRunsTheEndedFunctionHoweverTheTaskEnds(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	started, ended := make(chan struct{}), false
	if !OwnerServe(fr, Site{}, ScopeOwner(fr), Closer{q: newQueue(1), actor: true}, func(f *Frame) Unit {
		close(started)
		TimerSleep(f, Duration(time.Hour))
		return Unit{}
	}, func(*Frame) Unit {
		ended = true
		return Unit{}
	}) {
		t.Fatal("the block refused the actor")
	}
	<-started
	ScopeExit(fr, Site{})
	if !ended {
		t.Error("the block canceled the task and its ended function did not run")
	}
}
