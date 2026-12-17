package rt

import (
	"context"
	"errors"
	"fmt"
	"sync"
	"sync/atomic"
	"time"
)

// `concurrent { }` and `std/tasks` — the structured-concurrency runtime the VM
// calls.
//
// # The frame is the mechanism
//
// Cancellation has to reach `timer.sleep` inside a plain function called from
// a task body. frame.go says how: every activation carries a `*Frame`, and the
// Frame carries the `context.Context`. frame.go's own list of the places a new
// Frame belongs names this one — "`concurrent`/`spawn` (a task gets its own
// frame over the parent's context)" — and opaque.go's `TimerSleep` selects on
// `fr.Context().Done()`. So this file adds a field and two constructors to that
// mechanism rather than a threading pass.
//
// Three alternatives do not work, and each is what a reader will propose:
//
//   - **Thread ctx through every signature.** Correct and enormous: it changes
//     every call site, every sibling and stdlib signature, every impl method
//     and every lambda. It is also what the frame already is, so it would be a
//     second copy of it.
//   - **A goroutine-local keyed by goroutine id.** No public API exposes one.
//     `runtime.Stack` parsing is the usual trick and costs ~1µs per read; a
//     cancellation safe point at every function entry would then cost more
//     than the call itself. (Go's goids are monotone and never reused, so that
//     design would be correct; its cost rules it out.)
//   - **A package-level current-scope cell.** Wrong under concurrency by
//     construction: two sibling tasks would share one cell.
//
// # The unwind is a panic, which is the one Go mechanism for "STOP NOW"
//
// rt's operations return plain values with no error channel (trap.go's
// decision), so there is no return value a cancellation could ride. It
// therefore rides a panic, exactly as a Nomi fault does, and is recovered at
// the boundaries that can act on it, each classifying it with endingOf: the
// task goroutine's own wrapper, a supervised task's attempt
// (runSupervisedBody), and a call's step run on the actor's goroutine
// (ReplySlotRun).
//
// A panicking task must not kill the process, and it is safe to swallow one
// here for a reason specific to Nomi rather than a general one: Nomi values are
// immutable, so a task that died partway cannot have left shared state
// half-written, and the one piece of mutable state a task can see — the app
// cell — is not reachable from a spawned task at all (appfield.go refuses that
// combination by name). So a failed task's effects are confined to what it
// printed, which is what `Failure` reports.
//
// # The failure taxonomy is std's
//
// `Completed | Canceled | Failed(Panicked | Trapped)`. An `Err` a body returned
// deliberately is `Completed(Err(e))` and is not a failure — std/tasks.nomi says
// so in as many words, and that distinction is why the enum exists. `Failed` is the
// unplanned.
//
// The mapping below is what a program observes:
//
//	Task.outcome on a body doing `1 / 0`  ->  Failed(Trapped("line 7: division by zero"))
//	                                          program continues, exit 0
//	Task.await   on the same body         ->  `line 7: division by zero`, exit 1
//
// So `Trapped` carries the fault text verbatim including its `line N:` prefix,
// and awaiting a failed task reproduces exactly what running the body inline
// would have printed. A Nomi fault is a panic carrying `*Error`, so `*Error`
// maps to `Trapped` and any other panic to `Panicked`: `Panicked` is reserved
// for a Go-level panic, and nothing in Nomi source panics on demand, so an
// end-to-end program cannot exercise it.
//
// # Awaiting a task the caller canceled
//
// std/tasks.nomi: "Awaiting a task you canceled propagates the cancellation".
// Inside a task the awaiter unwinds and settles Canceled; on the main line
// there is no owner above, so the program fails with
// AwaitedCanceledTaskText. See raiseAwaitedCancel.
//
// # Reading a canceled task from a frame that was stopped too
//
// A deadline and an embedder's cancel end the context of the code that
// waits and then the contexts derived from it, its tasks' among them, so
// one of them stops a task and the code waiting for it together. The task
// settles Canceled on its own goroutine, which wakes the waiter, whose own
// context has woken it as well. Which wake the waiter takes is the
// scheduler's choice, and a waiter that had not yet started to wait finds
// the task settled already. The answer does not depend on it:
// `Task.await`, `Task.await_all` and `Task.outcome` each answer a task that
// settled Canceled, on a frame whose own context has ended, with that
// frame's stop (raiseCanceled), which on a main line under a deadline is
// MainDeadlineFault. `Task.outcome` answers `Canceled` as a value only to a
// frame still running. So the code under a deadline never reads the timeout
// as a value and runs on (spec §16 *Errors and cancellation*).
//
// A block's exit cancels its tasks in no order, so a task reading a sibling
// then may read `Canceled` before its own cancel arrives. It stops at its
// next safe point.

// blockScope is one `concurrent { }` block: the cancellation context its tasks
// observe, and the latch that makes the block wait for them.
//
// Read-only after construction but for the two latches, wait objects with
// locks of their own (wait.go), and the two lists below, each under a lock
// of its own.
type blockScope struct {
	ctx    context.Context
	cancel context.CancelFunc
	// live counts the block's tasks still running; the block's end waits
	// for it to open (ScopeExit).
	live latch

	// failMu guards failures, the block's tasks that failed, in the order
	// they failed. `failed` opens at the first, holding a count of 1 until
	// then.
	//
	// Two readers. `Task.await_all`, whose documented rule is that a failure
	// short-circuits while an `Err` does not: "a batch where item 3 fails
	// instantly does not wait out items 1 and 2 first", waits on `failed`
	// and raises the first failure. Watching every task would otherwise
	// need one watcher goroutine per task, which a synctest bubble counts as
	// leftover work. The cost of the shared latch rather than per-task
	// watching is std's own documented cost: "with two failures you get
	// whichever happened first rather than the lowest-indexed one". And the
	// block's normal end (ScopeFinish), which raises the first failure no
	// code observed (taskEnd.observed).
	failMu   sync.Mutex
	failures []*taskEnd
	failed   latch

	// startedMu guards started: the tasks ScopeStart started, in the
	// order they were started, which the block's normal end waits for
	// (ScopeFinish).
	startedMu sync.Mutex
	started   []*taskEnd

	// served is the tasks ScopeServe started, which the block's normal end
	// closes and waits for after the started ones (served.go).
	served servers
}

// addStarted adds a task ScopeStart started to those the block's normal end
// waits for.
func (s *blockScope) addStarted(t *taskEnd) {
	s.startedMu.Lock()
	s.started = append(s.started, t)
	s.startedMu.Unlock()
}

// startedFrom answers the tasks ScopeStart started, from the i-th on.
func (s *blockScope) startedFrom(i int) []*taskEnd {
	s.startedMu.Lock()
	defer s.startedMu.Unlock()
	return s.started[i:]
}

// Context is the scope's cancellation carrier, for a caller that holds the
// scope rather than a frame.
func (s *blockScope) Context() context.Context { return s.ctx }

// noteFailure records that t failed, and at the first failure wakes every
// `await_all` waiting on one. t's tag and failure are written before.
func (s *blockScope) noteFailure(t *taskEnd) {
	s.failMu.Lock()
	s.failures = append(s.failures, t)
	first := len(s.failures) == 1
	s.failMu.Unlock()
	if first {
		s.failed.add(-1)
	}
}

// failuresSoFar answers the block's failed tasks, in the order they failed.
func (s *blockScope) failuresSoFar() []*taskEnd {
	s.failMu.Lock()
	defer s.failMu.Unlock()
	return s.failures[:len(s.failures):len(s.failures)]
}

// EnterScope opens a `concurrent { }` block and returns the frame its body
// runs on.
//
// A child frame rather than a mutation of the parent, because the parent frame
// outlives the block and must not observe the block's cancellation afterward.
// `forcing` and `app` are carried across for the reason frame.go gives them:
// they are dynamic context propagated caller-to-callee, and a `once` being
// forced through a `concurrent` block is still being forced, while a `with
// App.<field> = v` wrapping a block is still in force inside it.
//
// `inTask` is inherited rather than set: a block on the main goroutine is not
// inside a task, and that is what makes a stray cancellation raise a legible
// fault instead of a Go traceback. See raiseCanceled.
//
// `underDeadline` is inherited for the same reason. The block's ctx is a child
// of the parent's, so a deadline EnterDeadline put on the parent ends the
// block's ctx too, and the awaits in the body raise on this frame. Without the
// flag, a `with App.context = Context.with_timeout(…)` rebind wrapping a
// block would report the lowering-bug Trap instead of the deadline;
// TestEnterScope_InheritsDeadline pins it.
func EnterScope(parent *Frame) *Frame {
	ctx, cancel := context.WithCancel(parent.ctx)
	s := &blockScope{ctx: ctx, cancel: cancel}
	s.failed.count = 1
	return &Frame{ctx: ctx, forcing: parent.forcing, app: parent.app,
		booted: parent.booted, scope: s, inTask: parent.inTask, underDeadline: parent.underDeadline, host: parent.host, stop: parent.stop, task: parent.task, capture: parent.capture,
		files: parent.files, processes: parent.processes, network: parent.network, debug: parent.debug}
}

// ScopeFinish is the normal end of a `concurrent { }` block, before its
// ScopeExit. First the block waits for each task ScopeStart started, so
// `Owner.spawn`'s work runs to its end. Then it ends the tasks ScopeServe
// started, as the supervisors' drain ends theirs (served.go): it closes each
// stream's queue and waits for its task, then closes each actor's inbox,
// the one started last first, and waits for that actor to handle what is
// queued, run its `stopped` function and end before it closes the next. So
// a spawned task that calls an actor finds it serving, and so does an actor
// that calls one started before it. Then the block cancels the tasks still
// running and waits for them, as ScopeExit does. Last, a task that failed
// before that cancel and that no code observed (taskEnd.observed: no await
// or outcome took it) fails the block, the first such failure, as if the
// block had awaited the task there. A failure is never dropped, and it
// surfaces at the block's end, not when it happens.
//
// Called only when the body returned, never while one unwinds: a trap, a
// cancellation from outside or a fault in the body ends the block by
// ScopeExit alone, which raises no task's failure. The VM calls it on the
// body's return (internal/vm's concurrentHost), since the deferred
// ScopeExit runs on every path and cannot tell the two apart. ScopeExit
// then finds nothing left to cancel or wait for.
//
// A task Owner.spawn starts while the block ends (one an actor's step
// started) is waited for before the next actor closes. Once the first actor
// closes, the block serves nothing new: `Owner.serve` answers as on a block
// that has ended. A task its starter canceled is waited for only as long as
// it takes to stop. The waits end with the block's context, which only an
// ancestor's cancellation or a deadline ends before the cancel here.
func ScopeFinish(fr *Frame, site Site) {
	s := fr.scope
	if s == nil {
		Trap("concurrent: ScopeFinish outside a block")
	}
	waited, streams := 0, false
	for {
		if started := s.startedFrom(waited); len(started) > 0 {
			for _, t := range started {
				s.waitAtEnd(fr, site, &t.end)
			}
			waited += len(started)
			continue
		}
		if !streams {
			streams = true
			for _, e := range s.served.closeStreams() {
				s.waitAtEnd(fr, site, &e.task.end)
			}
			continue
		}
		e := s.served.closeNext()
		if e == nil {
			break
		}
		s.waitAtEnd(fr, site, &e.task.end)
	}
	// An actor that ended on its own closed the helpers it had left, which
	// closeNext then passes over.
	for _, e := range s.served.actors() {
		s.waitAtEnd(fr, site, &e.task.end)
	}
	failed := s.failuresSoFar()
	s.cancel()
	if waitLatches(fr, wait{kind: waitBlock, site: site}, &s.live) == wonDeadlock {
		Trap(fr.task.deadlock)
	}
	for _, t := range failed {
		if !t.observed.Load() {
			t.observed.Store(true)
			TrapAwaited(t.fail.Msg)
		}
	}
}

// waitAtEnd waits, at the block's end at site, for a task's end. A
// cancellation of the block's frame unwinds it, and a wait no task can end
// is the deadlock fault.
func (s *blockScope) waitAtEnd(fr *Frame, site Site, end *latch) {
	switch waitLatches(fr, wait{kind: waitBlock, site: site, ctx: fr.ctx}, end) {
	case wonCanceled:
		raiseCanceled(fr)
	case wonDeadlock:
		Trap(fr.task.deadlock)
	}
}

// ScopeExit ends a `concurrent { }` block: cancel every task still running,
// then wait for all of them.
//
// Cancel-then-wait on every path, normal and not; on the normal path
// ScopeFinish has run first, so the tasks that asked to finish what they
// had queued have ended by then. The normal path is not an exception: the derived ctx runs its deferred cleanup even when no goroutines
// are mid-flight, where `Wait()` is then a no-op. The corpus depends on it: `nested_outer_body` in concurrent_runtime_test.nomi binds its
// two five-second sleepers with `_ia = inner_a` and never awaits them, so the
// block completes normally with both in flight and the cancel here is the only
// thing that stops them.
//
// Called behind a Go `defer`, so it also runs while a panic unwinds — a `try`
// propagating out of the block, a Nomi fault, or a cancellation from an
// ancestor. The panic continues afterward, so the exit signal is re-raised
// outward for free.
//
// Waiting is unbounded, deliberately. Every call, loop iteration and wait is
// a safe point (stopFlag), so only a task inside one long crossing into Go
// can keep the block waiting after the cancel; the `drain:` budget that bounds a supervisor's
// shutdown is a supervisor concept and a block has no equivalent, because a
// block's tasks are all awaited by Rule 2. The wait is at site, the block,
// and does not end with the frame's context, which the cancel just ended.
func ScopeExit(fr *Frame, site Site) {
	s := fr.scope
	if s == nil {
		// Not reachable from the VM: it calls this only behind an EnterScope
		// in the same function. A Trap rather than a nil dereference so a
		// caller defect names itself.
		Trap("concurrent: ScopeExit outside a block")
	}
	s.cancel()
	if waitLatches(fr, wait{kind: waitBlock, site: site}, &s.live) == wonDeadlock {
		Trap(fr.task.deadlock)
	}
}

// --- the cancellation sentinel ----------------------------------------------

// canceled is the unwind a canceled blocking operation raises.
//
// Its own type rather than an `*Error`, because the two are recovered by
// different code for different reasons: an `*Error` is a Nomi fault the VM
// reports and exits 1 on, and this is a cooperative unwind that a task
// wrapper turns into `Outcome.Canceled`. A shared type would make the wrapper
// unable to tell "my task was canceled" from "my task divided by zero", which
// is precisely the distinction std/tasks' enum exists to draw.
//
// Empty: there is nothing to carry. Which task was canceled is known to the
// wrapper that recovers it, and a cancellation has no message because it is not
// a failure.
type canceled struct{}

// raiseCanceled unwinds the current task because its context ended.
//
// A raise is only correct where something up the stack recovers it. Two
// things do: a block task's wrapper (spawnScopeTask), and the recover at the root of an
// activation a host started (NewHostFrame, read with Unwound). Raising on
// any other frame outside a task would reach a top-level recover that
// re-panics anything that is not an `*Error` in order to keep the Go
// traceback for a runtime bug. That is the right answer for a runtime bug
// and the wrong one for a program.
//
// # The `!inTask` arm has three causes
//
// A frame's ctx is closed by a blockScope's `cancel` (only in ScopeExit, after its
// body has finished), by a Task's, by `rt.EnterDeadline` (frame.go), or by
// the host whose activation the main line runs in (fr.host). The last two
// close the ctx on the main goroutine, while the body runs. A host's end is
// read first and unwinds: an embedder that cancels its Program.Call, or
// whose deadline passes, gets its context's error back, whatever deadline
// the program had in force.
//
// Take an ordinary program: `with Prog.context =
// Context.with_timeout(Prog.context, Duration.milliseconds(50))` followed by
// `timer.sleep(Duration.seconds(300))`. The right report is
//
//	deadline exceeded: the context in force when `main` blocked ran out, so
//	the remaining work was not run
//
// and without the deadline arm the program would report `concurrent:
// cancellation reached a frame with no task to unwind`, a diagnostic about a
// lowering bug, to a user whose program was merely bounded. A corpus run cannot
// catch this, because it compares runs where every case passed.
//
// So the deadline is told apart by `fr.underDeadline` and gets its own
// answer. The lowering-bug Trap is kept rather than replaced: a cancellation
// that arrives with no task, no host's end and no deadline in force still has
// no explanation,
// and TestConcurrent_StrayCancellationIsAFault constructs exactly that and must
// still see it. Reporting the deadline unconditionally would name a
// deadline that does not exist.
//
// The deadline arm also requires the ctx to have ended by its deadline. Inside
// a block the flag alone is not enough: awaiting a task that `Task.cancel`
// stopped raises here with the block's ctx still live, and naming the deadline
// then would report one that has not run out.
// MainDeadlineFault is the fault a program reports when a deadline its main
// line was given runs out while it blocks. `nomi run` and `compiler.run` spell
// it through this constant.
const MainDeadlineFault = "deadline exceeded: the context in force when `main` blocked " +
	"ran out, so the remaining work was not run"

func raiseCanceled(fr *Frame) {
	if !fr.inTask {
		if fr.host != nil && fr.host.Err() != nil {
			// A third cause: the host that started this activation
			// (NewHostFrame) stopped it. It unwinds to the host's recover
			// (Unwound), which answers the host's context error. It comes
			// before the deadline arm, since a host's deadline also ends a
			// deadline's context derived from it.
			panic(canceled{})
		}
		if fr.underDeadline && errors.Is(fr.ctx.Err(), context.DeadlineExceeded) {
			// Nothing else can cancel main-line code, so a
			// cancellation arriving here is the deadline it was given. It has to
			// be reported or the program exits having silently skipped the rest
			// of its work.
			Trap(MainDeadlineFault)
		}
		Trap("concurrent: cancellation reached a frame with no task to unwind")
	}
	panic(canceled{})
}

// AwaitedCanceledTaskText is the fault a program reports when its main line
// awaits a task that was canceled. One spelling, used by `Task.await` and
// `Task.await_all`.
func AwaitedCanceledTaskText() string {
	return "task canceled: `main` awaited a task that was canceled, so the remaining " +
		"work was not run; use `Task.outcome` to read a cancellation you asked for"
}

// raiseAwaitedCancel propagates the cancellation of a task the caller awaited.
//
// std/tasks.nomi: the cancellation "propagates up the ownership chain rather
// than being returned, the same way it would have surfaced had the body run
// inline". Inside a task that is the ordinary unwind, and the awaiting task
// settles Canceled. On the main line there is no owner above, so the program
// fails, and neither of raiseCanceled's two answers is the reason: nothing
// canceled the caller's context and no deadline ran out — `Task.cancel` stopped
// the awaited task. A caller whose own context has ended (a deadline that also
// canceled the task, say) is raiseCanceled's case and keeps its text.
func raiseAwaitedCancel(fr *Frame) {
	if !fr.inTask && fr.ctx.Err() == nil {
		Trap(AwaitedCanceledTaskText())
	}
	raiseCanceled(fr)
}

// CancelIfDone raises the cancellation unwind when fr's context has already
// ended, and does nothing otherwise.
//
// Every blocking operation calls it after a wait its frame's context ended:
// `TimerSleep` in opaque.go, the queue's waits in queue.go, std's adapters
// (internal/stdprocess's wait), and an embedder's host function that waits
// on rt.Frame.Context and should stop its task rather than answer a value.
// So the raise has one implementation and its guard cannot be forgotten.
func CancelIfDone(fr *Frame) {
	select {
	case <-fr.ctx.Done():
		raiseCanceled(fr)
	default:
	}
}

// --- Task ------------------------------------------------------------------

// task is one in-flight or completed task's state.
//
// `value`, `tag` and `fail` are written by the task goroutine before it opens
// `end`, and read by an awaiter only after finding it open. The latch's lock
// is the happens-before edge, so no mutex of the task's is needed and the
// race detector agrees — which is asserted rather than assumed, see the
// `-race` fixtures in concurrent_test.go.
type task[T any] struct {
	taskEnd
	value T
}

// taskEnd is the part of a task's state that names no type: whether and how
// it ended. The block's end waits on it for a task ScopeStart or ScopeServe
// started, and reads how a task ended without its handle.
type taskEnd struct {
	// end holds a count of 1 until the task settles.
	end    latch
	cancel context.CancelFunc
	fail   Failure
	tag    uint8
	// scope is the block the task belongs to, or nil for a supervised task.
	scope *blockScope
	// rec is the registry's record of the task, which every frame the task
	// runs on carries (Frame.task): what tells an actor's own sends from
	// another task's (queue.runOf).
	rec *taskRec
	// observed says code read how the task ended: `Task.await`,
	// `Task.outcome` or `Task.await_all` took it, or `await_all` raised its
	// failure. A block's normal end raises the first failure no code
	// observed (ScopeFinish).
	observed atomic.Bool
	// ended orders the task's end among every task's (endings), written by
	// settle before it opens end, so a waiter that finds end open reads it.
	ended uint64
}

// endings counts the tasks that have ended, in the order they ended.
var endings atomic.Uint64

// settle records that the task has ended, then opens end, waking its
// awaiters. Every task's end opens here.
func (t *taskEnd) settle() {
	t.ended = endings.Add(1)
	t.end.add(-1)
}

// newTaskState is a task not yet settled.
func newTaskState[T any](cancel context.CancelFunc) *task[T] {
	t := &task[T]{taskEnd: taskEnd{cancel: cancel}}
	t.end.count = 1
	return t
}

// Task is Nomi's `std/tasks.Task<T>`: a handle on work running in the enclosing
// `concurrent { }` block.
//
// A one-field struct over an unexported pointer, for two reasons: the field
// stays unreachable from another package, and the value is copyable so
// `rt.Task[int64]` can be the Go type a `stdGenHostSpecs` row names without
// every position having to spell a pointer.
type Task[T any] struct {
	t *task[T]
}

// Scope is Nomi's std/tasks `Scope`: the value a `concurrent` block binds
// (`concurrent scope`), which names the block. A one-field struct over an
// unexported pointer, `Task[T]`'s arrangement, so the value is copyable and
// nothing a program lowers reaches inside it.
type Scope struct{ s *blockScope }

// ScopeOf is the Scope that names the block fr runs the body of, fr a frame
// EnterScope returned.
func ScopeOf(fr *Frame) Scope {
	if fr.scope == nil {
		Trap("concurrent: a block's Scope outside a block")
	}
	return Scope{s: fr.scope}
}

// ScopeSpawn is `Task.spawn(scope, body)` at site: body runs as a task of
// the block sc names, whatever block or task fr is in. The block cancels it
// at its end if it still runs, and its failure is the block's when no code
// reads it (ScopeFinish).
//
// The goroutine, its deferred actions and the body's frame are
// spawnScopeTask's, shared with `Task.spawn_all`. `spawn` is that with no
// batch semaphore.
//
// A block whose context has ended (the block has ended or is ending, or what
// it runs under was canceled) gets no new task: the call runs nothing and
// answers a task already settled Canceled, so a Scope kept past its block as
// an `Owner` traps nowhere. The block's end cancels the context before it
// waits for its tasks, and enroll counts a task in only while the context
// has not ended, so the wait never misses a task.
func ScopeSpawn[T any](fr *Frame, site Site, sc Scope, body func(*Frame) T) Task[T] {
	if !sc.s.enroll() {
		return canceledTask[T]()
	}
	return spawnScopeTask(fr, site, sc.s, nil, nil, time.Time{}, body)
}

// ScopeSpawnWithTimeout is std's internal `Task.spawn_with_timeout(scope, wait, body)`,
// the spawn under `Task.with_timeout`: ScopeSpawn, with the task's Go context
// (Frame.Context) answering a deadline wait from now, or the deadline it
// already had when that is earlier, so a Go host function under the body
// learns when its work will be canceled. The deadline ends nothing:
// `Task.with_timeout` cancels the task when its wait runs out, and the task ends
// as any canceled task does. A wait of zero or less is a deadline already
// reached.
func ScopeSpawnWithTimeout[T any](fr *Frame, site Site, sc Scope, wait Duration, body func(*Frame) T) Task[T] {
	if !sc.s.enroll() {
		return canceledTask[T]()
	}
	return spawnScopeTask(fr, site, sc.s, nil, nil, withinDeadline(time.Now(), wait), body)
}

// withinDeadline is the deadline a wait from now gives: now itself for a
// wait of zero or less. A Duration is int64 nanoseconds, under 293 years,
// and time.Time holds now plus any of them, so the sum never wraps.
func withinDeadline(now time.Time, wait Duration) time.Time {
	if wait <= 0 {
		return now
	}
	return now.Add(time.Duration(wait))
}

// deadlineContext is a task's context that answers the deadline at, or its
// parent's deadline when that is earlier. Done, Err and Value are the task's own:
// it ends when the task is canceled and at no deadline, so Go code that
// reads the deadline (a dialer, an HTTP client, a database driver) bounds
// its work by it, and the cancel stays the one that ends the task.
type deadlineContext struct {
	context.Context
	at time.Time
}

func (c deadlineContext) Deadline() (time.Time, bool) {
	if d, ok := c.Context.Deadline(); ok && d.Before(c.at) {
		return d, true
	}
	return c.at, true
}

// ScopeStart is std's internal `Scope.start(scope, body)`, `Owner.spawn`
// for a Scope: body runs as a task of the block sc names, as ScopeSpawn
// runs one, and the block's normal end waits for it to finish
// (ScopeFinish). The request is registered before the call returns, so the
// block's body cannot finish first. On a block whose context has ended it
// runs nothing and answers a task already Canceled. A block that unwinds
// cancels the task.
func ScopeStart[T any](fr *Frame, site Site, sc Scope, body func(*Frame) T) Task[T] {
	if !sc.s.enroll() {
		return canceledTask[T]()
	}
	h := spawnScopeTask(fr, site, sc.s, nil, nil, time.Time{}, body)
	sc.s.addStarted(&h.t.taskEnd)
	return h
}

// ScopeServe is std's internal `Scope.start_serving?(scope, inbox, body)`,
// under std::tasks' `Owner.serve` for a Scope: body runs as a task of the
// block sc names, as ScopeSpawn runs one, and the block's normal end closes
// inbox and waits for the task (ScopeFinish), so a task that reads inbox
// until it closes handles what is queued and ends. The request is
// registered before the call returns, so the block's body cannot finish
// first. It reports false, starting nothing, when the block's context has
// ended or its actors have begun to close. A block that unwinds closes
// nothing and cancels the task.
//
// No feed is counted on inbox, as a supervisor's task counts one: the close
// comes from the block's own frame, a task of the program, so a program
// whose every task waits, that frame among them, is deadlocked.
//
// of is the actor the task belongs to, for `Owner.serve` on
// `Actor.as_owner(actor)`, an actor of this block; a zero Closer for one of
// the block's own. The block closes such a helper just before that actor
// (served.go), and starts one while its actors close as long as that actor
// is open.
func ScopeServe(fr *Frame, site Site, sc Scope, of, inbox Closer, body func(*Frame) Unit) bool {
	s := sc.s
	return s.served.start(inbox.q, inbox.actor, of.server(), func(e *server) bool {
		if !s.enroll() {
			return false
		}
		h := spawnScopeTask(fr, site, s, nil, func() { s.served.remove(e) }, time.Time{}, body)
		e.task, e.scope = &h.t.taskEnd, s
		return true
	})
}

// CanceledTask is a task that never ran, settled Canceled: what
// `Owner.spawn` on `Actor.as_owner(actor)` answers once the actor has closed
// or ended, as a spawn on a block that has ended answers.
func CanceledTask[T any]() Task[T] {
	return canceledTask[T]()
}

// canceledTask is a task that never ran, settled Canceled: what a spawn on
// a block that has ended answers.
func canceledTask[T any]() Task[T] {
	t := newTaskState[T](func() {})
	t.tag = TagCanceled
	t.settle()
	return Task[T]{t: t}
}

// enroll counts one task into the block's live latch, unless the block's
// context has ended, and reports whether it did. The check and the count are
// one step under the latch's lock, which the block's wait takes after its
// cancel.
func (s *blockScope) enroll() bool {
	s.live.mu.Lock()
	defer s.live.mu.Unlock()
	if s.ctx.Err() != nil {
		return false
	}
	s.live.count++
	return true
}

// spawnScopeTask starts one task in a scope that has counted it into its
// live latch, and returns its handle.
//
// Shared by `Task.spawn` (ScopeSpawn), `Task.spawn_all`, `Scope.start`
// (ScopeStart) and `Scope.start_serving?` (ScopeServe), which differ only
// in what they hand it: `spawn` a body closing over nothing and no limit, `spawn_all` a body
// that applies the caller's function to one item, plus a semaphore shared across
// the batch. It is shared because the four deferred actions below decide how a task's
// outcome is classified, and two copies of that classification are two things
// that can disagree about whether a Go panic is `Panicked` or `Trapped`.
//
// # The goroutine's deferred actions, in the order they run
//
// Go runs deferred functions LIFO, so they are registered in reverse. The order
// matters and each step depends on the one before it:
//
//  1. Recover, and classify. This must be innermost: it is what stops a task's
//     panic from killing the process, and it is where the outcome is decided.
//  2. Open `end`, which publishes the outcome and wakes the awaiters. After
//     the recover, so an awaiter never finds a task open that has not
//     settled.
//  3. `ended`, which a served task's start gives and every other leaves nil:
//     it takes the task off the block's served tasks. After the publish, so
//     a block that ends finds the task listed, and waits for it, until its
//     failure is recorded (ScopeFinish).
//  4. `cancel()`, releasing the derived context. After the publish, because a
//     context leak is cheap and an unpublished outcome is a hang.
//  5. Count the task out of the block's `live` latch, which is what
//     `ScopeExit` waits for, so the block cannot proceed until every step
//     above has run.
//  6. Take the task's record out of the registry. Outermost, so every wake
//     above is recorded while the task still counts as running (package
//     doc, "Deadlock").
//
// Between the fourth and fifth, taskEnded takes the task off the live count
// (runtimecounts.go), so a block that has exited counts none of its tasks.
//
// # The body's frame
//
// A fresh Frame over the task's context, not the scope's, so `Task.cancel` on
// this task alone reaches this body and no sibling's. `inTask` is set here and
// nowhere else: it is the fact that makes a cancellation raisable, and this
// wrapper is the thing that recovers it. It carries the task's record, made
// here by the spawner, which runs, so the registry never counts the new task
// out before it starts.
//
// # The semaphore, when there is one
//
// `sem` bounds how many of a batch run at once and is nil for a lone `spawn`.
// The worker takes a slot inside the goroutine and releases it when its body
// ends, so the spawn itself never blocks: `Task.spawn_all` hands every handle
// back at once and only execution is throttled. std/tasks.nomi states that
// contract ("`max_running` throttles execution, not enqueueing").
//
// A task still queued when the block unwinds never runs and settles
// `Canceled` — starting work the block is about to cancel helps nobody. The
// wait is on the task's `ctx`, which is the `fr.ctx` of the frame this body
// will run on, so this wait obeys the one deadline chokepoint like every other
// blocking operation in this package rather than reading a second clock.
//
// # A deadline, when there is one
//
// A non-zero `until` is a deadline the body's frame answers Go code
// (deadlineContext): ScopeSpawnWithTimeout's. It changes only what the frame's
// context reports, never when it ends.
func spawnScopeTask[T any](fr *Frame, site Site, s *blockScope, sem *semaphore, ended func(), until time.Time, body func(*Frame) T) Task[T] {
	ctx, cancel := context.WithCancel(s.ctx)
	frameCtx := context.Context(ctx)
	if !until.IsZero() {
		frameCtx = deadlineContext{Context: ctx, at: until}
	}
	t := newTaskState[T](cancel)
	t.scope = s
	rec := newTask(fr, site, nil)
	t.rec = rec
	// `app` is carried from the spawn site's frame: a snapshot taken at
	// spawn. A block task keeps the spawner's deadline, unlike a supervised
	// one, because the block joins it — see supervisorEnroll.
	//
	// `scope` is the block's, which `Task.await_all` in the body reads to
	// stop at the block's first failure. A task the body starts names its
	// block by a Scope value, never by this frame.
	taskFr := &Frame{ctx: frameCtx, forcing: fr.forcing, app: fr.app, booted: fr.booted, scope: s, inTask: true, stop: stopFlag(ctx), task: rec, capture: fr.capture, files: fr.files, processes: fr.processes, network: fr.network}
	taskBegan()
	go func() {
		defer tasks.remove(rec)
		defer s.live.add(-1)
		defer taskEnded()
		defer cancel()
		if ended != nil {
			defer ended()
		}
		defer t.settle()
		defer func() {
			if r := recover(); r != nil {
				t.tag, t.fail = endingOf(r)
			}
			if t.tag == TagFailed {
				s.noteFailure(&t.taskEnd)
			}
		}()
		if sem != nil {
			if !sem.acquire(taskFr, wait{kind: waitSlot, site: site, ctx: ctx}) {
				// `case nil:` above leaves this tag alone, so returning here
				// settles the task Canceled without the body ever running.
				t.tag = TagCanceled
				return
			}
			// Released ahead of the classification defer, which is correct
			// in both directions: on the normal path the slot frees as soon
			// as the body ends, and while a panic unwinds the release runs
			// first and the recover above still catches it — a later-running
			// defer recovers a panic just as an earlier one would.
			defer sem.release()
		}
		tasks.inBody(rec, true)
		t.value = body(taskFr)
		t.tag = TagCompleted
	}()
	return Task[T]{t: t}
}

// endingOf classifies what a body's recover caught, r not nil: a
// cancellation's unwind is TagCanceled, and anything else TagFailed with its
// Failure. A Nomi fault is `Trapped`, with its text, since a Nomi runtime
// error is reported that way (the file header) and `Panicked` is std's name
// for a bug rather than for arithmetic. Any other panic is a defect in rt or
// in the VM, swallowed rather than allowed to kill the process for the
// reason the file header gives, and reported as `Panicked` so the two are
// told apart in an Outcome. A block's task (spawnScopeTask), a supervised
// task's run (runSupervisedBody) and a call's step (ReplySlotRun)
// classify with it.
func endingOf(r any) (tag uint8, fail Failure) {
	switch r := r.(type) {
	case canceled:
		return TagCanceled, Failure{}
	case *Error:
		return TagFailed, Trapped(r.Msg)
	default:
		return TagFailed, Panicked(fmt.Sprint(r))
	}
}

// TaskAwait is `Task.await(task)`: block until the task settles and return its
// value, inheriting anything that is not a completion.
//
// Two channels, which is std/tasks.nomi's own framing. The value channel is
// ordinary — an `Err` the body returned deliberately arrives here as a value and
// `try Task.await(t)` propagates it like any other Result. The failure channel
// is out of band: there is no `Err` to match on because the task never chose to
// produce one, so awaiting a failed task fails the awaiter with the fault the
// body raised. The report is exactly the body's own fault text, so
// `Trap(fail.Msg)` and not a wrapped one.
//
// A single await deliberately does not react to a sibling's failure. Only
// `await_all` short-circuits, because a caller holding one handle may be about
// to absorb that sibling's failure with `Task.outcome` — reacting here would
// take that decision away from them.
//
// The caller's own context is watched beside the task's end, which is how an
// ancestor's cancellation reaches an awaiter parked on a task that will never
// finish. The wait is at site.
func TaskAwait[T any](fr *Frame, site Site, h Task[T]) T {
	t := h.t
	awaitTask(fr, site, t)
	t.observed.Store(true)
	switch t.tag {
	case TagCompleted:
		return t.value
	case TagCanceled:
		// std/tasks.nomi: "awaiting a task you canceled propagates the
		// cancellation for the same reason". See raiseAwaitedCancel for what
		// that means on the main line.
		raiseAwaitedCancel(fr)
	default:
		TrapAwaited(t.fail.Msg)
	}
	// Unreachable: every arm above either returns or panics. Go needs a
	// terminal statement and a zero value would be a wrong answer, so this is a
	// panic rather than a `return`.
	panic("unreachable")
}

// TaskOutcomeOf is `Task.outcome(task)`: wait for the task and hand back how it
// ended, rather than inheriting it.
//
// `outcome` is the primitive and `await` is this plus propagation of the two
// non-Completed cases. Both read the one recorded terminal state, so the pair
// cannot drift into two answers.
//
// The wait is identical to `await`'s. The distinction is what happens after it,
// not whether there is one.
//
// `Canceled` is a value only to a frame that still runs. A frame whose own
// context has ended was stopped too, by the deadline or the cancel that
// stopped the task, and unwinds here as it would have had its wait ended on
// its context: which of the two woke it, or whether the task had settled
// before it looked, does not change the answer (the file header, "Reading a
// canceled task from a frame that was stopped too").
func TaskOutcomeOf[T any](fr *Frame, site Site, h Task[T]) Outcome[T] {
	t := h.t
	awaitTask(fr, site, t)
	t.observed.Store(true)
	switch t.tag {
	case TagCompleted:
		return Completed(t.value)
	case TagCanceled:
		CancelIfDone(fr)
		return Canceled[T]()
	default:
		return Failed[T](t.fail)
	}
}

// awaitTask waits at site until t settles, unwinding when fr's context ends
// first, the one wait `await` and `outcome` share.
func awaitTask[T any](fr *Frame, site Site, t *task[T]) {
	waitEnds(fr, wait{kind: waitTask, site: site, ctx: fr.ctx}, &t.end)
}

// TaskEnding is a task's end with the type of its value left out: what a
// wait over several tasks reads (TasksFirstEnded).
type TaskEnding struct{ t *taskEnd }

// EndingOf is h's end.
func EndingOf[T any](h Task[T]) TaskEnding { return TaskEnding{t: &h.t.taskEnd} }

// TasksFirstEnded is std's internal `Task.first_ended(tasks)`: it waits at
// site until one of ends has ended, completed, failed or canceled, and
// answers the index of the one that ended first. A task that had ended
// before the call counts by when it ended, so the answer is the earliest
// among those that have. It reads no outcome, so a task's failure is
// still the code's to observe. The wait ends as `Task.await`'s does: the
// end of fr's context unwinds it, and a wait no task can end is the
// deadlock report. ends holds at least one task.
func TasksFirstEnded(fr *Frame, site Site, ends []TaskEnding) int {
	if len(ends) == 0 {
		Trap("Task.first_ended: no task to wait for")
	}
	ls := make([]*latch, len(ends))
	for i, e := range ends {
		ls[i] = &e.t.end
	}
	waitEnds(fr, wait{kind: waitTask, site: site, ctx: fr.ctx}, ls...)
	first := -1
	var at uint64
	for i, e := range ends {
		e.t.end.mu.Lock()
		if e.t.end.count == 0 && (first < 0 || e.t.ended < at) {
			first, at = i, e.t.ended
		}
		e.t.end.mu.Unlock()
	}
	return first
}

// TaskEndedWithin is std's internal `Task.ended_within?(task, wait)`: it
// waits at site for e's task to end, at most wait on the clock in force,
// and answers whether it ended. A task that has ended answers true at once,
// whatever the wait. The timer is the waiting goroutine's, so under a
// virtual clock it runs on the bubble's clock, as `timer.sleep` does.
func TaskEndedWithin(fr *Frame, site Site, e TaskEnding, d Duration) bool {
	w := wait{kind: waitTask, site: site, ctx: fr.ctx, timed: true, after: d, afterWon: 1}
	return waitEnds(fr, w, &e.t.end) == 0
}

// waitEnds waits on fr, as w says, until one of ends, tasks' end latches,
// is open: the one wait on how a task ended. It answers the index of an
// open one, or w.afterWon when w's timer ran out first, and unwinds when
// fr's context ends first.
func waitEnds(fr *Frame, w wait, ends ...*latch) int {
	won := waitLatches(fr, w, ends...)
	switch won {
	case wonCanceled:
		raiseCanceled(fr)
	case wonDeadlock:
		Trap(fr.task.deadlock)
	}
	return won
}

// TaskCancel is `Task.cancel(task)`: ask one task to stop, leaving its siblings
// alone.
//
// It does not release the caller from awaiting — Rule 2 still holds, so there
// are still no orphan tasks — but the await returns promptly instead of waiting
// for work that will never finish.
//
// Idempotent, and a no-op on a task that already finished. Both fall out of
// `context.CancelFunc`'s own semantics.
func TaskCancel[T any](h Task[T]) Unit {
	h.t.cancel()
	return Unit{}
}

// TaskSpawnAll is `Task.spawn_all(scope, source, f, max_running:)`: spawn one
// task of the block sc names per item of `source`, running at most
// `maxRunning` of them at once, and hand back a handle for each.
//
// # Terminal, not lazy
//
// The source is drained completely before the first handle is returned,
// because a lazy sequence of tasks would spawn after its block had exited, with the bodies never running. So this consumes the whole
// `Iter` and returns a materialized `List<Task<U>>`, and it inherits
// `Iter.to_list`'s infinite-source hazard — `max_running` throttles execution,
// not enqueueing, so memory still grows on an endless source. std/tasks.nomi
// says exactly that and it is not a gap here.
//
// # The drain runs on the caller's frame, the bodies do not
//
// `src.Run(fr, ...)` is the caller's own work: a `Seq` is a push pipeline whose
// stages are ordinary functions, so draining it must see the caller's frame and
// its cancellation, exactly as `rt.SeqToListCells` does. Each body then runs on the
// per-task frame `spawnScopeTask` builds. That split is why
// `spawn_all` accepts a plain module function where `spawn` demands a lambda
// written at the call site: the frame a body needs is supplied here rather than
// captured at the call site, so there is no frame for a callback to get wrong.
//
// # One semaphore for the batch
//
// Sized by the limit and shared by every task, so the tasks contend with each
// other and with nothing else. Spawning stays eager — the caller gets all the
// handles at once — and only execution is throttled; `spawnScopeTask` holds a
// slot for the duration of one body.
//
// std declares max_running a PositiveInt, so a bound of 0, which would spawn
// tasks that never run, does not compile, and a computed one goes through
// `PositiveInt.option_from`.
func TaskSpawnAll[T, U any](fr *Frame, site Site, sc Scope, src Seq[T], f func(*Frame, T) U, maxRunning int64) *List[Task[U]] {
	var items []T
	src.Run(fr, func(fr *Frame, item T) bool {
		items = append(items, item)
		return true
	})
	sem := newSemaphore(maxRunning)
	out := make([]Task[U], 0, len(items))
	for _, item := range items {
		if !sc.s.enroll() {
			// The block has ended, or is ending: this item, and each after
			// it, gets a task already settled Canceled, as ScopeSpawn
			// answers one.
			out = append(out, canceledTask[U]())
			continue
		}
		// `item` is captured by value into this closure, which is what makes
		// each body see its own element. Go 1.22+ scopes a range variable per
		// iteration, but the parameter here is explicit rather than relying on
		// that: this closure outlives the loop by construction.
		out = append(out, spawnScopeTask(fr, site, sc.s, sem, nil, time.Time{}, func(taskFr *Frame) U {
			return f(taskFr, item)
		}))
	}
	return listFromSlice(out)
}

// TaskAwaitAll is `Task.await_all(tasks)`: wait for every task and collect their
// values, in the order the tasks were spawned.
//
// An `Err` does not short-circuit and a failure does, which is std's rule and
// the reason this is not a loop over `TaskAwait`. What happens to the
// other tasks when item 3 returns `Err` is a policy a program should decide
// deliberately, so the Err arrives as a value; a failure settles the outcome, so
// waiting buys nothing and the batch surfaces it at once.
//
// The short-circuit reads the scope's first-failure record rather than watching
// each task, so it needs no watcher goroutine — see blockScope.failedOnce, including
// the cost std documents for it.
//
// A `List` in, a `List` out, in spawn order. Nomi's List is a persistent cons
// cell built head-first, so the results are collected into a slice and folded
// back in reverse; `listFromSlice` is the one place that reversal lives.
func TaskAwaitAll[T any](fr *Frame, site Site, batch *List[Task[T]]) *List[T] {
	handles := listToSlice(batch)
	out := make([]T, 0, len(handles))
	for _, h := range handles {
		t := h.t
		// Two waits, and which one applies is decided by whether this frame is
		// inside a `concurrent` block.
		//
		// A block-owned batch short-circuits on the scope's failure: some task
		// in the scope died, it may or may not be this one, and either way the
		// batch is settled — so the caller inherits the first failure recorded.
		// That is `Task.await_all`'s stated rule and the reason it watches every
		// task rather than awaiting in order.
		//
		// A group-owned batch — handles from `Task.spawn_each` on a supervisor — has no
		// scope, and none is required. std permits awaiting these outside any
		// block because nothing cancels them at block exit: the supervisor owns
		// them (16-concurrency/supervisors_test.nomi: "Safe for group-owned work
		// in a way it is not for block-owned tasks"). Trapping here with
		// `Task.await_all: no enclosing concurrent block` would reject a valid
		// program.
		//
		// There is nothing to short-circuit on in that case, and that is a fact
		// about supervisors rather than a degradation: a supervisor's failure
		// policy is its own (report, restart, or give up), so a sibling's death
		// never reaches the awaiter.
		//
		// The task's end is listed first, so a task that has settled is read
		// even when a failure is recorded too.
		w := wait{kind: waitTask, site: site, ctx: fr.ctx}
		var won int
		if s := fr.scope; s != nil {
			won = waitLatches(fr, w, &t.end, &s.failed)
		} else {
			won = waitLatches(fr, w, &t.end)
		}
		switch won {
		case 1:
			first := fr.scope.failuresSoFar()[0]
			first.observed.Store(true)
			TrapAwaited(first.fail.Msg)
		case wonCanceled:
			raiseCanceled(fr)
		case wonDeadlock:
			Trap(fr.task.deadlock)
		}
		t.observed.Store(true)
		switch t.tag {
		case TagCompleted:
			out = append(out, t.value)
		case TagCanceled:
			raiseAwaitedCancel(fr)
		default:
			TrapAwaited(t.fail.Msg)
		}
	}
	return listFromSlice(out)
}

// listToSlice flattens a cons list into a slice, so a batch can be walked
// forwards without recursion.
//
// Local to this file rather than exported from list.go: the only caller is
// TaskAwaitAll, and a public conversion pair would invite a caller to
// round-trip a list through a slice — which would lose the structural
// sharing list.go's header exists to preserve.
func listToSlice[T any](xs *List[T]) []T {
	n := 0
	if xs != nil {
		n = xs.Len
	}
	out := make([]T, 0, n)
	for c := xs; c != nil; c = c.Tail {
		out = append(out, c.Head)
	}
	return out
}

// listFromSlice folds a slice back into a cons list, preserving order.
//
// Backward, because `Cons` prepends: walking forward would reverse the batch,
// and `await_all`'s documented contract is "in the order the tasks were
// spawned".
func listFromSlice[T any](vs []T) *List[T] {
	var out *List[T]
	for i := len(vs) - 1; i >= 0; i-- {
		out = Cons(vs[i], out)
	}
	return out
}
