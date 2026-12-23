package rt

import (
	"slices"
	"sync"
	"sync/atomic"
)

// The tasks a scope serves a queue with (TaskScopeServe), and the order the
// scope closes them in as it ends. A block's end (ScopeFinish) and the
// program's drain (drainProgram) both end them through a servers set of
// their own.
//
// # Streams first, then actors in reverse order of start
//
// A stream's queue (StreamQueueCloser) closes when its scope begins to end:
// a block's after the tasks `_ = Task.spawn` started have ended, the
// program's when the drain starts (closeStreams). A task that reads a
// stream until it ends then ends too, and the drain does not wait out its
// grace period for it.
//
// An actor's inbox (ActorInboxCloser) closes later: once a block's spawned
// tasks have ended, or once the program's ordinary tasks have had their
// grace period and been canceled. The actors then close one at a time, the
// one started last first (closeNext), and the scope waits for each to end,
// its queued messages handled and its `on_stop` function run, before it
// closes the next. Erlang's supervisor stops its children in this order.
// An actor holds what it calls when it is started, so what it calls was
// started before it and is still open while it closes: std::jobs' claimer,
// started in `main`, releases its jobs to a queue actor `boot` started. A
// call to an actor that has closed answers `Stopped` at once.
//
// # An actor's helpers
//
// What is started on `Actor.as_scope(actor)` (TaskScopeOfActor) belongs to
// that actor, its parent: a connection a pool opens on a caller's task, long
// after the pool started, or a task the pool starts for itself. It is listed
// in the parent's set, and in the close order it sits at the parent's place,
// not at its own start: the set closes the parent's helpers just before the
// parent, the one started last first, whenever they were started. closeNext
// walks down from the actor started last among the scope's own to its helper
// started last, and on to that helper's own, and closes the first that has
// none open. So a connection opened during `main` still serves the worker
// that `main` started before it, whose `on_stop` function goes through the
// pool.
//
// A helper is an actor, a stream's producer or a task `Task.spawn` started.
// A task reads no queue the set could close, so closing it cancels it, and
// it sits in the close order as an actor does: it runs until its parent is
// about to close, not until the scope's other tasks have ended.
//
// Once the first actor closes, the set starts nothing more of its own: a
// serve then answers false, and std's `ConcurrentScope.serve` runs `ended` at once,
// as on a scope that has ended. So an actor's `on_stop` function that
// starts an actor adds no step to the end. A helper of an actor the set
// has not closed still starts, since it closes before that actor and the
// phase's time bound holds it: an actor's `on_stop` function may call a
// pool that opens a fresh connection. A helper of an actor that has closed
// or ended does not start.
//
// When the parent ends, stopped, closed by its scope or canceled, the set
// closes the helpers it has left (remove), as the scope would.

// serveStarts numbers each served task as it starts, across the program.
var serveStarts atomic.Uint64

// server is one task a scope closes as it ends: its queue, whether the
// queue is an actor's inbox, the scope, and the task's end.
type server struct {
	// at orders the task's start among every served task's.
	at uint64
	// q is the queue the task reads, nil for a task `Task.spawn` started on
	// an actor's scope.
	q     *queue
	actor bool
	// scope is what the task runs on.
	scope scope
	// task is the task's end.
	task *taskEnd
	// closed says the scope closed the task (close) as it ended, or the
	// actor the task belongs to ended.
	closed atomic.Bool

	// parent is the actor the task belongs to (`Actor.as_scope`), nil for one
	// of the scope's own. Fixed at start.
	parent *server
	// ended says the task has ended (remove). Guarded by the lock of the set
	// that lists the task.
	ended bool
	// spawned counts the tasks `Task.spawn` started on this actor's scope.
	spawned latch
}

// closesLast reports whether e's task closes with the actors, after its
// scope's other tasks have ended: an actor's, and a task of an actor's
// scope. Such a task is no ordinary task of the program's scope: the drain's
// grace period does not wait for it (programScope.ordinary). A stream's
// producer closes first, and a nil e, a task its scope does not close,
// never does.
func (e *server) closesLast() bool {
	return e != nil && (e.actor || e.q == nil)
}

// servers is the served tasks of one scope: a block's, or the program's.
type servers struct {
	mu   sync.Mutex
	list []*server
	// fed says each queue counts as fed from outside the tasks while its
	// task is listed (taskRegistry.feed): the program's, whose drain a
	// shutdown signal starts. A block's queues are closed by the block's own
	// frame, a task of the program, and count nothing.
	fed bool
	// streamsClosed says the streams have closed: one started later closes
	// at once.
	streamsClosed bool
	// closing says the actors have begun to close: nothing of the scope's
	// own starts.
	closing bool
}

// start lists the task spawn starts on o, reading inbox, or no queue for a
// zero Closer, as a helper of o's actor when it has one. spawn
// starts the task and fills e's task, and
// answers false when the scope has ended and it started nothing. start
// answers false, starting nothing, once the actors have begun to close,
// unless parent is an actor the set has not closed, and for a parent that
// has closed or ended. The task removes e when it ends (remove).
func (s *servers) start(o TaskScope, inbox Closer, spawn func(e *server) bool) bool {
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
	e := &server{at: serveStarts.Add(1), q: q, actor: inbox.actor, scope: o.s, parent: parent}
	if q != nil {
		// Stored before the task starts: its body may ask at once which task
		// serves q (TaskScopeOfActor).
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

// remove takes e out once its task has ended, and closes the helpers it has
// left. Its queue no longer counts as fed: the drain will not close it.
func (s *servers) remove(e *server) {
	s.mu.Lock()
	if i := slices.Index(s.list, e); i >= 0 {
		s.list = slices.Delete(s.list, i, i+1)
	}
	e.ended = true
	var helpers []*server
	for _, h := range s.list {
		if h.parent == e && !h.closed.Load() {
			helpers = append(helpers, h)
		}
	}
	if e.q != nil && s.fed {
		e.q.stopFeeding()
	}
	s.mu.Unlock()
	for _, h := range helpers {
		h.close()
	}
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
// the scope has not closed, and answers it, or nil when none is left: the
// actor started last among the scope's own, or, while it has a helper
// open, its helper started last, and so on down. From the first call on,
// the set starts nothing of the scope's own.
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
// scope's own for a nil parent, that closes with the actors and that the
// scope has not closed, or nil.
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

// close ends e's task for its scope: it closes the queue the task reads,
// or cancels a task that reads none.
func (e *server) close() {
	e.closed.Store(true)
	if e.q == nil {
		e.task.cancel()
		return
	}
	e.q.close()
}
