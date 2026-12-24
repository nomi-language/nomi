package rt

import (
	"context"
	"errors"
	"fmt"
	"io"
	"os"
	"sync"
	"sync/atomic"
	"time"
)

// The program's scope: the TaskScope in the `Startup` `boot` receives, for work that has to
// outlive the call that started it. A process runs one program, and a program
// has one such scope, which is also what shuts it down.
//
// # The frame is the threading, as it is for `concurrent`
//
// concurrent.go's header is the long version. A task of the program's scope
// needs its own cancellation context reaching `timer.sleep` inside a plain
// function called from the body, and `*Frame` already carries a
// `context.Context` into every call. So its body is a `func(*Frame)` over a
// frame built from the scope's context, which also detaches it from the
// spawner's deadline.
//
// # The shutdown wait is a grace period, not an unwind window
//
// In-flight work runs to completion; only when shutdownWait runs out is the
// remainder canceled. Canceled work then gets unwindBudget to reach a safe
// point and run its deferred calls, and is abandoned after that. Canceling
// first would be wrong: a sleeping task sees a canceled ctx at its first safe
// point and unwinds without doing its work, and shutdown would be racy on
// whether a just-spawned goroutine had reached a safe point. Bounding the
// wait after the cancel is what keeps shutdown finite: a CPU-bound task never
// reaches a safe point, and a deferred call's wait does not answer the cancel
// (Unstoppable), so waiting for either could hang it forever. The drain's
// end, the root's cancel, is every background task's final stop, so a
// cleanup still waiting then wakes and its task ends.
//
// # A failure is reported, and nothing runs again
//
// A task that traps has no caller to propagate to, so its failure goes to
// the runtime's diagnostic output (ReportFailure), and the program carries
// on. Nothing runs the task again.
//
// # The scope is process-wide
//
// A package-level value serves one program per process. The one caller that
// needs per-run isolation is the test harness, and it takes it explicitly:
// ResetProgram drains and drops it, and a test run calls it after every case.
//
// A case in a virtual-time bubble (RunBubbled) drains inside the bubble, so
// the shutdown wait is spent in virtual time, and the scope stays drained
// until the bubble has ended: a task the drain woke that registers a drain
// hook, starts a task or subscribes to signals afterward has it end at once,
// on its own goroutine, inside its own bubble. The scope is dropped only once
// nothing the case started can run again. Dropping it inside the bubble would
// let such a task register into the next case's scope, whose drain would then
// close a channel another bubble made, which Go ends the process for. For the
// same reason a bubble that has not ended once its case's time ran out, which
// is waiting outside the program, is given up on, and no case starts in the
// process after it (RunBubbled).
//
// # Signal handling is not here, and that is a rule rather than a gap
//
// `RunOptions.HandleSignals` is set only by the CLI: a library must not install
// a process-wide handler.

// shutdownWait is how long shutdown lets the tasks of the program's scope and
// its streams' producers run before it cancels them, and how long the actors'
// close may then take. Long enough for an in-flight request or write to land,
// short enough that one wedged worker does not hold up a container restart.
const shutdownWait = 5 * time.Second

// unwindBudget is how long a drain waits, after canceling the remaining work,
// for that work to unwind: to reach a safe point and run its deferred calls. A
// task asleep or waiting on a queue unwinds at once; the budget bounds a task
// that never reaches a safe point and a deferred call that waits, which is
// abandoned when it runs out, its wait ended by the drain's end.
const unwindBudget = time.Second

// programScope is the state behind the program's TaskScope.
type programScope struct {
	// root is canceled when the drain ends: every background task's final
	// stop, and what stops an actor still running. ctx, under it, is canceled
	// once the ordinary tasks have had their grace period.
	root       context.Context
	cancelRoot context.CancelFunc
	ctx        context.Context
	cancel     context.CancelFunc

	// ordinary counts the enrolled tasks that end before the actors close
	// (server.closesLast): the ones `Task.spawn` started and the streams'
	// producers, what the drain gives a grace period and then cancels. An
	// actor's task runs until its inbox closes (served.go), so it is not
	// counted.
	//
	// The spawning goroutine adds before the worker starts, so a drain
	// that begins after the spawn returned always sees the task. It is open
	// while the count is 0, so a scope with no ordinary task drains at once.
	ordinary latch

	// counted counts the tasks `Task.spawn` started on the scope.
	counted latch

	// served is the tasks the scope serves a queue with: its streams close
	// when the drain starts, and its actors after its other tasks have ended
	// (served.go).
	served servers

	mu sync.Mutex

	// drained guards against a second drain pass: the program drains after the
	// entry function returns, and a signal handler may have started one.
	// drainEnded closes when the first pass ends, and a later DrainProgram
	// waits for it. signalStatus is the exit status of the SIGINT or SIGTERM
	// that started the drain (DrainForSignal), 0 when none did.
	drained      bool
	drainEnded   chan struct{}
	signalStatus int

	// drainHooks run when the drain starts, before the grace period
	// (OnDrain). Keyed so a hook can unregister itself.
	drainHooks map[int]func()
	nextHook   int
}

var (
	programMu    sync.Mutex
	programInUse *programScope
)

// program returns the process's program scope, creating it on first use.
func program() *programScope {
	programMu.Lock()
	defer programMu.Unlock()
	if programInUse == nil {
		root, cancelRoot := context.WithCancel(context.Background())
		ctx, cancel := context.WithCancel(root)
		programInUse = &programScope{
			root: root, cancelRoot: cancelRoot,
			ctx: ctx, cancel: cancel,
			served: servers{fed: true},
		}
	}
	return programInUse
}

// TaskScopeOfProgram is the program's scope, which the `Startup` a machine
// passes to `boot` holds. It is also std's internal
// `startup.program_scope()`, under the `Startup.new` a test calls: a test
// run drops the scope after each case (ResetProgram), so there it is the
// running case's own.
func TaskScopeOfProgram() TaskScope { return TaskScope{s: program()} }

// serving is the scope's served tasks, which the drain closes.
func (p *programScope) serving() *servers { return &p.served }

// spawned counts the tasks `Task.spawn` started on the scope.
func (p *programScope) spawned() *latch { return &p.counted }

// start starts one background task (scope.start) and reports true: a task
// started once the drain has canceled the scope's work settles Canceled
// without running.
//
// The body's frame is built over the program scope's context, not the
// spawner's. Such work outlives the call that started it, and the ceiling
// that call was under is not its ceiling. A handler bounding itself is the
// ordinary shape for request work, and inheriting its deadline would kill
// the background task it had just spawned while `ConcurrentScope.flush` reported
// success. The scoped fields inherit the spawn site's immutable snapshot
// unchanged.
//
// how.ended runs once the task has ended: its body returned or failed. A task
// canceled, by a drain or `Task.cancel`, does not run it: the drain closed
// what the task served before it canceled the task (served.go). It runs in
// the task, after the body has unwound, and before the task counts as ended,
// so a drain waits for it. A trap in it is reported and goes no further.
func (p *programScope) start(fr *Frame, site Site, t *taskEnd, body func(*Frame), how taskStart) bool {
	// Per-task cancellable context whose lifetime is the scope's, so
	// `Task.cancel` stops this task alone while the drain (or a signal reaching
	// the root) still stops all of them.
	//
	// Its values are the spawning frame's: what the machine put on every
	// frame's context (its locale data, phrase tables, streams, files, input
	// and diagnostic output). The scope's context, made outside any machine,
	// carries none of them, and a task that read its values found
	// cldrdata.Default's data instead of the program's: every locale with
	// `nomi run`, none in a built executable. The spawner's cancellation and
	// deadline are not carried; a task outlives the request that spawned it.
	values := context.Background()
	if fr != nil && fr.ctx != nil {
		values = context.WithoutCancel(fr.ctx)
	}
	taskCtx, taskCancel := context.WithCancel(values)
	// The task's cleanup, shielded from the task's own stop, runs until
	// the drain ends: the spawner's final stop, which values carries, is
	// not the task's, since the task outlives the spawner.
	taskCtx = withFinalStop(taskCtx, p.root)
	// A task that closes with the actors is not stopped with the scope's
	// other work: the drain stops it once its time is up (closeActors), or
	// with the root.
	last := how.served.closesLast()
	stopsWith := p.ctx
	if last {
		stopsWith = p.root
	}
	stopWithScope := context.AfterFunc(stopsWith, taskCancel)
	t.cancel = taskCancel
	// Recorded by the spawner, which runs, as a block's task is
	// (blockScope.start).
	rec := newTask(fr, site, true)
	if how.served != nil {
		how.served.task = t
	}

	// Enroll before returning. See programScope.ordinary.
	if !last {
		p.ordinary.add(1)
	}
	t.began()

	taskFr := &Frame{ctx: how.frameContext(taskCtx), inTask: true, stop: stopFlag(taskCtx), task: rec}
	if fr != nil {
		taskFr.forcing = fr.forcing
		taskFr.app = fr.app
		taskFr.booted = fr.booted
		taskFr.capture = fr.capture
		taskFr.files = fr.files
		taskFr.processes = fr.processes
		taskFr.network = fr.network
	}
	// The task keeps the spawner's fields as their own value, so a function
	// value made there runs in the task as made.

	taskBegan()
	go func() {
		// Outermost, after every wake the task's end makes: its awaiters
		// and the flushes (blockScope.start's order).
		defer tasks.remove(rec)
		if !last {
			defer p.ordinary.add(-1)
		}
		defer t.ended()
		defer taskEnded()
		defer t.settle()
		if how.served != nil {
			defer p.served.remove(how.served)
		}
		defer stopWithScope()
		defer taskCancel()

		if taskCtx.Err() != nil {
			// Stopped before it began.
			t.tag = TagCanceled
			return
		}
		t.tag, t.fail = runBackgroundBody(body, taskFr)
		if t.tag == TagFailed {
			ReportFailure(taskFr, "background task", t.fail.Tag == TagPanicked, t.fail.Msg)
		}
		if how.ended != nil && t.tag != TagCanceled && taskCtx.Err() == nil {
			ended := func(fr *Frame) { how.ended(fr) }
			if tag, fail := runBackgroundBody(ended, taskFr); tag == TagFailed {
				ReportFailure(taskFr, "background task", fail.Tag == TagPanicked, fail.Msg)
			}
		}
	}()
	return true
}

// runBackgroundBody runs body on a copy of fr and classifies how it ended,
// with a block task's classifier (endingOf).
func runBackgroundBody(body func(*Frame), fr *Frame) (tag uint8, fail Failure) {
	defer func() {
		if r := recover(); r != nil {
			tag, fail = endingOf(r)
		}
	}()
	own := *fr
	body(&own)
	return TagCompleted, Failure{}
}

// ReportFailure writes to fr's diagnostic output (WithDiagnosticOutput) that
// what, a noun phrase naming work nobody waits for, failed with msg: a trap, or
// with panicked a fault of the runtime itself. Such
// work has no caller to propagate to, and swallowing the failure silently is
// the one option that is definitely wrong. The text is Nomi-observable, and
// the golden files record it.
//
// It is also std's internal `tasks.report_failure`, for a trap std::actors
// and std::timer took as a value and go on after.
func ReportFailure(fr *Frame, what string, panicked bool, msg string) Unit {
	how := "trapped"
	if panicked {
		how = "panicked"
	}
	var ctx context.Context
	if fr != nil {
		ctx = fr.ctx
	}
	fmt.Fprintf(diagnosticOutput(ctx), "nomi: %s %s: %s\n", what, how, msg)
	return Unit{}
}

type diagnosticOutputKey struct{}

// WithDiagnosticOutput answers ctx carrying w as the writer the runtime's own
// diagnostics go to (ReportFailure) for every frame built over it. A program
// run by a host that captures its error stream (a test, a recorder) passes
// that stream; without it they go to os.Stderr.
func WithDiagnosticOutput(ctx context.Context, w io.Writer) context.Context {
	return context.WithValue(ctx, diagnosticOutputKey{}, w)
}

// diagnosticOutput is the writer WithDiagnosticOutput put on ctx, or
// os.Stderr.
func diagnosticOutput(ctx context.Context) io.Writer {
	if ctx != nil {
		if w, ok := ctx.Value(diagnosticOutputKey{}).(io.Writer); ok && w != nil {
			return w
		}
	}
	return os.Stderr
}

// DrainProgram shuts the program's scope down, in two phases. First its
// ordinary tasks get up to shutdownWait to finish what they are doing, and
// are then canceled and given unwindBudget to unwind (drainOrdinary). Then
// its actors close one at a time, the one started last first, each awaited
// before the next, within shutdownWait (closeActors). Streams close when the
// drain starts (served.go).
//
// The actors go after the ordinary tasks, so a task's last call to an actor
// is answered, and an actor's `on_stop` function finds what it calls still
// open.
//
// A task that did not unwind within unwindBudget is abandoned, and may still
// write after this returns. That is the direct consequence of not waiting for
// it.
//
// Idempotent: a call after the first waits for the first to end, so a main
// that returns while a signal's drain runs does not end the program before
// the shutdown wait is spent.
func DrainProgram() {
	drainProgram(0)
}

// DrainForSignal is DrainProgram started by a shutdown signal whose exit
// status is status (130 for SIGINT, 143 for SIGTERM), which ShutdownStatus
// then answers.
func DrainForSignal(status int) {
	drainProgram(status)
}

// ShutdownStatus is the exit status of the shutdown signal that started the
// drain (DrainForSignal), or 0 when none did. The program's entry exits with
// it, after the drain and boot's cleanup.
func ShutdownStatus() int {
	p := program()
	p.mu.Lock()
	defer p.mu.Unlock()
	return p.signalStatus
}

func drainProgram(status int) {
	p := program()
	p.mu.Lock()
	if p.drained {
		ended := p.drainEnded
		p.mu.Unlock()
		<-ended
		return
	}
	p.drained = true
	p.drainEnded = make(chan struct{})
	p.signalStatus = status
	defer close(p.drainEnded)
	// The drain is a wake source outside the tasks: it closes queues,
	// cancels background tasks and stops their waits, on a goroutine that is
	// no task, so nothing is reported while it runs (package doc,
	// "Deadlock").
	tasks.arm()
	defer tasks.disarm()
	hooks := make([]func(), 0, len(p.drainHooks))
	for _, h := range p.drainHooks {
		hooks = append(hooks, h)
	}
	p.drainHooks = nil
	p.mu.Unlock()

	// What must stop taking new work stops now, so the grace period below
	// is spent on work already accepted, and a task reading a stream does
	// not wait it out.
	for _, h := range hooks {
		h()
	}
	p.served.closeStreams()
	p.drainOrdinary()
	p.closeActors()

	// Stops an actor still running, and a cleanup still waiting.
	p.cancelRoot()
}

// drainOrdinary gives the ordinary tasks, all but those that close with the
// actors, their grace period, then stops them: it cancels what is left and
// waits, up to unwindBudget, for the canceled work to unwind.
//
// The wait after the cancel is what orders shutdown. A canceled task leaves
// at its next safe point and runs its deferred calls on its own goroutine, so
// without it a boot's deferred cleanup, which runs once the drain returns,
// would race the tasks' own cleanup: a store closed while a worker that uses
// it is still unwinding. The spec puts boot's deferred calls after the tasks
// it owns have stopped (§15 *Cleanup and boot failure*). The wait is bounded,
// as the file header says: a task that never reaches a safe point is still
// abandoned.
func (p *programScope) drainOrdinary() {
	p.awaitOrdinary(shutdownWait)
	p.cancel()
	p.awaitOrdinary(unwindBudget)
}

// awaitOrdinary waits for the ordinary tasks to end, for at most d. The
// drain's goroutine is no task, so the wait is recorded nowhere.
func (p *programScope) awaitOrdinary(d time.Duration) {
	waitLatches(nil, wait{timed: true, after: Duration(d), afterWon: 1}, &p.ordinary)
}

// closeActors closes the scope's actors, the one started last first, and
// waits for each to handle what is queued, run its `on_stop` function and end
// before it closes the next (served.go), all within shutdownWait. When it
// runs out, every actor left has its inbox closed and is canceled, and the
// drain waits up to unwindBudget for them to unwind, as it does for ordinary
// tasks.
//
// Each step is one close and one wait for one task's end, so N actors that
// sit idle take N steps in a row where an inbox closed at the drain's start
// took one step for all of them.
func (p *programScope) closeActors() {
	deadline := time.Now().Add(shutdownWait)
	for {
		e := p.served.closeNext()
		if e == nil {
			return
		}
		if !endedBy(e, deadline) {
			break
		}
	}
	rest := p.served.last()
	for _, e := range rest {
		e.close()
		e.task.cancel()
	}
	unwound := time.Now().Add(unwindBudget)
	for _, e := range rest {
		if !endedBy(e, unwound) {
			return
		}
	}
}

// endedBy waits for e's task to end, until deadline, and reports whether it
// did.
func endedBy(e *server, deadline time.Time) bool {
	left := Duration(time.Until(deadline))
	return left > 0 && waitLatches(nil, wait{timed: true, after: left, afterWon: 1}, &e.task.end) == 0
}

// OnDrain registers f to run when the program starts shutting down, before
// the grace period. Something that takes new work from outside, as a
// listening HTTP server does, stops taking it there, so the grace period is
// spent finishing work already accepted, as Go's Server.Shutdown spends its
// timeout. f must not block. When the drain has already started, f runs at
// once. The returned func unregisters f.
func OnDrain(f func()) (unregister func()) {
	unregister, began := onDrain(f)
	if began {
		f()
	}
	return unregister
}

// drainBegun reports whether the program has started shutting down.
func drainBegun() bool {
	p := program()
	p.mu.Lock()
	defer p.mu.Unlock()
	return p.drained
}

// onDrain is OnDrain that, when the drain has already started, neither
// registers f nor runs it, and answers began.
func onDrain(f func()) (unregister func(), began bool) {
	p := program()
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.drained {
		return func() {}, true
	}
	if p.drainHooks == nil {
		p.drainHooks = map[int]func(){}
	}
	id := p.nextHook
	p.nextHook++
	p.drainHooks[id] = f
	return func() {
		p.mu.Lock()
		delete(p.drainHooks, id)
		p.mu.Unlock()
	}, false
}

// ResetProgram drains the program's scope and drops it, so the next program
// in the process starts with a fresh one.
//
// For the test harness, and it is the one thing a package-level scope needs
// to isolate runs. Each test case boots its own app value, so without this
// an actor started in one case's `boot` would still be holding a live
// goroutine while the next case ran. That is a leak in any mode and a hard
// error under testing/synctest, where a bubble reports "main bubble goroutine
// has exited but blocked goroutines remain".
//
// A case in a virtual-time bubble ends through RunBubbled instead, which
// ends the scope inside the bubble and drops it after.
func ResetProgram() {
	endProgram()
	forgetProgram()
}

// RunBubbled runs body as one case in bubble, a virtual-time bubble with the
// shape `Test.Bubble` declares (rt/vclock.RunCase). The bubble's cleanup
// drains the program's scope and releases the signals inside the bubble, so
// the shutdown wait is spent in virtual time, and the scope is dropped once
// the bubble has ended (the file header, "The scope is process-wide").
//
// stop closes when the case's time runs out: internal/vm's case limit
// closes it once it has stopped the case's work, so a bubble whose every
// goroutine the stop reaches ends at once. A bubble still running caseGrace
// later is waiting on something outside the program, a socket or a
// process, which nothing inside the bubble can wake and nothing outside it
// may touch. RunBubbled then answers ErrCaseStillRunning without waiting
// for it, drops the scope, which may hold the bubble's channels, and
// starts no bubble after it: a case after it answers ErrCaseNotRun
// (RunTestCases), since a second bubble beside it could close a channel of
// the first, which Go ends the process for. A nil stop waits as long as the
// bubble takes.
func RunBubbled(bubble func(body func() error, cleanup func()) error, body func() error, stop <-chan struct{}) error {
	if stuckCase.Load() != nil {
		return ErrCaseNotRun
	}
	ended := make(chan error, 1)
	go func() {
		err := bubble(body, endProgram)
		// After the bubble, also one given up on that ends later: a
		// scope made inside a bubble must not outlive it.
		forgetProgram()
		ended <- err
	}()
	var grace <-chan time.Time
	for {
		select {
		case err := <-ended:
			return err
		case <-stop:
			stop, grace = nil, time.After(caseGrace)
		case <-grace:
			stuckCase.Store(&stuckBubble{ended: ended})
			forgetProgram()
			return ErrCaseStillRunning
		}
	}
}

// caseGrace is how long a bubble whose case's time ran out has to end
// before RunBubbled gives up on it. A stopped case's bubble ends within
// milliseconds: its computing stops at its next step, a wait inside the
// bubble ends on the bubble's own clock, and its drain spends virtual time.
var caseGrace = 2 * time.Second

// stuckCase is the bubble RunBubbled gave up on, or nil while it has given
// up on none. Once set, no case starts in the process.
var stuckCase atomic.Pointer[stuckBubble]

// stuckBubble is a bubble RunBubbled gave up on. ended receives its error
// if it ever ends.
type stuckBubble struct {
	ended <-chan error
}

// ErrCaseStillRunning is a case whose bubble had not ended caseGrace after
// its time ran out (RunBubbled): it was waiting outside the program.
var ErrCaseStillRunning = errors.New("the case was still waiting outside the program when its time ran out, and nothing can stop it")

// CaseStillRunning is ErrCaseStillRunning for one case, with where each of
// its tasks was in a call into Go when it was given up on, the latest call
// first: what a machine noted for it (EnterGo).
type CaseStillRunning struct {
	InGo []Site
}

func (e *CaseStillRunning) Error() string { return ErrCaseStillRunning.Error() }

// Is makes a CaseStillRunning one ErrCaseStillRunning.
func (e *CaseStillRunning) Is(target error) bool { return target == ErrCaseStillRunning }

// ErrCaseNotRun is a case that did not start because a case before it in
// the process was still waiting outside the program (RunBubbled).
var ErrCaseNotRun = errors.New("did not run: a case before it was still waiting outside the program when its time ran out, and no other case can start beside it")

// endProgram drains the program's scope and stops catching the signals the
// drain left caught, so one arriving during shutdown was dropped and the
// next program starts with them at their default action (signals.go). The
// scope stays drained: a drain hook registered later runs at once and a
// task started later is canceled.
func endProgram() {
	DrainProgram()
	ReleaseSignals()
}

// forgetProgram drops the program's scope, so the next program starts with a
// fresh one. It touches no channel, so it may run after the bubble the
// scope's channels were made in has ended.
func forgetProgram() {
	programMu.Lock()
	defer programMu.Unlock()
	programInUse = nil
}
