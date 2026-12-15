package rt

import (
	"context"
	"errors"
	"fmt"
	"io"
	"math/rand/v2"
	"os"
	"sync"
	"sync/atomic"
	"time"
)

// Named task groups — `std/supervisors`, the owner for work that has to outlive
// the call that started it.
//
// In four places below the Go-idiomatic choice gives a wrong answer, not just
// a different style.
//
// # The frame is the threading, as it is for `concurrent`
//
// concurrent.go's header is the long version. A supervisor task needs its own
// cancellation context reaching `timer.sleep` inside a plain function called
// from the body, and `*Frame` already carries a `context.Context` into every
// call. So a supervised task body is `func(*Frame)` over a frame
// built from the supervisor's context, which is also — see the deadline note
// below — what detaches it from the spawner's deadline for free.
//
// # Four semantics where the Go-idiomatic choice is wrong
//
//  1. **`max_running:` is required, with no default.** A CPU-count default
//     answers "how much parallelism can this machine use", which is the wrong
//     question: the limit protects a downstream — a connection pool, a rate
//     limit — and a supervisor is reached from call sites all over the program,
//     so an omitted bound would mean unbounded forever rather than unbounded
//     for one call. std declares it a PositiveInt, so zero does not compile: a
//     supervisor that accepts work and never runs it is a deadlock dressed as
//     configuration. The bound counts the supervisor's tasks and not its
//     actors: an actor runs for the whole program, so a slot it held would
//     shrink the bound for good (runInSlot).
//
//  2. **The `shutdown_timeout:` budget is a grace period, not an unwind
//     window.** In-flight work runs to completion; only at expiry is the
//     remainder canceled. Canceled work then gets unwindBudget to reach a
//     safe point and run its deferred calls, and is abandoned after that.
//     Canceling first would be wrong: a sleeping task sees a canceled ctx at
//     its first safe point and unwinds without doing its work, so
//     `shutdown_timeout: 30s` would behave like `0` for exactly the work it
//     was meant to protect, and shutdown would be racy on whether a
//     just-spawned goroutine had reached a safe point. Bounding the wait
//     after the cancel is what keeps the budget a ceiling: a CPU-bound task
//     never reaches a safe point, and a deferred call's wait does not answer
//     the cancel (Unstoppable), so waiting for either could hang shutdown
//     forever. The drain's end, the registry root's cancel, is every
//     supervised task's final stop, so a cleanup still waiting then wakes
//     and its task ends.
//
//  3. **Restart is a disposition and the schedule is a separate `Backoff`.**
//     Whether to restart and how patiently are different questions; folding
//     them would make every caller write a schedule. `Permanent` is what makes
//     a task returning on its own count as a failure, and there is
//     deliberately no `permanent: Bool` beside `restart:`. Backoff is
//     mandatory and jittered: a worker against a downed database retrying
//     instantly burns every attempt in milliseconds and gives up exactly when
//     waiting was right, and without jitter a supervisor restarting many
//     identical tasks rebuilds the thundering herd.
//
//  4. **Every failure is reported, not just the give-up.** Failing the same way
//     four times is a different problem from failing four different ways, and
//     only the full sequence separates them; frequency is not reconstructible
//     from terminal events. Reports go to stderr.
//
// # One structural absence, which is not a simplification
//
// There is no supervision tree. Supervisors are a flat set. A Nomi task is a
// closure spawned imperatively rather than a declared child spec, so nothing
// records what a subtree contained and a parent that wanted to restart one
// could not. `boot()` is the language's only child spec and the process is the
// unit of restart — which is exactly why per-task restart is expressible here
// and group-level restart is not. The drain below is therefore one concurrent
// pass over the ordinary tasks rather than a recursion, and then one pass
// over every supervisor's actors, in reverse order of start (served.go). With
// no tree, "draining together" is every supervisor, so the order of start
// is the program's.
//
// # The registry is process-wide
//
// A package-level registry serves one program per process. The one caller that
// needs per-run isolation is the test harness, and it takes it explicitly:
// `ResetSupervisors` drains and clears, and `runTest` calls it after every case.
//
// A case in a virtual-time bubble (RunBubbled) drains inside the bubble, so a
// drain budget is spent in virtual time, and the registry stays drained until
// the bubble has ended: a task the drain woke that registers a drain hook,
// makes a supervisor or subscribes to signals afterward has it end at once,
// on its own goroutine, inside its own bubble. The registry is dropped only
// once nothing the case started can run again. Clearing it inside the bubble
// would let such a task register into the next case's registry, whose drain
// would then close a channel another bubble made, which Go ends the process
// for. For the same reason a bubble that has not ended once its case's time
// ran out, which is waiting outside the program, is given up on, and no case
// starts in the process after it (RunBubbled).
//
// # Signal handling is not here, and that is a rule rather than a gap
//
// `RunOptions.HandleSignals` is set only by the CLI: a library must not install
// a process-wide handler. The same rule governs `GiveUp.Exit`, which records a
// fatal and lets the program's own exit path read it (SupervisorFatal) rather
// than calling os.Exit from a background goroutine.

// settleCheckInterval is how often a draining permanent supervisor asks whether
// all its work waits. Only ever runs on the shutdown path, and only until
// the group settles or its budget expires.
const settleCheckInterval = 2 * time.Millisecond

// unwindBudget is how long a drain waits, after canceling a supervisor's
// remaining work, for that work to unwind: to reach a safe point and run its
// deferred calls. A task asleep or waiting on a queue unwinds at once; the
// budget bounds a task that never reaches a safe point and a deferred call
// that waits, which is abandoned when it runs out, its wait ended by the
// drain's end.
const unwindBudget = time.Second

// DefaultShutdownTimeout mirrors the declared default on `Supervisor.new` in
// std/supervisors.nomi, which is where a caller meets it. Long enough for an
// in-flight request or write to land, short enough that one wedged worker does
// not hold up a container restart.
//
// Exported for the same reason BackoffDefaultMaxRestarts is: it is the second
// encoding of a Nomi declaration's default, and the guard that holds the two
// equal has to be able to name it.
const DefaultShutdownTimeout Duration = Duration(5 * time.Second)

// supervisor is the state behind a Supervisor value.
//
// Every field is fixed at construction. The primitives — the idle latch, the
// semaphore, the context — are individually goroutine-safe and drive
// themselves, so the struct needs no mutex.
type supervisor struct {
	// ctx is canceled when the supervisor drains. Derived from the registry
	// root, so canceling the root reaches every one of them.
	ctx    context.Context
	cancel context.CancelFunc

	// reg is the registry this supervisor belongs to, so a `GiveUp.Exit` can
	// record the program-level failure it implies.
	reg *supervisorRegistry

	// ordinary counts the enrolled tasks that serve no actor's inbox
	// (server.servesActor): what `Supervisor.flush` waits for, what the
	// drain gives a grace period and then cancels, and what takes a
	// `max_running` slot (runInSlot). An actor's task, an agent's among
	// them, runs until its inbox closes, and that closes with every
	// supervisor's actors (served.go), so none of the three counts it.
	//
	// The spawning goroutine adds before the worker starts, so a flush
	// that begins after the spawn returned always sees the task. Adding
	// inside the goroutine would leave a window where the supervisor looks
	// done and a flush silently misses work. It is open while the count is
	// 0, so a flush of a supervisor with no ordinary task returns at once.
	ordinary latch

	// unfinished counts enrolled tasks that have not finished for good:
	// added with idle, and taken away once the task's last attempt has let
	// its `max_running` slot go, before its ended function runs
	// (supervisorEnroll). So an ended function that tells another task a
	// slot is free is told after this count has dropped
	// (SupervisorUnfinished).
	unfinished atomic.Int64

	// sem is the `max_running` semaphore, one slot per permitted concurrent
	// ordinary task, held by a worker for the duration of its body. A wait object
	// (wait.go) rather than a worker pool: a worker waiting for a slot waits
	// on a channel of its own goroutine, which is precisely what
	// testing/synctest counts as durably blocked — the property that makes
	// the whole surface testable under a virtual clock.
	sem *semaphore

	shutdownTimeout Duration
	maxRunning      int64

	restart Restart
	backoff Backoff
	giveUp  GiveUp

	// diag is where a failure report goes: the diagnostic output of the frame
	// that created the supervisor (WithDiagnosticOutput).
	diag io.Writer
}

// Supervisor is Nomi's `std/supervisors.Supervisor`.
//
// A one-field struct over an unexported pointer, which is `Task[T]`'s
// arrangement and is chosen for its two reasons: the field
// stays unreachable from outside rt, and the value is copyable, so
// `rt.Supervisor` is the Go type a `stdHostSpecs` row names without every
// position — a struct field, a parameter, a `Config{}` literal slot — having to
// spell a pointer.
type Supervisor struct {
	s *supervisor
}

// OpaqueText makes a Supervisor an Opaque value, so the VM can render one held
// in an erased position.
func (Supervisor) OpaqueText() string { return "Supervisor" }

// supervisorRegistry holds every supervisor the program created, plus the root
// context they all descend from.
type supervisorRegistry struct {
	mu sync.Mutex

	root       context.Context
	cancelRoot context.CancelFunc

	groups []*supervisor

	// drained guards against a second drain pass: the program drains after the
	// entry function returns, and a signal handler may have started one.
	// drainEnded closes when the first pass ends, and a later DrainSupervisors
	// waits for it. signalStatus is the exit status of the SIGINT or SIGTERM
	// that started the drain (DrainForSignal), 0 when none did.
	drained      bool
	drainEnded   chan struct{}
	signalStatus int

	// drainHooks run when the drain starts, before any grace period
	// (OnDrain). Keyed so a hook can unregister itself.
	drainHooks map[int]func()
	nextHook   int

	// served is the tasks every supervisor serves a queue with: their
	// streams close when the drain starts, and their actors after every
	// supervisor's other tasks have ended (served.go).
	served servers

	// fatal is set when a supervisor with `on_give_up: GiveUp.Exit` gave up.
	// The program has to fail, but the failure happens on a background
	// goroutine with no caller to return it to, so it is recorded and the
	// program's own exit path surfaces it.
	fatal error
}

var (
	supervisorMu  sync.Mutex
	supervisorReg *supervisorRegistry
)

// supervisors returns the process registry, creating it on first use.
func supervisors() *supervisorRegistry {
	supervisorMu.Lock()
	defer supervisorMu.Unlock()
	if supervisorReg == nil {
		ctx, cancel := context.WithCancel(context.Background())
		supervisorReg = &supervisorRegistry{root: ctx, cancelRoot: cancel, served: servers{fed: true}}
	}
	return supervisorReg
}

// SupervisorNewExact is `std/supervisors`' module-private `new_exact`: build a
// supervisor with every policy stated.
//
// # Why the public `Supervisor.new` is a Nomi body over this
//
// `Supervisor.new` carries four trailing defaults, and internal/irbuild refuses a
// `host fn` with a trailing default outright — with a reason that is about
// which side owns the value, not about difficulty: an extern carries no
// defaults, so a declared default is documentation of whatever the Go
// implementation does with a short argument list, and a builder filling from
// the declaration would agree with a second encoding by luck. The precedent for the fix is `calendar.NaiveDateTime.new`: a `pub fn`
// with a Nomi body carrying the defaults, over a module-private `host fn` of
// full arity carrying none. So there is one owner for `shutdown_timeout:
// Duration = Duration.seconds(5)` and every caller reaches it.
//
// # Creatable only during `boot`, and the requirement is temporal
//
// `fr.inBoot` rather than a lexical check on the enclosing function's name. A
// name check would reject a server type creating its own supervisor in a
// constructor `boot` calls, which would cost a second app-struct field per
// server and make `Restart.Permanent` unusable, since one shared supervisor
// cannot be permanent for some of its work and not the rest. The rule is that
// supervisors are created while boot runs, not that the call is written inside
// it — and a frame flag propagated
// caller-to-callee is exactly that, because every call passes the frame down.
//
// analysis/boot_scope.go enforces the same rule statically through the in-file
// call graph. This is the backstop for the cross-module case its graph does not
// reach.
func SupervisorNewExact(
	fr *Frame,
	maxRunningArg Int,
	shutdownTimeout Duration,
	restart Restart,
	backoff Backoff,
	onGiveUp GiveUp,
) Supervisor {
	if shutdownTimeout < 0 {
		// A negative budget has already passed, as a negative duration has
		// for Context.with_timeout, timer.sleep and Task.within: no grace
		// period.
		shutdownTimeout = 0
	}
	if fr == nil || !fr.inBoot {
		Trap("a supervisor here would be a new one every time this runs, and each " +
			"is kept for the life of the program with a `max_running` of its " +
			"own — so the bound would be per call rather than per downstream. " +
			"Create it while `boot` builds the app value: in boot, or in " +
			"something boot calls")
	}

	// max_running is a PositiveInt of any size; past int64 it saturates,
	// which no program reaches either. The semaphore's slots hold nothing,
	// so a channel of any capacity costs none.
	maxRunning := maxRunningArg.Saturated()

	reg := supervisors()
	reg.mu.Lock()
	defer reg.mu.Unlock()

	ctx, cancel := context.WithCancel(reg.root)
	g := &supervisor{
		ctx:             ctx,
		cancel:          cancel,
		reg:             reg,
		sem:             newSemaphore(maxRunning),
		shutdownTimeout: shutdownTimeout,
		maxRunning:      maxRunning,
		restart:         restart,
		backoff:         backoffOrDefault(backoff),
		giveUp:          onGiveUp,
		diag:            diagnosticOutput(fr.ctx),
	}
	reg.groups = append(reg.groups, g)
	return Supervisor{s: g}
}

// SupervisorSpawn is std's internal `Supervisor.start(supervisor, body)`,
// `Owner.spawn` for a supervisor: put work under a supervisor and return
// immediately.
//
// The task is enrolled when this returns, not finished, so a spawn past
// `max_running` never blocks the caller — it parks its own worker goroutine on
// the semaphore instead.
//
// It hands back a `Task[Unit]` like `Task.spawn` does but imposes no await
// obligation, because the supervisor drains it. The handle is an extra way to
// observe or cancel one task, not an obligation to.
//
// The body's frame is built over the supervisor's context, not the spawner's.
// Supervised work outlives the call that started it, and the ceiling that call
// was under is not its ceiling. A handler bounding itself is the ordinary
// shape for request work, and inheriting its deadline would kill the
// background task it had just spawned while `Supervisor.flush` reported
// success.
//
// The Go-context half needs nothing: the task's `ctx` descends from the
// supervisor's, which descends from the registry root, so the spawner's
// deadline is not on that chain at all.
//
// The published Context value also loses its deadline while retaining values.
// Other scoped fields inherit the spawn site's immutable snapshot unchanged.
//
// Structural cancellation is untouched: shutdown and `Task.cancel` still reach
// the task.
//
// site is the spawn, which names the task in a deadlock's report.
func SupervisorSpawn(fr *Frame, site Site, sup Supervisor, body func(*Frame) Unit) Task[Unit] {
	return supervisorEnroll(fr, site, sup, body, nil, nil)
}

// SupervisorSpawnWithEnd is std's internal `Supervisor.spawn_with_end(
// supervisor, body, ended)`: SupervisorSpawn, and ended run once in the
// task when it has ended for good (supervisorEnroll). std::jobs starts each
// run with it, whose ended tells the claimer a slot is free. The restart
// policy stays here; ended learns only that the task will not run again.
func SupervisorSpawnWithEnd(fr *Frame, site Site, sup Supervisor, body, ended func(*Frame) Unit) Task[Unit] {
	return supervisorEnroll(fr, site, sup, body, ended, nil)
}

// SupervisorServe is std's internal `Supervisor.start_serving?(supervisor,
// inbox, body, ended)`, under std::tasks' `Owner.serve` for a Supervisor:
// SupervisorSpawnWithEnd for a task that reads inbox until it closes. The
// drain closes inbox (served.go): a stream's when it starts, and an actor's
// after every supervisor's other tasks have ended, the actor started last
// first. An actor's task is no ordinary task of its supervisor: it takes no
// `max_running` slot, the supervisor's grace period does not wait for it
// and its cancel does not stop it. It answers false, starting nothing, once the drain has begun to
// close the actors, and std then runs ended itself. An actor shuts its inbox
// in ended, so the calls queued for an actor its supervisor gave up on
// answer `Stopped`.
//
// of is the actor the task belongs to, for `Owner.serve` on
// `Actor.owner(actor)`, an actor of sup; a zero Closer for one of the
// supervisor's own. The drain closes such a helper just before that actor,
// and starts one while the actors close as long as that actor is open; the
// helper ends with the actor's run (served.go).
func SupervisorServe(fr *Frame, site Site, sup Supervisor, of, inbox Closer, body, ended func(*Frame) Unit) bool {
	if sup.s == nil {
		Trap("Supervisor.start_serving?: supervisor has no runtime state")
	}
	return sup.s.reg.served.start(inbox.q, inbox.actor, of.server(), func(e *server) bool {
		supervisorEnroll(fr, site, sup, body, ended, e)
		return true
	})
}

// supervisorEnroll is the shared half of `start`, `spawn_with_end` and
// `start_serving?`: one task, enrolled and running under the supervisor's
// policy. served is the task's entry when it serves a queue
// (SupervisorServe), which it fills and which the task removes when it ends
// for good, and nil otherwise.
//
// ended, when not nil, runs once the task has ended for good: its body
// returned and the policy does not restart it, or it failed and the
// supervisor gave up on it. A task canceled, by a drain or `Task.cancel`,
// whether while it ran, while it waited out a backoff or before it had a
// slot, does not run it: the drain closed what the task served before it
// canceled the task (served.go). It runs in the task, after the last
// attempt's body has unwound and its `max_running` slot is let go, and
// before the task counts as ended, so a flush and a drain wait for it and a
// task awaiting the handle sees what it did. Between restarts nothing runs:
// a restarted task keeps what its body served. A trap in ended is reported
// on the supervisor's diagnostic output and goes no further.
func supervisorEnroll(fr *Frame, site Site, sup Supervisor, body, ended func(*Frame) Unit, served *server) Task[Unit] {
	g := sup.s
	if g == nil {
		// Not reachable from lowered Nomi: a Supervisor value exists only
		// because SupervisorNewExact made one. A Trap rather than a nil
		// dereference so a producer defect names itself.
		Trap("Supervisor.start: supervisor has no runtime state")
	}
	// Per-task cancellable context whose lifetime is the supervisor's, so
	// `Task.cancel` stops this task alone while a drain (or a signal reaching
	// the registry root) still stops all of them.
	//
	// Its values are the spawning frame's: what the machine put on every
	// frame's context (its locale data, phrase tables, streams, files and
	// input). The supervisor's context, made in boot from the process
	// registry, carries none of them, and a task that read its values found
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
	taskCtx = withFinalStop(taskCtx, g.reg.root)
	// An actor's task is not stopped with its supervisor's other work: the
	// drain stops it once its time is up (closeActors), or with the root.
	actor := served.servesActor()
	stopsWith := g.ctx
	if actor {
		stopsWith = g.reg.root
	}
	stopWithSupervisor := context.AfterFunc(stopsWith, taskCancel)
	t := newTaskState[Unit](taskCancel)
	// Recorded by the spawner, which runs, as a block's task is
	// (spawnScopeTask).
	rec := newTask(fr, site, g)
	t.rec = rec
	if served != nil {
		served.task, served.cancel, served.group = &t.taskEnd, taskCancel, g
	}

	// Enroll before returning. See supervisor.ordinary.
	if !actor {
		g.ordinary.add(1)
	}
	g.unfinished.Add(1)

	// The frame each attempt's body runs on.
	base := &Frame{ctx: taskCtx, inTask: true, stop: stopFlag(taskCtx), task: rec}
	if fr != nil {
		base.forcing = fr.forcing
		base.app = fr.app
		base.booted = fr.booted
		base.capture = fr.capture
		base.files = fr.files
		base.processes = fr.processes
		base.network = fr.network
	}
	// The task keeps the spawner's fields and its context's values, and not
	// its deadline. With no deadline to drop the fields are the spawner's
	// own value, so a function value made there runs in the task as made.
	if active := base.app.activeContext(); active.node != nil {
		if detached := ContextWithoutDeadline(active); detached.node != active.node {
			base.app = base.app.withContext(&detached)
		}
	}

	taskBegan()
	go func() {
		// Outermost, after every wake the task's end makes: its awaiters
		// and its supervisor's flush (spawnScopeTask's order).
		defer tasks.remove(rec)
		if !actor {
			defer g.ordinary.add(-1)
		}
		defer taskEnded()
		defer t.settle()
		if served != nil {
			defer g.reg.served.remove(served)
		}
		defer stopWithSupervisor()
		defer taskCancel()

		func() {
			defer g.unfinished.Add(-1)
			g.runInSlot(t, body, base, site, rec, served)
		}()
		if ended != nil && t.tag != TagCanceled && taskCtx.Err() == nil {
			g.runEnded(ended, base)
		}
	}()

	return Task[Unit]{t: t}
}

// runInSlot runs a task's body under the restart policy. An ordinary task
// (supervisor.ordinary) runs it while it holds one of the supervisor's
// `max_running` slots, its restarts included, and then lets the slot go.
// An actor's task, an agent's among them, takes no slot: `max_running`
// limits the supervisor's tasks, and an actor runs until the drain closes
// its inbox, so a slot it held would be gone from the tasks for the whole
// run, and a one-slot supervisor holding an agent would run none. A task
// `Owner.spawn` starts on `Actor.owner` is ordinary and takes a slot, as a
// stream's producer does. served is the task's entry when it serves a
// queue.
func (g *supervisor) runInSlot(t *task[Unit], body func(*Frame) Unit, base *Frame, site Site, rec *taskRec, served *server) {
	if served.servesActor() {
		// What acquire answers for a stopped context: a task whose
		// supervisors have all stopped never runs.
		if base.ctx.Err() != nil {
			t.tag = TagCanceled
			return
		}
		g.runWithRestarts(t, body, base, served)
		return
	}

	// Wait for a slot. A task queued behind `max_running` that is still
	// waiting when the supervisor drains never runs at all, which is the
	// right answer: the alternative is starting work during shutdown that
	// shutdown is about to abandon.
	if !g.sem.acquire(base, wait{kind: waitSlot, site: site, ctx: base.ctx}) {
		t.tag = TagCanceled
		return
	}
	defer g.sem.release()

	// An ordinary task counts toward the supervisor having settled
	// (taskRegistry.settled) while its body runs. An actor's task is no work
	// the grace period waits for, so it never does.
	tasks.inBody(rec, true)
	defer tasks.inBody(rec, false)

	g.runWithRestarts(t, body, base, served)
}

// runEnded runs a task's ended function (supervisorEnroll) on a copy of
// base, as an attempt runs, and reports a trap in it as a failure of the
// task is reported, with no restart.
func (g *supervisor) runEnded(ended func(*Frame) Unit, base *Frame) {
	endFrame := *base
	if outcome, failure := runSupervisedBody(ended, &endFrame); outcome == supervisedFailed {
		fmt.Fprintf(g.diag, "nomi: background task %s after it ended: %s\n", failureKindName(failure), failure.Msg)
	}
}

// runWithRestarts runs a task body and, when it fails, applies the supervisor's
// restart policy until the policy gives up.
//
// The loop is the whole of restart: re-invoking the closure is all "restart"
// means here, because the closure is the only description of the work that
// exists. There is nothing else to rebuild — and that is also why restart
// rebuilds whatever state the closure sets up.
//
// Only a failure re-enters the loop. A task that returned normally is done, and
// a canceled one is being shut down; restarting either would fight the thing
// that stopped it. So is a task whose queue the drain closed (served): it
// is not restarted, whatever its policy, and its return is no failure.
//
// Every restart runs on a copy of base, with the spawn site's fields and
// detached Context, so it reads the same configuration as the first
// attempt.
//
// It returns only when the task will not run again, and the tag it leaves
// on t says why: Completed, Failed when the policy gave up, Canceled. That
// return is the one place a task is known to have ended for good, which
// supervisorEnroll's ended reads.
func (g *supervisor) runWithRestarts(t *task[Unit], body func(*Frame) Unit, base *Frame, served *server) {
	taskCtx := base.ctx
	// attempt counts failures across the task's whole life and is what
	// `max_restarts` refers to.
	//
	// backoffStep is tracked separately because a healthy run resets the delay
	// without forgiving the count: a worker that fails once a month should not
	// inherit last month's backoff, but it should still eventually be declared
	// dead rather than retried forever.
	attempt := int64(0)
	backoffStep := 0
	// When this run of trouble started. A healthy run resets it, so the elapsed
	// budget covers one bout rather than the process lifetime.
	var troubleStarted time.Time

	for {
		runStart := time.Now()
		taskFrame := *base
		outcome, failure := runSupervisedBody(body, &taskFrame)
		ranFor := Duration(time.Since(runStart))
		if served != nil {
			// The helpers this run started end with it (served.go).
			g.reg.served.endRun(served)
		}

		switch outcome {
		case supervisedCanceled:
			// Canceled is not "returned on its own", so a permanent task
			// stopped by a drain or by `Task.cancel` is not a failure. That is
			// what keeps shutdown clean.
			t.tag = TagCanceled
			return
		case supervisedReturned:
			if restartsOnReturn(g.restart) && taskCtx.Err() == nil && !served.closedByOwner() {
				// A permanent task returning is the failure the disposition
				// exists to name — nothing else can tell it apart from a
				// one-shot task finishing, so without it a worker whose loop
				// exits early disappears in silence.
				//
				// The context check is load-bearing and the return value alone
				// cannot replace it. A canceled body does not reliably
				// propagate: the idiomatic `fn serve() -> Unit { _f =
				// Iter.loop(...); Unit }` swallows the unwind into a discarded
				// binding and returns Unit, so the task looks like it finished
				// on its own. Asking the context asks the runtime what
				// happened rather than the body, and only the runtime cannot
				// be written around.
				//
				// Synthesized as an ordinary Errored failure so it reports and
				// restarts through exactly the same path as any other, rather
				// than needing a fourth outcome.
				failure = Errored("permanent task returned on its own; work under this supervisor is expected to run until it is stopped")
				break
			}
			t.tag = TagCompleted
			return
		}

		attempt++

		// A run that outlasted the delay ceiling counts as recovered: the next
		// failure starts over with a full count, clock and delay. Without this
		// a worker failing once a month would exhaust its restarts after ten
		// months and stay dead — the budgets are for a run of trouble, not for
		// the lifetime of the process.
		if ranFor > Duration(backoffCap) {
			backoffStep = 0
			attempt = 1
			troubleStarted = time.Time{}
		}
		if troubleStarted.IsZero() {
			troubleStarted = time.Now()
		}

		delay, again := g.decideRestart(attempt, backoffStep, time.Since(troubleStarted))
		again = again && !served.closedByOwner()

		// Report before acting, and report every failure rather than only the
		// give-up. See the file header, item 4.
		reportTaskFailure(g.diag, failure, attempt, delay, again)

		if !again {
			// Give-up. Record the failure on the handle so anyone holding it
			// sees what happened, then apply the supervisor's consequence.
			t.tag = TagFailed
			t.fail = failure
			if g.giveUp.Tag == TagExit {
				g.recordFatal(fmt.Errorf("background task %s and its supervisor gave up: %s",
					failureKindName(failure), failure.Msg))
			}
			return
		}
		backoffStep++

		// Wait out the backoff, cancellably. A task waiting for its next
		// attempt when shutdown begins is not restarted, and the delay never
		// consumes the drain budget: restarting work during shutdown is work
		// the shutdown is about to cancel anyway.
		timer := time.NewTimer(time.Duration(delay))
		select {
		case <-timer.C:
		case <-taskCtx.Done():
			if !timer.Stop() {
				select {
				case <-timer.C:
				default:
				}
			}
			t.tag = TagCanceled
			return
		}
	}
}

// supervisedOutcome is how one run of a supervised body ended, before the
// restart policy has been consulted.
type supervisedOutcome uint8

const (
	supervisedReturned supervisedOutcome = iota
	supervisedCanceled
	supervisedFailed
)

// runSupervisedBody runs one attempt and classifies how it ended, with
// a block task's classifier (endingOf).
func runSupervisedBody(body func(*Frame) Unit, fr *Frame) (outcome supervisedOutcome, failure Failure) {
	defer func() {
		if r := recover(); r != nil {
			if tag, fail := endingOf(r); tag == TagCanceled {
				outcome = supervisedCanceled
			} else {
				outcome, failure = supervisedFailed, fail
			}
		}
	}()
	body(fr)
	return supervisedReturned, Failure{}
}

// decideRestart answers the only question the restart loop asks: after this
// failure, do we go again, and after how long?
//
// `attempt` is 1 on the first failure. The second return is false for give up.
//
// A Backoff whose tag is not Exponential can only come from an rt caller
// hand-building one. It gives up rather than guessing a delay: a supervisor
// that stops retrying reports and carries on, where one that retries forever
// is a crash loop.
func (g *supervisor) decideRestart(attempt int64, backoffStep int, sinceFirstFailure time.Duration) (Duration, bool) {
	if !restartsAtAll(g.restart) {
		return 0, false
	}
	if g.backoff.Tag != TagExponential {
		return 0, false
	}
	// Either budget ending it is a give-up. Two stopping conditions rather than
	// one because "how many times" and "for how long" are different questions,
	// and which binds depends on how fast the failures come.
	if attempt > g.backoff.MaxRestarts.Saturated() || Duration(sinceFirstFailure) >= g.backoff.MaxElapsed {
		return 0, false
	}
	return backoffDelay(backoffStep), true
}

// backoffDelay is exponential from a second, doubling each step, leveling off
// at a minute, with jitter applied.
//
// Jitter is not optional. Without it a supervisor restarting fifty identical
// tasks retries them all at the same instant and reproduces the thundering herd
// the backoff exists to damp. This is the equal-jitter shape: half the delay is
// fixed and half is random, so the delay still grows predictably while the herd
// spreads.
//
// step is 0 for the first retry, so the first delay is `backoffFrom` clamped by
// the ceiling.
func backoffDelay(step int) Duration {
	delay := backoffFrom
	for i := 0; i < step && delay < backoffCap; i++ {
		delay *= 2
	}
	if delay > backoffCap {
		delay = backoffCap
	}
	if delay <= 0 {
		return 0
	}
	half := delay / 2
	return Duration(half + time.Duration(rand.Int64N(int64(half)+1)))
}

// failureKindName is `Failure`'s variant name, for a report.
func failureKindName(f Failure) string {
	if f.Tag == TagPanicked {
		return "panicked"
	}
	return "errored"
}

// reportTaskFailure is the runtime's diagnostic path for a failure in
// supervised work.
//
// Nobody is awaiting this work, so there is no caller to propagate to and
// swallowing it silently is the one option that is definitely wrong. `retrying`
// is what separates a report in a series from the last one.
//
// The text is Nomi-observable, including the em dash and the millisecond
// rounding, and the golden files record it.
func reportTaskFailure(w io.Writer, f Failure, attempt int64, retryIn Duration, retrying bool) {
	tail := "giving up"
	if retrying {
		tail = fmt.Sprintf("retrying in %s", time.Duration(retryIn).Round(time.Millisecond))
	}
	fmt.Fprintf(w, "nomi: background task %s (attempt %d): %s — %s\n",
		failureKindName(f), attempt, f.Msg, tail)
}

type diagnosticOutputKey struct{}

// WithDiagnosticOutput answers ctx carrying w as the writer the runtime's own
// diagnostics go to — a supervised task's failure report — for every frame
// built over it. A program run by a host that captures its error stream (a
// test, a recorder) passes that stream; without it they go to os.Stderr.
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

// recordFatal handles `on_give_up: GiveUp.Exit` — the supervisor has decided
// this task will not run again, and that the program should not carry on
// without it.
//
// It fails the program rather than the supervisor. There is no subtree to tear
// down and nothing to escalate to, so the only rung above a supervisor is
// whatever supervises the process: exiting hands off to that, and the restart
// it performs re-runs `boot` and rebuilds the whole supervisor set — far more
// state cleared than a task restart could manage.
//
// It records rather than exits, which is the library rule the file header
// states: only a host that owns the process may end it, so the program's own
// exit path reads SupervisorFatal. The first fatal wins; later ones are
// already-reported failures on a program that is ending.
func (g *supervisor) recordFatal(err error) {
	if g.reg == nil {
		return
	}
	g.reg.mu.Lock()
	defer g.reg.mu.Unlock()
	if g.reg.fatal == nil {
		g.reg.fatal = err
	}
}

// SupervisorFlushBounded is `std/supervisors`' module-private `flush_bounded`:
// block until every ordinary task outstanding under the supervisor has
// finished, or until the bound runs out.
//
// The tasks it waits for are the ones the drain gives a grace period
// (supervisor.ordinary): those `Owner.spawn` and `Task.spawn_each` start,
// a stream's producer, and a task `Owner.spawn` starts on `Actor.owner`,
// which is an ordinary task of the actor's supervisor. An actor's task, an
// agent's among them, and an actor's helper are not waited for: each runs
// until the drain closes its inbox, so a flush of a supervisor that holds
// one would never end.
//
// It does not cancel, and that is the whole distinction from the
// `shutdown_timeout:` budget: shutdown cancels what is left when it expires,
// and this never cancels anything. It waits and reports.
//
// "Outstanding" means enrolled by the time you call: `spawn` enrolls before it
// returns, so work started on an earlier line is always included, and work a
// flushed task spawns is waited for too. Work that arrives afterward is not:
// this is a checkpoint, not a barrier that closes the supervisor.
//
// The bound and the ambient deadline end differently and that asymmetry is
// std's: the bound is the caller asking "did it finish?" and getting an answer
// either way, so it returns `TimedOut`; the frame's context is a ceiling on the
// surrounding work, so exceeding it unwinds.
//
// The public `Supervisor.flush` is the Nomi body over this that supplies
// `bound: Wait = Wait.Forever`. See SupervisorNewExact for why.
func SupervisorFlushBounded(fr *Frame, sup Supervisor, bound Wait) FlushOutcome {
	g := sup.s
	if g == nil {
		Trap("Supervisor.flush: supervisor has no runtime state")
	}

	// A wait object's wait, so a task blocked here counts as waiting for its
	// own supervisor's drain (taskRegistry.settled). Never part of a
	// deadlock's report: a flush always could end (wait.couldWake). A
	// supervisor with no ordinary task is Flushed whatever the bound, a bound
	// of 0 too, since the latch is read before the timer starts.
	w := wait{kind: waitFlush, timed: bound.Tag == TagUpTo, after: bound.UpTo, afterWon: 1}
	if fr != nil {
		w.ctx = fr.ctx
	}
	switch waitLatches(fr, w, &g.ordinary) {
	case 0:
		return FlushOutcome{Tag: TagFlushed}
	case 1:
		// Nothing is canceled: the work carries on, and shutdown's drain is
		// still what eventually bounds it.
		return FlushOutcome{Tag: TagTimedOut}
	}
	raiseCanceled(fr)
	panic("unreachable")
}

// SupervisorUnfinished is `std/supervisors`' module-private `unfinished`:
// how many of the supervisor's tasks have started and not finished for
// good, those running, those waiting for a `max_running` slot and those
// waiting out a backoff before a restart. A task leaves the count before
// its ended function runs (SupervisorSpawnWithEnd), so a task told by
// that function that a slot is free reads a count without it. std::jobs'
// claimer reads it to know how many of its runs are still going, which a
// restart of the claimer does not forget.
func SupervisorUnfinished(sup Supervisor) int64 {
	g := sup.s
	if g == nil {
		Trap("Supervisor.unfinished: supervisor has no runtime state")
	}
	return g.unfinished.Load()
}

// DrainSupervisors shuts every supervisor down, in two phases. First each
// one's ordinary tasks get up to its own budget to finish what they are
// doing, and are then canceled and given unwindBudget to unwind
// (drainOnce). Then the actors of every supervisor close one at a time, the
// one started last first, each awaited before the next, within the longest
// budget among their supervisors (closeActors). Streams close when the
// drain starts (served.go).
//
// The ordinary tasks drain concurrently, so a 30-second budget and a
// 200-millisecond one do not queue behind each other: the first phase takes
// as long as the longest single budget, plus the unwind, not their sum.
// That is what the flat set buys. The actors go after it, so an ordinary
// task's last call to an actor is answered, and an actor's `stopped`
// function finds what it calls still open.
//
// A task that did not unwind within unwindBudget is abandoned, and may still
// write after this returns. That is the direct consequence of not waiting for
// it, and it is the cost of item 2 in the file header rather than a bug.
//
// Idempotent: a call after the first waits for the first to end, so a main
// that returns while a signal's drain runs does not end the program before
// the supervisors' budgets are spent.
func DrainSupervisors() {
	drainSupervisors(0)
}

// DrainForSignal is DrainSupervisors started by a shutdown signal whose exit
// status is status (130 for SIGINT, 143 for SIGTERM), which ShutdownStatus
// then answers.
func DrainForSignal(status int) {
	drainSupervisors(status)
}

// ShutdownStatus is the exit status of the shutdown signal that started the
// drain (DrainForSignal), or 0 when none did. The program's entry exits with
// it, after the drain and boot's cleanup.
func ShutdownStatus() int {
	reg := supervisors()
	reg.mu.Lock()
	defer reg.mu.Unlock()
	return reg.signalStatus
}

func drainSupervisors(status int) {
	reg := supervisors()
	reg.mu.Lock()
	if reg.drained {
		ended := reg.drainEnded
		reg.mu.Unlock()
		<-ended
		return
	}
	reg.drained = true
	reg.drainEnded = make(chan struct{})
	reg.signalStatus = status
	defer close(reg.drainEnded)
	// The drain is a wake source outside the tasks: it closes queues,
	// cancels supervised tasks and stops their waits, on goroutines of its
	// own, so nothing is reported while it runs (package doc, "Deadlock").
	tasks.arm()
	defer tasks.disarm()
	groups := make([]*supervisor, len(reg.groups))
	copy(groups, reg.groups)
	cancelRoot := reg.cancelRoot
	hooks := make([]func(), 0, len(reg.drainHooks))
	for _, h := range reg.drainHooks {
		hooks = append(hooks, h)
	}
	reg.drainHooks = nil
	reg.mu.Unlock()

	// What must stop taking new work stops now, so each grace period below
	// is spent on work already accepted, and a task reading a stream does
	// not wait out its grace period for it.
	for _, h := range hooks {
		h()
	}
	reg.served.closeStreams()

	var wg sync.WaitGroup
	for _, g := range groups {
		wg.Add(1)
		go func(g *supervisor) {
			defer wg.Done()
			g.drainOnce()
		}(g)
	}
	wg.Wait()

	reg.closeActors()

	// Release the root last. Its only remaining job was to parent the
	// supervisor contexts, which are all canceled by this point, and to stop
	// an actor still running.
	cancelRoot()
}

// closeActors closes the actors every supervisor serves, the one started
// last first, and waits for each to handle what is queued, run its
// `stopped` function and end before it closes the next (served.go). The
// whole phase has the longest shutdown budget among the actors'
// supervisors. When it runs out, every actor left has its inbox closed and
// is canceled, and the drain waits up to unwindBudget for them to unwind,
// as it does for ordinary tasks.
//
// Each step is one close and one wait for one task's end, so N actors that
// sit idle take N steps in a row where an inbox closed at the drain's start
// took one step for all of them.
func (reg *supervisorRegistry) closeActors() {
	var bound Duration
	for _, e := range reg.served.actors() {
		bound = max(bound, e.group.shutdownTimeout)
	}
	deadline := time.Now().Add(time.Duration(bound))
	for {
		e := reg.served.closeNext()
		if e == nil {
			return
		}
		left := Duration(time.Until(deadline))
		if left > 0 && waitLatches(nil, wait{timed: true, after: left, afterWon: 1}, &e.task.end) == 0 {
			continue
		}
		break
	}
	rest := reg.served.actors()
	for _, e := range rest {
		e.closeQueue()
		e.cancel()
	}
	unwound := time.Now().Add(unwindBudget)
	for _, e := range rest {
		left := Duration(time.Until(unwound))
		if left <= 0 || waitLatches(nil, wait{timed: true, after: left, afterWon: 1}, &e.task.end) != 0 {
			return
		}
	}
}

// OnDrain registers f to run when the program starts draining its
// supervisors, before any supervisor's grace period. Something that takes
// new work from outside, as a listening HTTP server does, stops taking it
// there, so the grace period is spent finishing work already accepted, as
// Go's Server.Shutdown spends its timeout. f must not block. When the drain
// has already started, f runs at once. The returned func unregisters f.
func OnDrain(f func()) (unregister func()) {
	unregister, began := onDrain(f)
	if began {
		f()
	}
	return unregister
}

// drainBegun reports whether the program has started draining its
// supervisors.
func drainBegun() bool {
	reg := supervisors()
	reg.mu.Lock()
	defer reg.mu.Unlock()
	return reg.drained
}

// onDrain is OnDrain that, when the drain has already started, neither
// registers f nor runs it, and answers began.
func onDrain(f func()) (unregister func(), began bool) {
	reg := supervisors()
	reg.mu.Lock()
	defer reg.mu.Unlock()
	if reg.drained {
		return func() {}, true
	}
	if reg.drainHooks == nil {
		reg.drainHooks = map[int]func(){}
	}
	id := reg.nextHook
	reg.nextHook++
	reg.drainHooks[id] = f
	return func() {
		reg.mu.Lock()
		delete(reg.drainHooks, id)
		reg.mu.Unlock()
	}, false
}

// drainOnce gives one supervisor's ordinary tasks, those that serve no
// actor's inbox, their grace period, then stops them: it cancels what is
// left and waits, up to unwindBudget, for the canceled work to unwind. Its
// actors close later, with every supervisor's (closeActors).
//
// The wait after the cancel is what orders shutdown. A canceled task leaves
// at its next safe point and runs its deferred calls on its own goroutine, so
// without it a boot's deferred cleanup, which runs once the drain returns,
// would race the tasks' own cleanup: a store closed while a worker that uses
// it is still unwinding. The spec puts boot's deferred calls after the tasks
// it owns have stopped (§15 *Cleanup and boot failure*). The wait is bounded
// for item 2's reason in the file header: a task that never reaches a safe
// point is still abandoned.
func (g *supervisor) drainOnce() {
	g.grace()
	// Cancel on every path out, including the one where it went idle on its
	// own: the context is a child of the registry root and would otherwise stay
	// registered on it.
	g.cancel()
	g.awaitOrdinary(Duration(unwindBudget))
}

// awaitOrdinary waits for g's ordinary tasks to end, for at most d, and
// reports whether they did. The drain's goroutines are no tasks, so the
// wait is recorded nowhere.
func (g *supervisor) awaitOrdinary(d Duration) bool {
	return waitLatches(nil, wait{timed: true, after: d, afterWon: 1}, &g.ordinary) == 0
}

// grace waits for g's ordinary tasks to finish, for at most its shutdown
// budget.
func (g *supervisor) grace() {
	if g.shutdownTimeout <= 0 {
		// A zero budget is a legitimate choice: cancel now, with no grace
		// period.
		return
	}

	// A permanent supervisor's work is declared never to finish, so it may
	// never go idle and the budget would be spent in full on every clean
	// shutdown — five seconds to stop a message-loop server that was sitting
	// idle on its inbox.
	//
	// Canceling permanent supervisors first is wrong for the header's item-2
	// reason: the grace period is what lets work spawned just before shutdown
	// run at all. So instead of shortening the wait, end it when there is
	// nothing left to wait for: every task of the supervisor that runs its
	// body waits on a wait object (taskRegistry.settled). A task sleeping on
	// a timer does not and still gets its full budget, because work is
	// genuinely still coming.
	//
	// Scoped to permanent supervisors deliberately. Everywhere else the budget
	// already terminates on its own, so there is nothing to fix and no reason
	// to take on the one case this cannot see: a waiting task that another
	// supervisor would have woken.
	permanent := restartsOnReturn(g.restart)
	deadline := time.Now().Add(time.Duration(g.shutdownTimeout))
	for {
		left := Duration(time.Until(deadline))
		if left <= 0 {
			// Budget spent: drainOnce cancels the stragglers.
			return
		}
		if permanent && left > Duration(settleCheckInterval) {
			left = Duration(settleCheckInterval)
		}
		if g.awaitOrdinary(left) {
			// Everything finished inside the budget — the good case, and the
			// one that keeps shutdown fast rather than always costing the full
			// grace period.
			return
		}
		if permanent && tasks.settled(g) {
			return
		}
	}
}

// ResetSupervisors drains every supervisor and clears the registry, so the next
// one created starts from a fresh root context.
//
// For the test harness, and it is the one thing a package-level registry needs
// to isolate runs. Each test case boots its
// own app value, so without this a supervisor built in one case's `boot` would
// still be holding live goroutines while the next case ran. That is a leak in
// any mode and a hard error under testing/synctest, where a bubble reports
// "main bubble goroutine has exited but blocked goroutines remain".
//
// A case in a virtual-time bubble ends through RunBubbled instead, which
// ends the supervisors inside the bubble and drops the registry after it.
func ResetSupervisors() {
	endSupervisors()
	forgetSupervisors()
}

// RunBubbled runs body as one case in bubble, a virtual-time bubble with the
// shape `Test.Bubble` declares (rt/vclock.RunCase). The bubble's cleanup
// drains the supervisors and releases the signals inside the bubble, so the
// drain budgets are spent in virtual time, and the registry is dropped once
// the bubble has ended (the file header, "The registry is process-wide").
//
// stop closes when the case's time runs out: internal/vm's case limit
// closes it once it has stopped the case's work, so a bubble whose every
// goroutine the stop reaches ends at once. A bubble still running caseGrace
// later is waiting on something outside the program, a socket or a
// process, which nothing inside the bubble can wake and nothing outside it
// may touch. RunBubbled then answers ErrCaseStillRunning without waiting
// for it, drops the registry, which may hold the bubble's channels, and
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
		err := bubble(body, endSupervisors)
		// After the bubble, also one given up on that ends later: a
		// registry made inside a bubble must not outlive it.
		forgetSupervisors()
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
			forgetSupervisors()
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

// endSupervisors drains every supervisor and stops catching the signals the
// drain left caught, so one arriving during shutdown was dropped and the
// next program starts with them at their default action (signals.go). The
// registry stays drained: a drain hook registered later runs at once and a
// supervisor made later is canceled.
func endSupervisors() {
	DrainSupervisors()
	ReleaseSignals()
}

// forgetSupervisors drops the registry, so the next supervisor made starts
// from a fresh root context. It touches no channel, so it may run after the
// bubble the registry's channels were made in has ended.
func forgetSupervisors() {
	supervisorMu.Lock()
	defer supervisorMu.Unlock()
	supervisorReg = nil
}

// SupervisorFatal returns the failure recorded by a supervisor whose
// `on_give_up` is `GiveUp.Exit`, or nil.
//
// A program's exit path consults it after the entry function returns, so the
// program exits non-zero. Reading it does not clear it.
func SupervisorFatal() error {
	reg := supervisors()
	reg.mu.Lock()
	defer reg.mu.Unlock()
	return reg.fatal
}
