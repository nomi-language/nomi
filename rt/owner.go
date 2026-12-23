package rt

import (
	"context"
	"sync/atomic"
	"time"
)

// Owner is std::tasks' `Owner`: what tasks, actors and streams are started
// on. It is one of three things: the block a `concurrent scope` opens
// (ScopeOwner), an owner `boot` makes, which lasts as long as the program
// (OwnerNewExact), and an actor's own (OwnerOfActor). An actor's names the
// block or the program's owner its actor runs on, and the actor beside it.
//
// A copyable struct over unexported fields, `Task[T]`'s arrangement, so
// nothing a program lowers reaches inside it. The zero Owner is one that has
// ended: it starts nothing.
type Owner struct {
	o owner
	// actor is the actor whose owner this is, nil for a block's and a
	// program's.
	actor *server
}

// owner is what runs an Owner's tasks: a block (*blockScope) or a program's
// owner (*supervisor).
type owner interface {
	// start starts body as a task whose end is t, on fr at site, as how
	// says, and reports false, starting nothing, when the owner has ended.
	start(fr *Frame, site Site, t *taskEnd, body func(*Frame), how taskStart) bool
	// serving is the set that lists the tasks the owner closes as it ends.
	serving() *servers
	// spawned counts the tasks `Task.spawn` started on the owner.
	spawned() *spawnCount
}

// taskStart is how an owner starts a task.
type taskStart struct {
	// served is the task's entry when the owner closes it as it ends: one
	// that reads a queue, or one started on an actor's owner. nil for a task
	// `Task.spawn` starts on a block or a program's owner.
	served *server
	// ended, when not nil, runs in the task once it will not run again.
	ended func(*Frame) Unit
	// discarded says the handle is discarded, so a block waits for the
	// task as it ends.
	discarded bool
	// until, when not zero, is a deadline the body's frame answers Go code
	// (OwnerSpawnWithTimeout).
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

// spawnCount counts the tasks `Task.spawn` started on one owner. A nil
// count, a served task's, counts nothing.
type spawnCount struct {
	// live counts each task until it has ended, what `Owner.flush` waits
	// for.
	live latch
	// unfinished counts each task until its body will not run again, which
	// is before its ended function runs: what `Owner.unfinished` answers.
	unfinished atomic.Int64
}

// began counts a task in, before it starts, so a flush that begins after
// the spawn returned always sees it.
func (c *spawnCount) began() {
	if c != nil {
		c.live.add(1)
		c.unfinished.Add(1)
	}
}

// finished counts out a task whose body will not run again.
func (c *spawnCount) finished() {
	if c != nil {
		c.unfinished.Add(-1)
	}
}

// ended counts out a task that has ended, waking the flushes.
func (c *spawnCount) ended() {
	if c != nil {
		c.live.add(-1)
	}
}

// count is the count of the tasks `Task.spawn` started on o itself: an
// actor's owner counts its own, and the owner the actor runs on does not
// count them.
func (o Owner) count() *spawnCount {
	if o.actor != nil {
		return &o.actor.spawned
	}
	return o.o.spawned()
}

// OwnerSpawn is `Task.spawn(owner, body)` at site: body runs as a task of
// o, whatever block or task fr is in. An owner that has ended runs nothing,
// and answers a task already settled Canceled, so an Owner kept past its
// block traps nowhere.
//
// On a block the task is canceled at the block's end if it still runs, and
// its failure is the block's when no code reads it (ScopeFinish). On a
// program's owner it outlives the call, under the owner's restart policy
// (supervisor.start). On an actor's owner it is canceled just before the
// actor closes, or when the actor's run ends (served.go, "An actor's
// helpers").
func OwnerSpawn[T any](fr *Frame, site Site, o Owner, body func(*Frame) T) Task[T] {
	return spawnOn(fr, site, o, taskStart{}, body)
}

// OwnerStart is `_ = Task.spawn(owner, body)`, a spawn whose handle is
// discarded: OwnerSpawn, but a block's normal end waits for the task to
// finish (ScopeFinish).
func OwnerStart[T any](fr *Frame, site Site, o Owner, body func(*Frame) T) Task[T] {
	return spawnOn(fr, site, o, taskStart{discarded: true}, body)
}

// OwnerSpawnWithEnd is std's internal `Owner.spawn_with_end(owner, body,
// ended)`: OwnerStart, and ended run once in the task when it has ended for
// good. std::jobs starts each run with it, whose ended tells the claimer a
// place is free.
func OwnerSpawnWithEnd[T any](fr *Frame, site Site, o Owner, body func(*Frame) T, ended func(*Frame) Unit) Task[T] {
	return spawnOn(fr, site, o, taskStart{discarded: true, ended: ended}, body)
}

// OwnerSpawnWithTimeout is std's internal `Task.spawn_with_timeout(owner,
// wait, body)`, the spawn under `timer.with_timeout`: OwnerSpawn, with the
// task's Go context (Frame.Context) answering a deadline wait from now, or
// the deadline it already had when that is earlier, so a Go host function
// under the body learns when its work will be canceled. The deadline ends
// nothing: `timer.with_timeout` cancels the task when its wait runs out, and
// the task ends as any canceled task does. A wait of zero or less is a
// deadline already reached.
func OwnerSpawnWithTimeout[T any](fr *Frame, site Site, o Owner, wait Duration, body func(*Frame) T) Task[T] {
	return spawnOn(fr, site, o, taskStart{until: withinDeadline(time.Now(), wait)}, body)
}

func spawnOn[T any](fr *Frame, site Site, o Owner, how taskStart, body func(*Frame) T) Task[T] {
	t := newTaskState[T]()
	// The value is the last run's: a run that fails writes none, and a
	// program's owner runs the body again only after a failure or, for
	// Permanent, after a return.
	run := func(f *Frame) { t.value = body(f) }
	if !o.spawn(fr, site, &t.taskEnd, run, how) {
		t.tag = TagCanceled
		t.settle()
	}
	return Task[T]{t: t}
}

func (o Owner) spawn(fr *Frame, site Site, t *taskEnd, body func(*Frame), how taskStart) bool {
	if o.o == nil {
		return false
	}
	t.counted = o.count()
	if o.actor == nil {
		return o.o.start(fr, site, t, body, how)
	}
	return o.o.serving().start(o, Closer{}, func(e *server) bool {
		how.served = e
		return o.o.start(fr, site, t, body, how)
	})
}

// OwnerServe is std's internal `Owner.start_serving?(owner, inbox, body,
// ended)`, under std::tasks' `Owner.serve`: body runs as a task of o that
// reads inbox until it closes, and o closes inbox as it ends (served.go), so
// the task handles what is queued and ends. The request is registered
// before the call returns, so a block's body cannot finish first. It reports
// false, starting nothing, when o has ended or its actors have begun to
// close, and std then runs ended itself.
//
// ended runs in the task once it will not run again. A program's owner runs
// it after the body returned and is not restarted, or once it gave up on the
// task; a task the drain cancels does not run it, since the drain closed
// inbox before. A block runs it when it cancels the task too. An actor shuts
// its inbox in ended, so the calls queued for one that will not run again
// answer `Stopped`.
//
// No feed is counted on a queue a block's task serves, as a program's owner
// counts one: the close comes from the block's own frame, a task of the
// program, so a program whose every task waits, that frame among them, is
// deadlocked.
func OwnerServe(fr *Frame, site Site, o Owner, inbox Closer, body, ended func(*Frame) Unit) bool {
	if o.o == nil {
		return false
	}
	run := func(f *Frame) { body(f) }
	return o.o.serving().start(o, inbox, func(e *server) bool {
		return o.o.start(fr, site, &newTaskState[Unit]().taskEnd, run, taskStart{served: e, ended: ended})
	})
}

// OwnerOfActor is std's internal `Owner.of_actor(actor)`, under
// `Actor.as_owner(actor)`, for the actor whose inbox actor closes. What it
// starts runs on the owner the actor runs on, and belongs to the actor
// (served.go, "An actor's helpers"). An actor that never started has an
// owner that has ended.
func OwnerOfActor(actor Closer) Owner {
	if !actor.actor {
		Trap("Actor.as_owner: a stream's queue names no actor")
	}
	e := actor.q.served.Load()
	if e == nil {
		return Owner{}
	}
	return Owner{o: e.owner, actor: e}
}

// OwnerFlush is `Owner.flush(owner)`: block until every task `Task.spawn`
// started on o has ended. An actor and a stream's producer run until
// something closes them, so it waits for neither, nor for the tasks an
// actor started on its own owner.
//
// It never cancels the work. A caller that stops waiting, canceled or under
// a `timer.with_timeout` that ran out, leaves the tasks running.
//
// A task is waited for when it was counted in by the time of the call, which
// a spawn does before it returns, and so is one a task started before it
// ended. A task started later is not: a flush is a checkpoint, and closes
// nothing.
func OwnerFlush(fr *Frame, o Owner) Unit {
	if o.o == nil {
		return Unit{}
	}
	// A wait object's wait, so a task blocked here counts as waiting for its
	// own owner's drain (taskRegistry.settled). Never part of a deadlock's
	// report: a flush always could end (wait.couldWake).
	w := wait{kind: waitFlush}
	if fr != nil {
		w.ctx = fr.ctx
	}
	if waitLatches(fr, w, &o.count().live) != 0 {
		raiseCanceled(fr)
	}
	return Unit{}
}

// OwnerUnfinished is std's internal `Owner.unfinished(owner)`: how many of
// the tasks `Task.spawn` started on o may still run their body, those
// running and those waiting out a backoff before a restart. A task leaves
// the count before its ended function runs (OwnerSpawnWithEnd), so a task
// told by that function that a place is free reads a count without it.
// std::jobs' claimer reads it to know how many of its runs are still going,
// which a restart of the claimer does not forget.
func OwnerUnfinished(o Owner) int64 {
	if o.o == nil {
		return 0
	}
	return o.count().unfinished.Load()
}
