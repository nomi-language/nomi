package rt

import (
	"slices"
	"sync"
	"sync/atomic"
	"time"
)

// The tasks an owner serves a queue with (OwnerServe), and the order the
// owner closes them in as it ends. A block's end (ScopeFinish) and the
// supervisors' drain (drainSupervisors) both end them through one servers
// set: a block's own, or the supervisor registry's, which holds the served
// tasks of every supervisor, since the program drains them together.
//
// # Streams first, then actors in reverse order of start
//
// A stream's queue (StreamQueueCloser) closes when its owner begins to end:
// a block's after the tasks `_ = Task.spawn` started have ended, the
// supervisors' when the drain starts (closeStreams). A task that reads a
// stream until it ends then ends too, and the drain does not wait out a
// grace period for it.
//
// An actor's inbox (ActorInboxCloser) closes later: once a block's spawned
// tasks have ended, or once every supervisor's ordinary tasks have had their
// grace period and been canceled. The actors then close one at a time, the
// one started last first (closeNext), and the owner waits for each to end,
// its queued messages handled and its `on_stop` function run, before it
// closes the next. Erlang's supervisor stops its children in this order.
// An actor holds what it calls when it is started, so what it calls was
// started before it and is still open while it closes, whichever owner
// holds each: std::jobs' claimer, started in `main` under the worker's
// supervisor, releases its jobs to a queue actor `boot` started under
// another one. A call to an actor that has closed answers `Stopped` at
// once.
//
// The order is the order of start across the program (serveStarts), so it
// holds between supervisors, and between a block's actors and the
// supervisors' too, though a block always ends on its own.
//
// # An actor's helpers
//
// What is started on `Actor.as_owner(actor)` (OwnerOfActor) belongs to that
// actor, its parent: a connection a pool opens on a caller's task, long
// after the pool started, or a task the pool starts for itself. It is listed in the parent's set, and in the
// close order it sits at the parent's place, not at its own start: the set
// closes the parent's helpers just before the parent, the one started last
// first, whenever they were started. closeNext walks down from the actor
// started last among the owner's own to its helper started last, and on to
// that helper's own, and closes the first that has none open. So a
// connection opened during `main` still serves the worker that `main`
// started before it, whose `on_stop` function goes through the pool.
//
// A helper is an actor, a stream's producer or a task `Task.spawn` started.
// A task reads no queue the set could close, so closing it cancels it, and
// it sits in the close order as an actor does: it runs until its parent is
// about to close, not until the owner's other tasks have ended.
//
// Once the first actor closes, the set starts nothing more of its own: a
// serve then answers false, and std's `Owner.serve` runs `ended` at once,
// as on an owner that has ended. So an actor's `on_stop` function that
// starts an actor adds no step to the end. A helper of an actor the set
// has not closed still starts, since it closes before that actor and the
// phase's time bound holds it: an actor's `on_stop` function may call a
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
// A message the task sends its own queue with a delay (`Actor.send_after`
// from a change or the actor's `on_start`, ActorInboxPutAfter) belongs
// to the run that sent it, as a helper does. The run's end, endRun or
// remove, drops it (dropRun): a timer still pending is stopped and stops
// counting as a feeder of the queue, and a message queued and not yet
// taken is taken out. A supervisor ends a run before it starts the next,
// so the old run's end never drops what the new run sends. A message any
// other task sends, a helper among them, is no run's and still arrives.
//
// A restarted actor keeps its place: its entry is made once, at
// `Actor.new`, and lives until its task ends for good.

// serveStarts numbers each served task as it starts, across the program.
var serveStarts atomic.Uint64

// server is one task an owner closes as it ends: its queue, whether the
// queue is an actor's inbox, the owner, and the task's end.
type server struct {
	// at orders the task's start among every served task's.
	at uint64
	// q is the queue the task reads, nil for a task `Task.spawn` started on
	// an actor's owner.
	q     *queue
	actor bool
	// owner is what the task runs on, and in the set that lists it.
	owner owner
	in    *servers
	// task is the task's end, which settles when it has ended for good.
	task *taskEnd
	// closed says the owner closed the task (close) as it ended, or the parent's run that
	// started the task ended, so a supervisor does not start the task again
	// (runWithRestarts).
	closed atomic.Bool

	// parent is the actor the task belongs to (`Actor.as_owner`), nil for one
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
	// spawned counts the tasks `Task.spawn` started on this actor's owner.
	spawned spawnCount
}

// closesLast reports whether e's task closes with the actors, after its
// owner's other tasks have ended: an actor's, and a task of an actor's
// owner. Such a task is no ordinary task of its supervisor: the drain's
// grace period does not wait for it (supervisor.ordinary). A stream's
// producer closes first, and a nil e, a task its owner does not close,
// never does.
func (e *server) closesLast() bool {
	return e != nil && (e.actor || e.q == nil)
}

// closedByOwner reports whether e's owner closed it as it ended. A nil e, a
// task its owner does not close, never is.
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

// start lists the task spawn starts on o, reading inbox, or no queue for a
// zero Closer, as a helper of o's actor when it has one. spawn
// starts the task and fills e's task, and
// answers false when the owner has ended and it started nothing. start
// answers false, starting nothing, once the actors have begun to close,
// unless parent is an actor the set has not closed, and for a parent that
// has closed or ended. The task removes e when it ends for good (remove).
func (s *servers) start(o Owner, inbox Closer, spawn func(e *server) bool) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	q, parent := inbox.q, o.actor
	if parent != nil {
		if parent.ended || parent.closed.Load() {
			return false
		}
	} else if s.closing {
		return false
	}
	e := &server{at: serveStarts.Add(1), q: q, actor: inbox.actor, owner: o.o, in: s, parent: parent}
	if parent != nil {
		e.parentRun = parent.run
	}
	if q != nil {
		// Stored before the task starts: its body may ask at once which task
		// serves q (OwnerOfActor, and queue.runOf, which waits for s.mu and
		// so reads e as spawn left it).
		q.served.Store(e)
	}
	if !spawn(e) {
		if q != nil {
			q.served.Store(nil)
		}
		return false
	}
	s.list = append(s.list, e)
	if q != nil && s.fed {
		q.feedUntilClosed()
	}
	if !e.closesLast() && s.streamsClosed {
		e.close()
	}
	return true
}

// remove takes e out once its task has ended for good, and closes the
// helpers it has left. Its queue no longer counts as fed: the
// drain will not close it.
func (s *servers) remove(e *server) {
	s.mu.Lock()
	if i := slices.Index(s.list, e); i >= 0 {
		s.list = slices.Delete(s.list, i, i+1)
	}
	e.ended = true
	helpers := s.helpersOf(e, ^uint64(0))
	woke := s.dropRun(e)
	if e.q != nil && s.fed {
		e.q.stopFeeding()
	}
	s.mu.Unlock()
	releasePuts(woke)
	for _, h := range helpers {
		h.close()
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
		h.close()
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
	if e.q == nil {
		return nil
	}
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
		if !e.closesLast() {
			streams = append(streams, e)
		}
	}
	s.mu.Unlock()
	for _, e := range streams {
		e.close()
	}
	return streams
}

// closeNext closes the next task in the close order of those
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
		next.close()
	}
	return next
}

// lastOpen answers the task started last of parent's helpers, or of the
// owner's own for a nil parent, that closes with the actors and that the
// owner has not closed, or nil.
// Called with s.mu held.
func (s *servers) lastOpen(parent *server) *server {
	var last *server
	for _, e := range s.list {
		if e.closesLast() && e.parent == parent && !e.closed.Load() && (last == nil || e.at > last.at) {
			last = e
		}
	}
	return last
}

// last answers the tasks still listed that close with the actors.
func (s *servers) last() []*server {
	s.mu.Lock()
	defer s.mu.Unlock()
	var out []*server
	for _, e := range s.list {
		if e.closesLast() {
			out = append(out, e)
		}
	}
	return out
}

// close ends e's task for its owner: it closes the queue the task reads,
// or cancels a task that reads none.
func (e *server) close() {
	e.closed.Store(true)
	if e.q == nil {
		e.task.cancel()
		return
	}
	e.q.close()
}
