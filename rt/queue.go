package rt

import (
	"slices"
	"sync"
	"sync/atomic"
	"time"
)

// The bounded queue between tasks: an actor's inbox (ActorInbox), a
// stream's values (StreamQueue) and a signal feed (signals.go) are each one
// queue under entry points of their own, so a put that waits for room, a
// take that waits for a value, a close that wakes both, a value queued after
// a delay and a close on a supervisor's drain are written once.
//
// # A wait object, not a Go channel
//
// The queue is rt's own: a buffer, a closed flag and two waiter lists
// (wait.go) under one lock. A Go channel would hand a value to some parked
// goroutine without saying which, and the task registry has to know which
// task a put woke at the moment it woke it (package doc, "Deadlock"). So a
// put that finds a take waiting takes it off the list, hands it the value
// and marks its task running, under the lock; a take does the same for a
// waiting put; a close wakes every waiter with nothing.
//
// A value is held as `any`, the machine's own value, so the queue has no Go
// type parameter.
//
// # Waits are cancellable
//
// A put on a full queue and a take on an empty open one wait on the frame's
// context too, which is built from the enclosing `concurrent` block; when it
// ends, the operation raises the unwind concurrent.go defines. An operation
// that can complete without waiting completes, whatever the context:
// cancellation is observed where a task waits, and does not poison work
// already possible. A wait no task can ever end is a deadlock, which the
// registry reports to the main line once every task waits.

// queue is one queue: its buffer, its closed flag and its waiters.
type queue struct {
	mu sync.Mutex
	// buf is a ring of the queue's capacity, holding n values from head;
	// nil for a queue that holds none, where a put waits for a take.
	buf     []any
	head, n int
	// over holds what enqueue queued past the buffer's capacity, in order,
	// behind the buffer's values; a take refills the buffer from it first.
	over   []any
	closed bool
	takeq  waitq
	putq   waitq
	// fed counts what outside the tasks may put on the queue or close it: a
	// signal's feed, a supervisor's drain, a pending enqueueAfter. Guarded
	// by the task registry's lock (taskRegistry.feed), since it is read when
	// the registry decides whether a wait could end.
	fed int
	// ownerFeeds says the drain of the supervisor whose task serves the
	// queue will close it, which is counted in fed until the queue closes
	// (feedUntilClosed).
	ownerFeeds bool
	// served is the task an owner serves the queue with, once one does
	// (servers.start): for an actor's inbox, what names the actor its
	// helpers belong to (ActorOwnerOf).
	served atomic.Pointer[server]
}

// newQueue is an open, empty queue that holds capacity values before a put
// waits; with a capacity of zero or less every put waits for a take.
func newQueue(capacity int64) *queue {
	q := &queue{}
	if capacity > 0 {
		q.buf = make([]any, capacity)
	}
	return q
}

// Closer is std/tasks' internal `Closer`: a queue's closing end with its
// element type left out, so code that only closes a queue, an owner ending
// an inbox it serves, needs no type parameter for it. One is made from an
// actor's inbox (ActorInboxCloser) or a stream's queue (StreamQueueCloser)
// and closes that queue; actor says which, since an owner closes the two at
// different points as it ends (served.go).
type Closer struct {
	q     *queue
	actor bool
}

// runMessage is a value the task that serves a queue sent it with a delay
// (enqueueAfter), held in the queue while it waits to be taken. It belongs
// to the run of the task that sent it, whose end drops it
// (dropRunMessages). A take answers the value inside.
type runMessage struct{ v any }

// unwrapRun answers the value a take hands out for v: the value inside a
// runMessage, and v itself otherwise.
func unwrapRun(v any) any {
	if m, ok := v.(runMessage); ok {
		return m.v
	}
	return v
}

// --- the operations under the lock -------------------------------------------

// tryPutLocked finishes a put of v that need not wait: to a waiting take,
// which it answers for the caller to release once the lock is let go, or
// into the buffer. ready is false when the put must wait. Called with q.mu
// held, and q open but for a hand-back (enqueue).
func (q *queue) tryPutLocked(v any) (woke *waitEntry, ready bool) {
	if e := q.takeq.claim(); e != nil {
		e.v, e.ok = unwrapRun(v), true
		return e, true
	}
	if q.n < len(q.buf) {
		q.buf[(q.head+q.n)%len(q.buf)] = v
		q.n++
		return nil, true
	}
	return nil, false
}

// tryTakeLocked finishes a take that need not wait: from the buffer,
// refilled from a waiting put, or straight from a waiting put, or as closed
// (ok false). woke is a put to release once the lock is let go.
func (q *queue) tryTakeLocked() (v any, ok bool, woke *waitEntry, ready bool) {
	if q.n > 0 {
		v = q.buf[q.head]
		q.buf[q.head] = nil
		q.head = (q.head + 1) % len(q.buf)
		q.n--
		if next, ok := q.takeOverLocked(); ok {
			q.buf[(q.head+q.n)%len(q.buf)] = next
			q.n++
		} else if e := q.takePutLocked(); e != nil {
			q.buf[(q.head+q.n)%len(q.buf)] = e.v
			q.n++
			woke = e
		}
		return unwrapRun(v), true, woke, true
	}
	if v, ok := q.takeOverLocked(); ok {
		return unwrapRun(v), true, nil, true
	}
	if e := q.takePutLocked(); e != nil {
		return e.v, true, e, true
	}
	if q.closed {
		return nil, false, nil, true
	}
	return nil, false, nil, false
}

// takeOverLocked takes the first value queued past the buffer's capacity,
// if there is one.
func (q *queue) takeOverLocked() (any, bool) {
	if len(q.over) == 0 {
		return nil, false
	}
	v := q.over[0]
	q.over[0] = nil
	q.over = q.over[1:]
	if len(q.over) == 0 {
		q.over = nil
	}
	return v, true
}

// takePutLocked claims the first waiting put, whose value is the caller's
// to take, or answers nil when none waits. The put answers true, and the
// flag it waits under (put) is cleared here, with q.mu held.
func (q *queue) takePutLocked() *waitEntry {
	e := q.putq.claim()
	if e != nil {
		e.ok = true
		if e.unsent != nil {
			e.unsent.Store(false)
		}
	}
	return e
}

// --- the operations ----------------------------------------------------------

// put queues v and answers true, or answers false when q is closed, before
// or while the put waits. A put that finds a take waiting hands it the
// value; one with room in the buffer buffers it; otherwise it waits, as kind
// says, at site, until a take takes it, q closes or the frame's context
// ends (the unwind).
//
// unsent, when not nil, is a flag the caller set to say v still waits. It is
// cleared with q.mu held, in the step that hands v to a take or puts it in
// the buffer, so no take returns v while the flag is set: whatever reads the
// flag after that take returned finds it clear. A flag the put cleared once
// it returned would stay set for a moment after the take, and a signal's
// feed, which drops an arrival while its flag is set (signals.go,
// "Coalescing"), would drop one that came after the program took the last.
func (q *queue) put(fr *Frame, kind waitKind, site Site, v any, unsent *atomic.Bool) bool {
	q.mu.Lock()
	if q.closed {
		q.mu.Unlock()
		return false
	}
	if woke, ready := q.tryPutLocked(v); ready {
		if unsent != nil {
			unsent.Store(false)
		}
		q.mu.Unlock()
		if woke != nil {
			woke.p.release()
		}
		return true
	}
	p := parkerOf(fr)
	defer p.close()
	e := &p.ents[0]
	e.reset(p, 0)
	e.v, e.unsent = v, unsent
	q.putq.push(e)
	w := wait{kind: kind, site: site, ctx: fr.Context(), q: q}
	p.block(w)
	q.mu.Unlock()
	won := p.sleep(w)
	if won == 0 {
		return e.ok
	}
	q.mu.Lock()
	q.putq.remove(e)
	q.mu.Unlock()
	if won == wonDeadlock {
		p.deadlocked()
	}
	raiseCanceled(fr)
	panic("unreachable")
}

// enqueue queues v at once and never waits: to a waiting take, into the
// buffer when it has room, and otherwise past the buffer's capacity, behind
// what is buffered and ahead of the puts that wait. On a closed queue it
// queues v only when closedToo says so, where a reader still draining the
// queue takes it, and answers whether it queued it.
func (q *queue) enqueue(v any, closedToo bool) bool {
	q.mu.Lock()
	if q.closed && !closedToo {
		q.mu.Unlock()
		return false
	}
	var woke *waitEntry
	ready := false
	if len(q.over) == 0 {
		woke, ready = q.tryPutLocked(v)
	}
	if !ready {
		q.over = append(q.over, v)
	}
	q.mu.Unlock()
	if woke != nil {
		woke.p.release()
	}
	return true
}

// putNow queues v when it can without waiting, to a waiting take or into
// the buffer's room, and answers whether it did, and whether q was open.
func (q *queue) putNow(v any) (sent, open bool) {
	q.mu.Lock()
	if q.closed {
		q.mu.Unlock()
		return false, false
	}
	woke, ready := q.tryPutLocked(v)
	q.mu.Unlock()
	if woke != nil {
		woke.p.release()
	}
	return ready, true
}

// enqueueAfter queues v once wait has passed, as enqueue queues it, past
// the buffer's capacity when the queue is full, so the timer never waits,
// and drops it when the queue has closed by then. A wait of zero or less
// queues it at once.
//
// No task waits out the timer, so nothing waits for it: a block's end, a
// supervisor's drain and a program's exit leave it pending. The timer is
// one of the calling goroutine's, so in a virtual-clock bubble it runs on
// the bubble's clock, as `timer.sleep` does, and it fires only while the
// bubble's root runs. While it is pending it counts itself as a feeder of
// the queue (taskRegistry.feed), so a task waiting to take from it is one
// something outside the tasks may wake, and no deadlock is reported for it.
//
// run is the task that serves q when that task sent v (runOf), and nil for
// any other sender. Such a v belongs to the task's current run: its timer
// is listed on run (servers.pend) and v is queued as a runMessage, so the
// run's end drops it whether it is still pending or queued and not taken
// (servers.dropRun).
func (q *queue) enqueueAfter(wait Duration, v any, run *server) {
	if run != nil {
		v = runMessage{v}
	}
	if wait <= 0 {
		q.enqueue(v, false)
		return
	}
	q.mu.Lock()
	closed := q.closed
	q.mu.Unlock()
	if closed {
		return
	}
	tasks.feed(q, 1)
	// Queued before the feed is let go, so a take it wakes runs before
	// the registry checks again.
	deliver := func() { q.enqueue(v, false) }
	if run != nil {
		run.in.pend(run, wait, deliver)
		return
	}
	time.AfterFunc(time.Duration(wait), func() {
		deliver()
		tasks.feed(q, -1)
	})
}

// runOf answers the served task of q when fr runs as that task, so that
// what fr sends q belongs to the task's current run, and nil otherwise. A
// call's handler (ReplySlotRun) runs on the task's frames too.
func (q *queue) runOf(fr *Frame) *server {
	e := q.served.Load()
	if e == nil || fr == nil || fr.task == nil {
		return nil
	}
	// The lock waits out a start that has not filled e yet (servers.start).
	e.in.mu.Lock()
	defer e.in.mu.Unlock()
	if e.task == nil || e.task.rec != fr.task {
		return nil
	}
	return e
}

// dropRunMessages drops every runMessage q holds, as the run that sent
// them has ended, and fills the room they leave from the values queued past
// the buffer and then from the puts waiting, in order. It answers the puts
// it took, for the caller to release once its locks are let go.
func (q *queue) dropRunMessages() []*waitEntry {
	q.mu.Lock()
	defer q.mu.Unlock()
	kept := make([]any, 0, q.n+len(q.over))
	for i := range q.n {
		kept = append(kept, q.buf[(q.head+i)%len(q.buf)])
	}
	kept = append(kept, q.over...)
	held := len(kept)
	kept = slices.DeleteFunc(kept, func(v any) bool {
		_, ok := v.(runMessage)
		return ok
	})
	if len(kept) == held {
		return nil
	}
	clear(q.buf)
	q.head, q.n, q.over = 0, 0, nil
	for _, v := range kept {
		if q.n < len(q.buf) {
			q.buf[q.n] = v
			q.n++
		} else {
			q.over = append(q.over, v)
		}
	}
	var woke []*waitEntry
	for q.n < len(q.buf) {
		e := q.takePutLocked()
		if e == nil {
			break
		}
		q.buf[q.n] = e.v
		q.n++
		woke = append(woke, e)
	}
	return woke
}

// take answers the next value, or ok false once q is closed and drained: a
// closed queue yields its values first. A take that must wait waits as kind
// says, at site.
func (q *queue) take(fr *Frame, kind waitKind, site Site) (any, bool) {
	q.mu.Lock()
	if v, ok, woke, ready := q.tryTakeLocked(); ready {
		q.mu.Unlock()
		if woke != nil {
			woke.p.release()
		}
		return v, ok
	}
	p := parkerOf(fr)
	defer p.close()
	e := &p.ents[0]
	e.reset(p, 0)
	q.takeq.push(e)
	w := wait{kind: kind, site: site, ctx: fr.Context(), q: q}
	p.block(w)
	q.mu.Unlock()
	won := p.sleep(w)
	if won == 0 {
		return e.v, e.ok
	}
	q.mu.Lock()
	q.takeq.remove(e)
	q.mu.Unlock()
	if won == wonDeadlock {
		p.deadlocked()
	}
	raiseCanceled(fr)
	panic("unreachable")
}

// close closes q: every waiting take answers closed and every waiting put
// false, and a supervisor's drain no longer feeds it. A second close does
// nothing.
func (q *queue) close() {
	q.mu.Lock()
	q.shutLocked()
	q.mu.Unlock()
}

// isClosed reports whether q is closed, whatever it still holds.
func (q *queue) isClosed() bool {
	q.mu.Lock()
	defer q.mu.Unlock()
	return q.closed
}

// shutLocked closes q, with q.mu held, waking its waiters. A wake is
// recorded before the owner's feed is let go, so the registry never finds a
// woken waiter unaccounted for.
func (q *queue) shutLocked() {
	if q.closed {
		return
	}
	q.closed = true
	for e := q.takeq.claim(); e != nil; e = q.takeq.claim() {
		e.v, e.ok = nil, false
		e.p.release()
	}
	for e := q.putq.claim(); e != nil; e = q.putq.claim() {
		e.ok = false
		e.p.release()
	}
	if q.ownerFeeds {
		q.ownerFeeds = false
		tasks.feed(q, -1)
	}
}

// feedUntilClosed counts q as fed from outside the tasks until it closes:
// it serves a task of a supervisor, whose drain, which a shutdown signal may
// start, closes it (servers.start). A closed queue counts nothing.
func (q *queue) feedUntilClosed() {
	q.mu.Lock()
	defer q.mu.Unlock()
	if q.closed || q.ownerFeeds {
		return
	}
	// Counted with q.mu held, so the close that lets it go comes after.
	q.ownerFeeds = true
	tasks.feed(q, 1)
}

// stopFeeding lets go of feedUntilClosed's count: the task the drain would
// have closed q for has ended.
func (q *queue) stopFeeding() {
	q.mu.Lock()
	defer q.mu.Unlock()
	if q.ownerFeeds {
		q.ownerFeeds = false
		tasks.feed(q, -1)
	}
}
