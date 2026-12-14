package rt

import (
	"context"
	"sync/atomic"
	"time"
)

// Frame is the per-activation state a Nomi program needs beyond its registers,
// carried by every VM activation and passed to every rt operation that needs
// it.
//
// It holds the dynamic context that registers cannot: `once` cycle detection,
// cancellation safe points, and scoped application fields. Scoped fields are
// the binding constraint: dynamic scoping (a deep callee reading `App.field` that
// no intermediate function mentions) has exactly three implementations in Go —
// thread a frame, use goroutine-local storage (deliberately absent from the
// language), or stuff values into a context.Context, which is a string-keyed
// allocating version of this struct.
//
// # Threading it must not allocate per call
//
// This is the design's one hard constraint. Iter callback dispatch is a
// cancellation safe point, so the frame rides the iterator hot loop, which
// allocates nothing per element. Threading a pointer and reading the frame's
// stop flag per element (stopFlag) keeps it that way. A frame allocated per call would add
// allocations on every element: a performance regression rather than a wrong
// answer, which makes it easy to miss.
//
// # A Frame is allocated only where the scope changes
//
// A new Frame belongs at a scoped replacement (installing the value in force), forcing a
// `once` (extending a forcing cons-list), `concurrent`/`spawn` (a task
// gets its own frame over the parent's context), and a call of a function
// value that keeps other app fields than its caller's (EnterKeptFields). A
// program with none of those still allocates exactly one Frame, in Main, and
// every call passes the same pointer down unchanged.
//
// Frame has no assertion trace. Which operands an assertion records is decided
// when the IR is built, and the trace is a local slice in the lowered body
// (see assertion_test.go), so nothing pushes one onto the frame.
type Frame struct {
	ctx context.Context
	// forcing is this lineage's stack of `once` cells whose RHS is currently
	// being evaluated, as an immutable cons-list. Nil on every frame except
	// the ones a force created, which is every frame in almost every program.
	// It is dynamic context — propagated caller-to-callee by the frame pointer
	// rather than lexically — because that is what makes a cycle through an
	// ordinary function call visible at the re-entry. See once.go.
	forcing *forcing
	// scope is the innermost `concurrent { }` block this lineage is inside, or
	// nil: the block a body EnterScope opened hands its Scope (ScopeOf) and
	// ends (ScopeFinish), and the block whose first failure `Task.await_all`
	// stops at. A spawn never reads it: it names its block by a Scope value.
	scope *blockScope
	// inTask marks a frame running inside a spawned task body, which is the
	// one place a cooperative cancellation may be raised as a panic — because
	// the task's own goroutine wrapper is the only thing that recovers one.
	//
	// A bool rather than "scope != nil": a task body has no scope of its own
	// until it opens a nested `concurrent` block, and a block on the main
	// goroutine has a scope while having nothing above it to unwind to. The
	// two questions are different. See raiseCanceled.
	inTask bool
	// inBoot marks a frame running while the app value is being constructed,
	// which is the one window `Supervisor.new` may be called in.
	//
	// The requirement is temporal, not lexical, and a frame flag is what makes
	// it so. A lexical `currentFnName != "boot"` check would be wrong: it would
	// reject a server type creating its own supervisor in a constructor `boot`
	// calls, which would cost a second app-struct field per server and make
	// `Restart.Permanent` unusable, since one shared supervisor cannot
	// be permanent for some of its work and not the rest. The rule is that
	// supervisors are created while boot runs, not that the call is written
	// inside it — and a flag propagated caller-to-callee by the frame pointer
	// is exactly that, because every call passes the frame down.
	//
	// A frame field is narrower than a process-wide counter around the boot
	// callback would be: a goroutine started during boot does not inherit it,
	// because a task body's frame is built by rt and sets only `inTask`.
	inBoot bool
	// underDeadline marks a frame whose `ctx` ends because a Nomi deadline in
	// force here ran out, rather than because something canceled it. Set only
	// by EnterDeadline, so it is exactly "a `with MyApp.context = …` rebind is
	// in scope and it carried a deadline".
	//
	// It exists because `raiseCanceled`'s `!inTask` arm has two causes. A
	// frame's ctx is closed by a blockScope's `cancel`, a Task's, or EnterDeadline,
	// and the last closes it on the main goroutine, while the body runs.
	// Without the flag an ordinary program (`with MyApp.context =
	// Context.with_timeout(…)`, then a `timer.sleep` past it) would reach a fault
	// that reads as a lowering bug instead of the deadline. A flag rather than
	// reading `fr.ctx.Err()`, so the cause is recorded where the deadline is
	// installed rather than reconstructed from the error afterward.
	//
	// Scoped by the frame like `inBoot`, and for the same reason: the caller
	// uses the child frame for the rebind's scope and the parent after, so a callee
	// several frames down sees the flag and a sibling statement afterward does
	// not.
	underDeadline bool
	// host is the context of the activation a host started this lineage
	// in (NewHostFrame): an embedder's Program.Call or Run. When it has
	// ended, a cancellation on the main line is the host stopping the
	// activation, and it unwinds to the host as a task's unwinds to its
	// wrapper (raiseCanceled). Nil on every other lineage, and never carried
	// into a task, whose own wrapper recovers its unwind.
	host context.Context
	// stop is set once the context of the task or deadline this frame
	// answers to has ended, or nil on a frame nothing can stop while it
	// computes (the main line outside any deadline). SafePoint reads it at
	// every call, loop iteration and Go-driven iteration element, so a task
	// that never waits still stops; see stopFlag.
	stop *atomic.Bool
	// task is the registry's record of the task this lineage runs as: a main
	// line, a `concurrent` task or a supervised task, or nil on a lineage
	// recorded nowhere (deadlock.go). Every wait on the frame blocks it.
	task *taskRec
	// app is the application fields and Context in force, an immutable
	// value inherited by child frames and tasks (scoped.go). nil before boot
	// publishes.
	app *AppFields
	// booted is what boot published, which no `with` override changes. It is
	// what a `once` initializer reads instead of the forcer's app; see
	// forcingOnce. Every frame built by hand must carry it across.
	booted      *AppFields
	bootCleanup *bootCleanupState
	// capture is the innermost `io.capture` this lineage is inside, or nil.
	// Dynamic context like `scope`, carried to every child frame and task
	// frame. See capture.go.
	capture *Capture
	// files is the file system std/fs reaches from this lineage when a call
	// replaced it (`std::fs::testing.run`, `fs.within`: an rt.FileSystem), or nil
	// for the machine's own. Dynamic
	// context like capture, and carried the same way. See files.go.
	files any
	// processes is the fake std/process reaches from this lineage when
	// `std::process::testing.run` installed one (an rt.ProcessFake), or nil for
	// the operating system's. Dynamic context like files, and carried the
	// same way. See processes.go.
	processes any
	// network is the fake std/http reaches from this lineage when
	// std::http::testing.run installed one (network.go), else nil.
	network any
	// debug is a debugger's record of the thread this lineage runs on, or
	// nil (internal/vm's debug.go). Every child frame on the same goroutine
	// carries it; a task's frame starts without one, because a task is
	// another thread.
	debug any
}

// DebugThread is the debugger's thread record this frame's lineage carries,
// or nil.
func (fr *Frame) DebugThread() any { return fr.debug }

// SetDebugThread records the debugger's thread for this frame's lineage.
// Frames derived from fr afterward carry it.
func (fr *Frame) SetDebugThread(th any) { fr.debug = th }

// EnterBoot returns the frame the app value is constructed on.
//
// A child frame rather than a mutation, for EnterScope's reason: the parent
// outlives the construction and must not report `inBoot` afterward. Everything
// else is carried across, because a boot expression is an ordinary expression
// that may force a `once` or read a context.
func EnterBoot(parent *Frame) *Frame {
	child := *parent
	child.inBoot = true
	return &child
}

// EnterDeadline returns the frame a `with MyApp.context = next` scope runs on:
// a child whose Go context carries `next`'s effective deadline, plus a release
// the caller must invoke at scope exit.
//
// # Why this exists
//
// A Nomi deadline has two halves. `Context` is a pure deadline chain that
// readers walk (`Context.deadline_remaining`), and `ContextWithFloor` installs
// a tightened one into the app-field cell. But every blocking operation in
// this package also waits on `fr.ctx`: `TimerSleep`, the channel operations
// and `Select`, the task waits (`TaskAwait`, `TaskOutcomeOf`,
// `TaskAwaitAll`), `CancelIfDone`, `SupervisorFlushBounded`, and the batch
// semaphore in `spawnScopeTask`. Without this function nothing puts the Nomi deadline onto
// that context, so a rebind bounds what a program can read and nothing it can
// wait on.
//
// That failure produces no wrong string until something waits on it: the
// tour's concurrency chapter bounds a five-minute `timer.sleep` with a 50ms
// deadline and must answer "timed out, falling back" in well under a second.
// A missing deadline there sleeps for the full five minutes.
//
// # One chokepoint
//
// Two things can stop blocking work. The *structural* context comes from the
// enclosing `concurrent { }` block or task. The *ambient* context is the Nomi
// `Context` value in the app's `context` field. A blocking operation answers
// to both.
//
// This composes them at the one place the ambient deadline changes rather than
// at each place it is read. The structural context is
// `parent.ctx`; the ambient deadline is derived onto it here; and every
// existing `fr.ctx` read is then already correct, with no per-operation change
// — so `spawnScopeTask` waits on the task frame's own `ctx` and needs no
// deadline plumbing of its own. The list above covers only
// operations that wait on `fr.ctx`; a route that waits on anything else would
// not appear in it. Deriving per read would
// allocate a context and a timer per Iter element, which frame.go's own hard
// constraint forbids.
//
// Already spent rather than skipped: a deadline in the past must yield a
// context that is already Done, so the first blocking operation cancels
// instead of starting a wait that is over before it began.
//
// `context.WithDeadline` does that itself:
// `context.WithDeadline(bg, time.Now().Add(-time.Hour))`
// comes back with `Done()` already closed and `Err()` already
// `context.DeadlineExceeded`, because the constructor compares the deadline to
// now and cancels inline rather than arming a timer. A `WithCancel`-then-cancel
// special case would buy nothing and cost the cause (`context.Canceled` in
// place of `context.DeadlineExceeded`), which is a distinction
// `raiseCanceled` needs.
//
// No deadline returns the parent unchanged and a no-op release, so a program
// that rebinds a deadline-free context neither allocates nor loses the
// structural context it was already under. ContextWithFloor guarantees the
// stored value can only be tighter than what was in force, so the value read
// here is already the effective one.
//
// The Go deadline is now plus the time left (deadlineBound.inForce), so it
// carries the monotonic reading time.Now does, and Go's timer counts the time
// left on the monotonic clock: a timeout's and a named deadline's alike, each
// as it stood when this line ran.
func EnterDeadline(parent *Frame, next Context) (*Frame, func()) {
	b := chainBound(next)
	if !b.set() {
		return parent, func() {}
	}
	now := time.Now()
	left, _ := b.inForce(readingOf(now))
	ctx, cancel := context.WithDeadline(parent.ctx, now.Add(time.Duration(left)))
	child := *parent
	child.ctx = ctx
	child.underDeadline = true
	child.stop = stopFlag(ctx)
	return &child, cancel
}

// stopFlag answers a flag that is set once ctx ends, for Frame.stop.
//
// # Safe points
//
// A wait selects on the frame's context, so a canceled task blocked in one
// wakes at once. Code that never waits needs a second route: a task spinning
// in `Iter.loop`, a deep recursion or a long `Iter.reduce` would otherwise
// run to its end after `Task.cancel`, a block's teardown or its deadline. The
// VM asks SafePoint at every call, every backward branch and every element an
// iteration driven in Go passes along, and SafePoint raises there exactly what
// a wait raises (CancelIfDone): a task unwinds and settles Canceled, a main
// line past its deadline reports MainDeadlineFault.
//
// A flag rather than a select on `ctx.Done()` at each point: a select costs
// an interface call and a channel read, while the flag is one atomic load,
// and a frame nothing can stop has no flag at all, so the main line pays a
// nil comparison. The flag belongs to the context, and only the places that
// make a context a Nomi program can be stopped by make one: a task's frame,
// EnterDeadline and a host's activation (NewHostFrame). A frame derived from one (a block, a `once` force, a
// scoped field, a test's time limit) shares its parent's flag, since its own
// context ends whenever the parent's does, and before that only at the
// block's exit, when nothing runs on it any more.
func stopFlag(ctx context.Context) *atomic.Bool {
	stop := new(atomic.Bool)
	if ctx.Err() != nil {
		stop.Store(true)
		return stop
	}
	context.AfterFunc(ctx, func() { stop.Store(true) })
	return stop
}

// Stopping reports whether the task or deadline fr answers to has ended, so
// the next SafePoint raises. One atomic load; false at once on a frame
// nothing can stop. The flag is set by a context.AfterFunc goroutine, so it
// can lag the cancel: a safe point that misses it stops at the next one,
// but code that decides how to run after a stop reads Ended.
func (fr *Frame) Stopping() bool { return fr != nil && fr.stop != nil && fr.stop.Load() }

// Ended reports whether the context fr answers to has ended: its task was
// canceled, its deadline passed, or a test case's time ran out. It reads
// the context, so it holds from the cancel on, where Stopping's flag may
// not be set yet. A task woken from a wait by its cancel unwinds before the
// flag is set, and its deferred calls choose their frame by this.
func (fr *Frame) Ended() bool { return fr != nil && fr.ctx != nil && fr.ctx.Err() != nil }

// Stoppable reports whether anything can stop fr while it computes: it runs
// in a task or under a deadline.
func (fr *Frame) Stoppable() bool { return fr != nil && fr.stop != nil }

// SafePoint stops the computation on fr when its task was canceled or its
// deadline passed, raising what a wait would raise (CancelIfDone), and does
// nothing otherwise. See stopFlag.
func SafePoint(fr *Frame) {
	if fr.Stopping() {
		CancelIfDone(fr)
	}
}

// Unstoppable is fr shielded from the stop that ended its context: the frame
// a deferred call runs on while the work it cleans up after is being
// stopped (its task canceled, its deadline passed, a call's caller
// withdrawn), so the cleanup runs to its end rather than unwinding at its
// first call or its first wait. It has no safe point, and its context keeps
// fr's values and ends only with the final stop fr's context carries
// (withFinalStop): its host's context, a test case's time limit, or the end
// of its supervisor's drain. Every wait reads that context, so a wait in
// the cleanup ignores the cancellation already unwinding the task and still
// ends when time is up. A lineage with no final stop, a program's main line
// run with no context that ends, has cleanups only a deadlock report or the
// process's end stops.
func Unstoppable(fr *Frame) *Frame {
	if fr == nil {
		return fr
	}
	child := *fr
	child.stop = nil
	if fr.ctx != nil {
		child.ctx = context.WithoutCancel(fr.ctx)
		if end := finalStopOf(fr.ctx); end != nil {
			child.ctx = shielded{Context: child.ctx, end: end}
		}
	}
	return &child
}

// finalKey is the context key of a lineage's final stop (withFinalStop).
type finalKey struct{}

// withFinalStop is ctx carrying end as its final stop: what ends the work of
// a frame of ctx, or of a context derived from it, even while it cleans up
// after a stop (Unstoppable). ctx must end whenever end does, so a wait
// that is not a cleanup's ends then too.
//
// The stop rides on the context rather than the Frame because it belongs to
// the context: every context derived from one that carries it (a block's, a
// task's, a deadline's) ends when it does, and carries the value without
// each place that makes a frame naming it.
func withFinalStop(ctx, end context.Context) context.Context {
	return context.WithValue(ctx, finalKey{}, end)
}

// finalStopOf is the final stop ctx carries, or nil.
func finalStopOf(ctx context.Context) context.Context {
	end, _ := ctx.Value(finalKey{}).(context.Context)
	return end
}

// shielded is the context of a frame Unstoppable made: the values of the
// context it shields (context.WithoutCancel's, which drops its
// cancellation), and the end of its final stop.
type shielded struct {
	context.Context
	end context.Context
}

func (s shielded) Done() <-chan struct{}       { return s.end.Done() }
func (s shielded) Err() error                  { return s.end.Err() }
func (s shielded) Deadline() (time.Time, bool) { return s.end.Deadline() }

// AfterFunc lets a context derived from s (a block a cleanup opens) end
// with it without a goroutine per context, as Go's own contexts do.
func (s shielded) AfterFunc(f func()) func() bool { return context.AfterFunc(s.end, f) }

// NewFrame returns the root frame for a program or a task.
func NewFrame(ctx context.Context) *Frame {
	return &Frame{ctx: ctx, bootCleanup: new(bootCleanupState)}
}

// NewHostFrame returns the root frame of an activation a host started and
// stops through ctx: internal/vm's Machine.Call and Main, under an
// embedder's Program.Call or Run. Its main line answers ctx's end as a
// task answers its cancellation: a wait wakes and a computing step stops at
// its next safe point, and both unwind (raiseCanceled) to the recover that
// started the activation, which reads the unwind with Unwound and answers
// ctx's error. ctx is the final stop of everything the activation runs, a
// cleanup's waits included (Unstoppable). A ctx that never ends makes the
// frame NewFrame's.
func NewHostFrame(ctx context.Context) *Frame {
	if ctx.Done() == nil {
		return NewFrame(ctx)
	}
	fr := NewFrame(withFinalStop(ctx, ctx))
	fr.host = ctx
	fr.stop = stopFlag(ctx)
	return fr
}

// Unwound reports whether r, what an activation's recover caught, is the
// unwind a cancellation raises (raiseCanceled), not a fault or a Go panic.
// Only the recover at the root of a host's activation (NewHostFrame) and a
// task's wrapper meet one.
func Unwound(r any) bool {
	_, ok := r.(canceled)
	return ok
}

// Context is the cancellation and deadline carrier. It is idiomatic Go, so
// Nomi's deadlines interoperate with Go libraries for free, and a
// debugger reads the active context off a real Go struct.
func (fr *Frame) Context() context.Context { return fr.ctx }

// WithCancel is fr over a context that also ends when the answered function
// is called, so a wait on the frame (a timer, a channel, a task) wakes then.
// A test case's time limit (internal/vm's caselimit.go) ends a case blocked
// in a wait this way, and so does a host's end of a started program's call.
// Either is time running out, not a cancellation a cleanup is shielded
// from, so the call is also the final stop of everything on the frame
// (Unstoppable), beside fr's own.
func WithCancel(fr *Frame) (*Frame, context.CancelFunc) {
	ctx, cancel := context.WithCancel(fr.ctx)
	final := finalStopOf(fr.ctx)
	if final == nil {
		final = context.Background()
	}
	end, endCancel := context.WithCancel(final)
	child := *fr
	child.ctx = withFinalStop(ctx, end)
	return &child, func() {
		cancel()
		endCancel()
	}
}
