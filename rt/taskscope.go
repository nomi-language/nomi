package rt

import (
	"context"
	"time"
)

// TaskScope is std::concurrency's `ConcurrentScope`: what tasks, actors and streams are
// started on. It is one of three things: the block a `concurrent scope` opens
// (TaskScopeOfBlock), the program's, which `boot`'s `Startup` holds and which lasts
// until the program has shut down (TaskScopeOfProgram), and an actor's own
// (TaskScopeOfActor). An actor's names the block or the program its actor
// runs on, and the actor beside it.
//
// A copyable struct over unexported fields, `Task[T]`'s arrangement, so
// nothing a program lowers reaches inside it. The zero TaskScope is one that
// has ended: it starts nothing.
type TaskScope struct {
	s scope
	// actor is the actor whose scope this is, nil for a block's and the
	// program's.
	actor *server
}

// scope is what runs a TaskScope's tasks: a block (*blockScope) or the
// program (*programScope).
type scope interface {
	// start starts body as a task whose end is t, on fr at site, as how
	// says, and reports false, starting nothing, when the scope has ended.
	start(fr *Frame, site Site, t *taskEnd, body func(*Frame), how taskStart) bool
	// serving is the set that lists the tasks the scope closes as it ends.
	serving() *servers
	// spawned counts the tasks `Task.spawn` started on the scope until each
	// has ended, what `ConcurrentScope.flush` waits for.
	spawned() *latch
}

// taskStart is how a scope starts a task.
type taskStart struct {
	// served is the task's entry when the scope closes it as it ends: one
	// that reads a queue, or one started on an actor's scope. nil for a task
	// `Task.spawn` starts on a block or the program's scope.
	served *server
	// ended, when not nil, runs in the task once its body has ended
	// (TaskScopeServe).
	ended func(*Frame) Unit
	// discarded says the handle is discarded, so a block waits for the
	// task as it ends.
	discarded bool
	// until, when not zero, is a deadline the body's frame answers Go code
	// (TaskScopeSpawnWithTimeout).
	until time.Time
}

// frameContext is the context the body's frame carries, ctx the task's own:
// ctx, or one that answers until as its deadline.
func (how taskStart) frameContext(ctx context.Context) context.Context {
	if how.until.IsZero() {
		return ctx
	}
	return deadlineContext{Context: ctx, at: how.until}
}

// spawned counts the tasks `Task.spawn` started on s itself: an actor's
// scope counts its own, and the scope the actor runs on does not count them.
func (s TaskScope) spawned() *latch {
	if s.actor != nil {
		return &s.actor.spawned
	}
	return s.s.spawned()
}

// TaskScopeSpawn is `Task.spawn(scope, body)` at site: body runs as a task of
// s, whatever block or task fr is in. A scope that has ended runs nothing,
// and answers a task already settled Canceled, so a TaskScope kept past its
// block traps nowhere.
//
// On a block the task is canceled at the block's end if it still runs, and
// its failure is the block's when no code reads it (ScopeFinish). On the
// program's scope it outlives the call, and its failure is reported
// (programScope.start). On an actor's scope it is canceled just before the
// actor closes, or when the actor ends (served.go, "An actor's helpers").
func TaskScopeSpawn[T any](fr *Frame, site Site, s TaskScope, body func(*Frame) T) Task[T] {
	return spawnOn(fr, site, s, taskStart{}, body)
}

// TaskScopeStart is `_ = Task.spawn(scope, body)`, a spawn whose handle is
// discarded: TaskScopeSpawn, but a block's normal end waits for the task to
// finish (ScopeFinish).
func TaskScopeStart[T any](fr *Frame, site Site, s TaskScope, body func(*Frame) T) Task[T] {
	return spawnOn(fr, site, s, taskStart{discarded: true}, body)
}

// TaskScopeSpawnWithTimeout is std's internal `Task.spawn_with_timeout(scope,
// wait, body)`, the spawn under `timer.with_timeout`: TaskScopeSpawn, with the
// task's Go context (Frame.Context) answering a deadline wait from now, or
// the deadline it already had when that is earlier, so a Go host function
// under the body learns when its work will be canceled. The deadline ends
// nothing: `timer.with_timeout` cancels the task when its wait runs out, and
// the task ends as any canceled task does. A wait of zero or less is a
// deadline already reached.
func TaskScopeSpawnWithTimeout[T any](fr *Frame, site Site, s TaskScope, wait Duration, body func(*Frame) T) Task[T] {
	return spawnOn(fr, site, s, taskStart{until: withinDeadline(time.Now(), wait)}, body)
}

func spawnOn[T any](fr *Frame, site Site, s TaskScope, how taskStart, body func(*Frame) T) Task[T] {
	t := newTaskState[T]()
	run := func(f *Frame) { t.value = body(f) }
	if !s.spawn(fr, site, &t.taskEnd, run, how) {
		t.tag = TagCanceled
		t.settle()
	}
	return Task[T]{t: t}
}

func (s TaskScope) spawn(fr *Frame, site Site, t *taskEnd, body func(*Frame), how taskStart) bool {
	if s.s == nil {
		return false
	}
	t.counted = s.spawned()
	if s.actor == nil {
		return s.s.start(fr, site, t, body, how)
	}
	return s.s.serving().start(s, Closer{}, func(e *server) bool {
		how.served = e
		return s.s.start(fr, site, t, body, how)
	})
}

// TaskScopeServe is std's internal `ConcurrentScope.start_serving?(scope, inbox,
// body, ended)`, under std::concurrency's `ConcurrentScope.serve`: body runs as a task of s
// that reads inbox until it closes, and s closes inbox as it ends (served.go),
// so the task handles what is queued and ends. The request is registered
// before the call returns, so a block's body cannot finish first. It reports
// false, starting nothing, when s has ended or its actors have begun to
// close, and std then runs ended itself.
//
// ended runs in the task once body has ended. On the program's scope a task
// the drain cancels does not run it, since the drain closed inbox before. A
// block runs it when it cancels the task too. An actor shuts its inbox in
// ended, so the calls queued for one that has ended answer `Stopped`.
//
// No feed is counted on a queue a block's task serves, as the program's scope
// counts one: the close comes from the block's own frame, a task of the
// program, so a program whose every task waits, that frame among them, is
// deadlocked.
func TaskScopeServe(fr *Frame, site Site, s TaskScope, inbox Closer, body, ended func(*Frame) Unit) bool {
	if s.s == nil {
		return false
	}
	run := func(f *Frame) { body(f) }
	return s.s.serving().start(s, inbox, func(e *server) bool {
		return s.s.start(fr, site, &newTaskState[Unit]().taskEnd, run, taskStart{served: e, ended: ended})
	})
}

// TaskScopeOfActor is std's internal `ConcurrentScope.of_actor(actor)`, under
// `Actor.as_scope(actor)`, for the actor whose inbox actor closes. What it
// starts runs on the scope the actor runs on, and belongs to the actor
// (served.go, "An actor's helpers"). An actor that never started has a
// scope that has ended.
func TaskScopeOfActor(actor Closer) TaskScope {
	if !actor.actor {
		Trap("Actor.as_scope: a stream's queue names no actor")
	}
	e := actor.q.served.Load()
	if e == nil {
		return TaskScope{}
	}
	return TaskScope{s: e.scope, actor: e}
}

// TaskScopeFlush is `ConcurrentScope.flush(scope)`: block until every task
// `Task.spawn` started on s has ended. An actor and a stream's producer run
// until something closes them, so it waits for neither, nor for the tasks an
// actor started on its own scope.
//
// It never cancels the work. A caller that stops waiting, canceled or under
// a `timer.with_timeout` that ran out, leaves the tasks running.
//
// A task is waited for when it was counted in by the time of the call, which
// a spawn does before it returns, and so is one a task started before it
// ended. A task started later is not: a flush is a checkpoint, and closes
// nothing.
func TaskScopeFlush(fr *Frame, s TaskScope) Unit {
	if s.s == nil {
		return Unit{}
	}
	// Never part of a deadlock's report: a flush always could end
	// (wait.couldWake).
	w := wait{kind: waitFlush}
	if fr != nil {
		w.ctx = fr.ctx
	}
	if waitLatches(fr, w, s.spawned()) != 0 {
		raiseCanceled(fr)
	}
	return Unit{}
}
