package rt

import (
	"context"
	"slices"
	"sync"
	"sync/atomic"
	"time"
)

// The tasks an owner serves a queue with (`Owner.serve`), and the order the
// owner closes them in as it ends. A block's end (ScopeFinish) and the
// supervisors' drain (drainSupervisors) both end them through one servers
// set: a block's own, or the supervisor registry's, which holds the served
// tasks of every supervisor, since the program drains them together.
//
// # Streams first, then actors in reverse order of start
//
// A stream's queue (StreamQueueCloser) closes when its owner begins to end:
// a block's after the tasks `Owner.spawn` started have ended, the
// supervisors' when the drain starts (closeStreams). A task that reads a
// stream until it ends then ends too, and the drain does not wait out a
// grace period for it.
//
// An actor's inbox (ActorInboxCloser) closes later: once a block's spawned
// tasks have ended, or once every supervisor's ordinary tasks have had their
// grace period and been canceled. The actors then close one at a time, the
// one started last first (closeNext), and the owner waits for each to end,
// its queued messages handled and its `stopped` function run, before it
// closes the next. Erlang's supervisor stops its children in this order.
// An actor holds what it calls when it is started, so what it calls was
// started before it and is still open while it closes, whichever owner
// holds each: std::jobs' claimer, started in `main` under the worker's
// supervisor, releases its jobs to a queue agent `boot` started under
// another one. A call to an actor that has closed answers `Stopped` at
// once.
//
// The order is the order of start across the program (serveStarts), so it
// holds between supervisors, and between a block's actors and the
// supervisors' too, though a block always ends on its own.
//
// # An actor's helpers
//
// A task served under `Actor.owner(actor)` (ActorOwnerOf) belongs to that
// actor, its parent: a connection a pool opens on a caller's task, long
// after the pool started. It is listed in the parent's set, and in the
// close order it sits at the parent's place, not at its own start: the set
// closes the parent's helpers just before the parent, the one started last
// first, whenever they were started. closeNext walks down from the actor
// started last among the owner's own to its helper started last, and on to
// that helper's own, and closes the first that has none open. So a
// connection opened during `main` still serves the worker that `main`
// started before it, whose `stopped` function goes through the pool.
//
// Once the first actor closes, the set starts nothing more of its own: a
// serve then answers false, and std's `Owner.serve` runs `ended` at once,
// as on an owner that has ended. So an actor's `stopped` function that
// starts an actor adds no step to the end. A helper of an actor the set
// has not closed still starts, since it closes before that actor and the
// phase's time bound holds it: an actor's `stopped` function may call a
// pool that opens a fresh connection. A helper of an actor that has closed
// or ended does not start.
//
// A helper ends with its parent's run (endRun): when the parent's body
// returns, traps or is canceled, the set closes the queue of each helper
// that run started, as the owner would. A supervisor that starts the
// parent again starts it with no helpers; each run has its number (run),
// and a helper belongs to the run that was current when it started. When
// the parent ends for good (remove), the set closes the helpers left.
//
// # What a run sends itself
//
// A message the task sends its own queue with a delay (`Actor.cast_after`
// from the actor's handler or its first state, ActorInboxPutAfter) belongs
// to the run that sent it, as a helper does. The run's end, endRun or
// remove, drops it (dropRun): a timer still pending is stopped and stops
// counting as a feeder of the queue, and a message queued and not yet
// taken is taken out. A supervisor ends a run before it starts the next,
// so the old run's end never drops what the new run sends. A message any
// other task sends, a helper among them, is no run's and still arrives.
//
// A restarted actor keeps its place: its entry is made once, at
// `Owner.serve`, and lives until its task ends for good.

// serveStarts numbers each served task as it starts, across the program.
var serveStarts atomic.Uint64

// server is one served task: its queue, whether the queue is an actor's
// inbox, the task's end, and what stops it.
type server struct {
	// at orders the task's start among every served task's.
	at    uint64
	q     *queue
	actor bool
	// in is the set that lists the task.
	in *servers
	// task is the task's end, which settles when it has ended for good.
	task *taskEnd
	// cancel stops the task; nil for a block's, which the block cancels.
	cancel context.CancelFunc
	// group is the supervisor the task runs under, nil for a block's.
	group *supervisor
	// scope is the block the task runs in, nil for a supervisor's.
	scope *blockScope
	// closed says the owner closed q as it ended, or the parent's run that
	// started the task ended, so a supervisor does not start the task again
	// (runWithRestarts).
	closed atomic.Bool

	// parent is the actor the task belongs to (`Actor.owner`), nil for one
	// of the owner's own, and parentRun the parent's run that started it.
	// Fixed at start.
	parent    *server
	parentRun uint64
	// run numbers the task's current run: endRun counts each run that
	// ends. ended says the task has ended for good (remove). Both guarded
	// by in.mu.
	run   uint64
	ended bool
	// after holds the timers of the messages the task's current run sent
	// its own queue with a delay that are still pending (pend). Guarded by
	// in.mu.
	after map[*time.Timer]struct{}
}

// servesActor reports whether e's task serves an actor's inbox, an agent's
// among them. Such a task is no ordinary task of its supervisor: it takes
// no `max_running` slot, and a flush and the drain's grace period do not
// wait for it (supervisor.ordinary). A nil e, a task that serves no queue,
// never does.
func (e *server) servesActor() bool {
	return e != nil && e.actor
}

// closedByOwner reports whether e's owner closed its queue as it ended. A
// nil e, a task that serves no queue, never is.
func (e *server) closedByOwner() bool {
	return e != nil && e.closed.Load()
}

// servers is the served tasks of an owner that ends as one: a block, or
// every supervisor.
type servers struct {
	mu   sync.Mutex
	list []*server
	// fed says each queue counts as fed from outside the tasks while its
	// task is listed (taskRegistry.feed): the registry's, whose drain a
	// shutdown signal starts. A block's queues are closed by the block's own
	// frame, a task of the program, and count nothing.
	fed bool
	// streamsClosed says the streams have closed: one started later closes
	// at once.
	streamsClosed bool
	// closing says the actors have begun to close: nothing of the owner's
	// own starts.
	closing bool
}

// start lists the task spawn starts, serving q, an actor's inbox when
// actor says so, as a helper of parent when parent is not nil. spawn
// starts the task and fills e's task, cancel and group or scope, and
// answers false when the owner has ended and it started nothing. start
// answers false, starting nothing, once the actors have begun to close,
// unless parent is an actor the set has not closed, and for a parent that
// has closed or ended. The task removes e when it ends for good (remove).
func (s *servers) start(q *queue, actor bool, parent *server, spawn func(e *server) bool) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	if parent != nil {
		if parent.in != s {
			Trap("Owner.serve: an actor's helper is served by another owner than the actor")
		}
		if parent.ended || parent.closed.Load() {
			return false
		}
	} else if s.closing {
		return false
	}
	e := &server{at: serveStarts.Add(1), q: q, actor: actor, in: s, parent: parent}
	if parent != nil {
		e.parentRun = parent.run
	}
	// Stored before the task starts: its body may ask at once which task
	// serves q (queue.runOf, ActorOwnerOf), and then waits for s.mu, so it
	// reads e as spawn left it.
	q.served.Store(e)
	if !spawn(e) {
		q.served.Store(nil)
		return false
	}
	s.list = append(s.list, e)
	if s.fed {
		q.feedUntilClosed()
	}
	if !actor && s.streamsClosed {
		e.closeQueue()
	}
	return true
}

// remove takes e out once its task has ended for good, and closes the
// queues of the helpers it has left. Its queue no longer counts as fed: the
// drain will not close it.
func (s *servers) remove(e *server) {
	s.mu.Lock()
	if i := slices.Index(s.list, e); i >= 0 {
		s.list = slices.Delete(s.list, i, i+1)
	}
	e.ended = true
	helpers := s.helpersOf(e, ^uint64(0))
	woke := s.dropRun(e)
	if s.fed {
		e.q.stopFeeding()
	}
	s.mu.Unlock()
	releasePuts(woke)
	for _, h := range helpers {
		h.closeQueue()
	}
}

// endRun ends what e's current run started, as e's body has returned,
// trapped or been canceled: the helpers it started, and the messages it
// sent its own queue with a delay (dropRun). It then starts e's next run.
// A helper or a message started from here on belongs to that run. A
// supervisor calls it before it starts the body again (runWithRestarts),
// so the old run's end never drops what the new run sends.
func (s *servers) endRun(e *server) {
	s.mu.Lock()
	helpers := s.helpersOf(e, e.run)
	woke := s.dropRun(e)
	e.run++
	s.mu.Unlock()
	releasePuts(woke)
	for _, h := range helpers {
		h.closeQueue()
	}
}

// pend starts the timer of a message e's current run sent its own queue,
// which runs deliver once wait has passed unless the run has ended by then,
// and then lets go of the feed queue.enqueueAfter counted on e's queue. The
// check and the delivery are one step under s.mu, which dropRun holds too,
// so a message is either queued before the run's end drops it or never.
func (s *servers) pend(e *server, wait Duration, deliver func()) {
	s.mu.Lock()
	defer s.mu.Unlock()
	var t *time.Timer
	t = time.AfterFunc(time.Duration(wait), func() {
		s.mu.Lock()
		if _, pending := e.after[t]; pending {
			delete(e.after, t)
			deliver()
		}
		s.mu.Unlock()
		tasks.feed(e.q, -1)
	})
	if e.after == nil {
		e.after = map[*time.Timer]struct{}{}
	}
	e.after[t] = struct{}{}
}

// dropRun drops what e's current run sent its own queue with a delay: each
// timer still pending, whose feed it lets go when it stops the timer before
// it fires (one that has begun to fire finds itself gone and lets go of its
// own), and each message queued and not yet taken. It answers the puts the
// freed room took, to release once s.mu is let go. Called with s.mu held.
func (s *servers) dropRun(e *server) []*waitEntry {
	for t := range e.after {
		if t.Stop() {
			tasks.feed(e.q, -1)
		}
	}
	e.after = nil
	return e.q.dropRunMessages()
}

// releasePuts wakes the puts a drop took.
func releasePuts(woke []*waitEntry) {
	for _, w := range woke {
		w.p.release()
	}
}

// helpersOf answers the helpers of e that runs up to run started and that
// are not closed. Called with s.mu held.
func (s *servers) helpersOf(e *server, run uint64) []*server {
	var out []*server
	for _, h := range s.list {
		if h.parent == e && h.parentRun <= run && !h.closed.Load() {
			out = append(out, h)
		}
	}
	return out
}

// closeStreams closes every stream's queue and answers their tasks; a
// stream started later closes at once.
func (s *servers) closeStreams() []*server {
	s.mu.Lock()
	s.streamsClosed = true
	var streams []*server
	for _, e := range s.list {
		if !e.actor {
			streams = append(streams, e)
		}
	}
	s.mu.Unlock()
	for _, e := range streams {
		e.closeQueue()
	}
	return streams
}

// closeNext closes the inbox of the next actor in the close order of those
// the owner has not closed, and answers it, or nil when none is left: the
// actor started last among the owner's own, or, while it has a helper
// open, its helper started last, and so on down. From the first call on,
// the set starts nothing of the owner's own.
//
// Each call scans the list once per level it goes down: the step that
// closes an actor with no helpers is one scan.
func (s *servers) closeNext() *server {
	s.mu.Lock()
	s.closing = true
	var next *server
	for {
		below := s.lastOpen(next)
		if below == nil {
			break
		}
		next = below
	}
	s.mu.Unlock()
	if next != nil {
		next.closeQueue()
	}
	return next
}

// lastOpen answers the actor started last of those parent's helpers, or
// the owner's own for a nil parent, that the owner has not closed, or nil.
// Called with s.mu held.
func (s *servers) lastOpen(parent *server) *server {
	var last *server
	for _, e := range s.list {
		if e.actor && e.parent == parent && !e.closed.Load() && (last == nil || e.at > last.at) {
			last = e
		}
	}
	return last
}

// actors answers the actors still listed.
func (s *servers) actors() []*server {
	s.mu.Lock()
	defer s.mu.Unlock()
	var out []*server
	for _, e := range s.list {
		if e.actor {
			out = append(out, e)
		}
	}
	return out
}

// closeQueue closes e's queue for its owner.
func (e *server) closeQueue() {
	e.closed.Store(true)
	e.q.close()
}

// ActorOwnerOf answers the owner the actor whose inbox actor closes runs
// under, a Scope or a Supervisor, for `Actor.owner(actor)`'s `Owner.spawn`
// and `Owner.serve`, and whether the actor is open: started, not ended for
// good and not closed by its owner. A task started under that owner with
// actor as its parent (ScopeServe, SupervisorServe) is the actor's helper.
func ActorOwnerOf(actor Closer) (owner any, open bool) {
	e := actor.server()
	if e == nil {
		return nil, false
	}
	e.in.mu.Lock()
	open = !e.ended && !e.closed.Load()
	e.in.mu.Unlock()
	if e.group != nil {
		return Supervisor{s: e.group}, open
	}
	return Scope{s: e.scope}, open
}

// server is the served task of the actor whose inbox c closes, or nil for
// a zero Closer, which names no actor, and for an actor never started.
func (c Closer) server() *server {
	if c.q == nil {
		return nil
	}
	if !c.actor {
		Trap("Owner.serve: a stream's queue names no actor to belong to")
	}
	return c.q.served.Load()
}
