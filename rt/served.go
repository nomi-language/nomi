package rt

import (
	"context"
	"slices"
	"sync"
	"sync/atomic"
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
// Once the first actor closes, the set starts nothing more: a serve then
// answers false, and std's `Owner.serve` runs `ended` at once, as on an
// owner that has ended. So an actor's `stopped` function that starts an
// actor adds no step to the end. A restarted actor keeps its place: its
// entry is made once, at `Owner.serve`, and lives until its task ends for
// good.

// serveStarts numbers each served task as it starts, across the program.
var serveStarts atomic.Uint64

// server is one served task: its queue, whether the queue is an actor's
// inbox, the task's end, and what stops it.
type server struct {
	// at orders the task's start among every served task's.
	at    uint64
	q     *queue
	actor bool
	// task is the task's end, which settles when it has ended for good.
	task *taskEnd
	// cancel stops the task; nil for a block's, which the block cancels.
	cancel context.CancelFunc
	// group is the supervisor the task runs under, nil for a block's.
	group *supervisor
	// closed says the owner closed q as it ended, so a supervisor does not
	// start the task again (runWithRestarts).
	closed atomic.Bool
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
	// closing says the actors have begun to close: nothing more starts.
	closing bool
}

// start lists the task spawn starts, serving q, an actor's inbox when
// actor says so. spawn starts the task and fills e's task, cancel and group,
// and answers false when the owner has ended and it started nothing. start
// answers false, starting nothing, once the actors have begun to close.
// The task removes e when it ends for good (remove).
func (s *servers) start(q *queue, actor bool, spawn func(e *server) bool) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.closing {
		return false
	}
	e := &server{at: serveStarts.Add(1), q: q, actor: actor}
	if !spawn(e) {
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

// remove takes e out once its task has ended for good. Its queue no longer
// counts as fed: the drain will not close it.
func (s *servers) remove(e *server) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if i := slices.Index(s.list, e); i >= 0 {
		s.list = slices.Delete(s.list, i, i+1)
	}
	if s.fed {
		e.q.stopFeeding()
	}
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

// closeNext closes the inbox of the actor started last of those its owner
// has not closed, and answers it, or nil when none is left. From the first
// call on, the set starts nothing more.
func (s *servers) closeNext() *server {
	s.mu.Lock()
	s.closing = true
	var next *server
	for _, e := range s.list {
		if e.actor && !e.closed.Load() && (next == nil || e.at > next.at) {
			next = e
		}
	}
	s.mu.Unlock()
	if next != nil {
		next.closeQueue()
	}
	return next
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
