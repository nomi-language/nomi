package rt

import (
	"context"
	"slices"
	"testing"
	"time"
)

// What a TaskScope does alike whether it is a block's, the program's or an
// actor's: a task on an actor's scope is the actor's helper, and a flush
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

// TestDrain_ATaskOnAnActorsScopeIsCanceledJustBeforeTheActor: a task a pool
// owns runs through the drain's grace period, which does not wait for it,
// and through the close of a worker started after the pool. It is canceled
// and ends just before the pool closes.
func TestDrain_ATaskOnAnActorsScopeIsCanceledJustBeforeTheActor(t *testing.T) {
	fr, cleanup := programFixture(t)
	defer cleanup()
	scope := TaskScopeOfProgram()

	var log closeLog
	pool := serveActor(t, fr, scope, "pool", &log, nil, nil)
	started := make(chan struct{})
	var task Task[Unit]
	serveActor(t, fr, scope, "worker", &log, nil, func(*Frame) {
		if hasEnded(&task.t.taskEnd) {
			t.Error("the pool's task ended before the worker did")
		}
	})
	task = TaskScopeSpawn(fr, Site{}, TaskScopeOfActor(pool.closer()), loggedSleep(&log, "task", started))
	<-started
	if !flushNow(fr) {
		t.Error("the grace period waits for a task on an actor's scope")
	}

	begin := time.Now()
	DrainProgram()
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

// TestScopeFinish_ATaskOnAnActorsScopeEndsWithItsActor: in a block, a task
// on an actor's scope ends when the actor does, though its handle is
// discarded.
func TestScopeFinish_ATaskOnAnActorsScopeEndsWithItsActor(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	var log closeLog
	actor := scopeActor(t, fr, Closer{}, "actor", &log)
	started := make(chan struct{})
	h := TaskScopeStart(fr, Site{}, TaskScopeOfActor(actor.closer()), loggedSleep(&log, "task", started))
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

// TestTaskScopeFlush_WaitsForSpawnedTasksOnly: on each of the three kinds of
// scope, a flush returns once the scope's spawned task has ended, while an
// actor and a stream's producer on the same scope still run.
func TestTaskScopeFlush_WaitsForSpawnedTasksOnly(t *testing.T) {
	check := func(t *testing.T, fr *Frame, scope TaskScope) {
		t.Helper()
		var log closeLog
		actor := &testActor{name: "actor", inbox: newQueue(1)}
		stream := newQueue(1)
		if !TaskScopeServe(fr, Site{}, scope, actor.closer(), actor.body(&log, nil, nil), nil) ||
			!TaskScopeServe(fr, Site{}, scope, Closer{q: stream}, func(f *Frame) Unit {
				takeOpt[int64](f, Site{}, stream)
				return Unit{}
			}, nil) {
			t.Fatal("the scope refused an actor or a stream")
		}
		release := make(chan struct{})
		h := TaskScopeSpawn(fr, Site{}, scope, func(*Frame) Unit {
			<-release
			return Unit{}
		})
		time.AfterFunc(10*time.Millisecond, func() { close(release) })
		TaskScopeFlush(fr, scope)
		if h.t.tag != TagCompleted {
			t.Errorf("the flush returned with the task at tag %d, want TagCompleted (%d)", h.t.tag, TagCompleted)
		}
		if actor.inbox.isClosed() || stream.isClosed() {
			t.Error("the flush closed the actor or the stream")
		}
	}
	t.Run("a program's scope", func(t *testing.T) {
		fr, cleanup := programFixture(t)
		defer cleanup()
		check(t, fr, TaskScopeOfProgram())
	})
	t.Run("a block's scope", func(t *testing.T) {
		fr := EnterScope(NewFrame(context.Background()))
		defer ScopeExit(fr, Site{})
		check(t, fr, TaskScopeOfBlock(fr))
	})
	t.Run("an actor's scope", func(t *testing.T) {
		fr := EnterScope(NewFrame(context.Background()))
		defer ScopeExit(fr, Site{})
		var log closeLog
		check(t, fr, TaskScopeOfActor(scopeActor(t, fr, Closer{}, "parent", &log).closer()))
	})
}

// TestTaskScopeServe_ABlockRunsTheEndedFunctionHoweverTheTaskEnds: a block that
// cancels an actor's task runs its ended function too.
func TestTaskScopeServe_ABlockRunsTheEndedFunctionHoweverTheTaskEnds(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	started, ended := make(chan struct{}), false
	if !TaskScopeServe(fr, Site{}, TaskScopeOfBlock(fr), Closer{q: newQueue(1), actor: true}, func(f *Frame) Unit {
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
