package rt

import (
	"context"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

// The supervision runtime, tested for the properties a differential fixture
// cannot see.
//
// concurrent_test.go's argument applies here with more force, not less:
// a golden file records whatever the implementation printed, so a corpus
// file cannot fail on a wrong restart
// disposition, a semaphore that admits one task too many, a drain that
// cancel-firsts, or a boot guard that never fires. Each of those is a wrong
// answer rather than a missing feature, and each is asserted here as a positive
// — a demonstrated trap, a measured concurrency peak, a counted number of runs
// — because "nothing went wrong" is also what a runtime nobody entered reports.
//
// # Run these under -race
//
//	go test -race ./rt -run 'TestSupervisor|TestBackoff'
//
// The publish edges here are `close(t.done)` and the restart loop's writes to
// `task.tag`, both mutex-free, and plain `go test` cannot fail on either.
//
// # Every test resets the registry
//
// The registry is package-level (see supervisor.go's header for why and how
// the test harness pays for it), so a
// supervisor one test creates is still live in the next. `supervisorFixture`
// resets on entry and on exit: on exit so the next test starts clean, and on
// entry so a test that runs after one which failed mid-drain is not reading
// somebody else's groups.

// supervisorFixture returns a boot-phase frame and a cleanup that drains.
//
// The frame is `inBoot`, because `SupervisorNewExact` refuses otherwise and
// every test here needs to create one. That is the guard doing its job rather
// than an inconvenience: TestSupervisorNewOutsideBootIsAFault is the paired
// negative and asserts the same call fails without it.
func supervisorFixture(t *testing.T) (*Frame, func()) {
	t.Helper()
	ResetSupervisors()
	fr := EnterBoot(NewFrame(context.Background()))
	return fr, func() { ResetSupervisors() }
}

// newTestSupervisor is `Supervisor.new(max_running: n)` with std's declared
// defaults, which is what the two-argument corpus calls spell.
func newTestSupervisor(fr *Frame, maxRunning int64, shutdown Duration) Supervisor {
	return SupervisorNewExact(fr, SmallInt(maxRunning), shutdown,
		Restart{Tag: TagTemporary},
		Backoff{Tag: TagExponential, MaxRestarts: SmallInt(BackoffDefaultMaxRestarts), MaxElapsed: BackoffDefaultMaxElapsed},
		GiveUp{Tag: TagReport})
}

// TestSupervisorSpawnAndFlushRunTheWork is the anti-vacuity control for
// everything below: if this fails, no other test here is measuring what its
// name says.
func TestSupervisorSpawnAndFlushRunTheWork(t *testing.T) {
	fr, done := supervisorFixture(t)
	defer done()

	sup := newTestSupervisor(fr, 4, DefaultShutdownTimeout)
	var ran atomic.Int64
	for range 5 {
		_ = SupervisorSpawn(fr, Site{}, sup, func(*Frame) Unit {
			ran.Add(1)
			return Unit{}
		})
	}
	if out := SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever}); out.Tag != TagFlushed {
		t.Fatalf("flush reported tag %d, want Flushed(%d)", out.Tag, TagFlushed)
	}
	if got := ran.Load(); got != 5 {
		t.Errorf("%d of 5 tasks ran by the time flush returned; flush is not waiting for enrolled work", got)
	}
}

type supervisedValueKey struct{}

// A supervised task reads what the machine put on the spawning frame's
// context (its locale data, message tables, streams and files), and its
// lifetime stays the supervisor's: ending the spawner's context does not
// stop it. A task that lost the values read empty locale data in a built
// executable, and every date a request handler wrote came out in root's
// patterns.
func TestSupervisorTaskReadsTheSpawnersContextValues(t *testing.T) {
	fr, done := supervisorFixture(t)
	defer done()
	sup := newTestSupervisor(fr, 1, DefaultShutdownTimeout)

	spawnCtx, cancel := context.WithCancel(context.WithValue(context.Background(), supervisedValueKey{}, "machine data"))
	spawner := NewFrame(spawnCtx)
	cancel()
	var got any
	var stopped bool
	_ = SupervisorSpawn(spawner, Site{}, sup, func(taskFr *Frame) Unit {
		got = taskFr.Context().Value(supervisedValueKey{})
		stopped = taskFr.Context().Err() != nil
		return Unit{}
	})
	if out := SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever}); out.Tag != TagFlushed {
		t.Fatalf("flush reported tag %d, want Flushed(%d)", out.Tag, TagFlushed)
	}
	if got != "machine data" {
		t.Errorf("the task's context reads %v for the spawner's value, want %q", got, "machine data")
	}
	if stopped {
		t.Error("the task stopped because the spawner's context ended; its lifetime is the supervisor's")
	}
}

// TestSupervisorNewOutsideBootIsAFault is the boot-scope guard's demonstrated
// firing, and its paired positive.
//
// The requirement is temporal rather than lexical, so the two halves are the
// same call on two frames that differ only in `inBoot` — which is exactly the
// discrimination a lexical `currentFnName != "boot"` check cannot make: a
// constructor `boot` calls has a different function name and the same boot
// phase.
func TestSupervisorNewOutsideBootIsAFault(t *testing.T) {
	_, done := supervisorFixture(t)
	defer done()

	// The negative: an ordinary frame.
	outside := NewFrame(context.Background())
	err := recoverTrap(func() { _ = newTestSupervisor(outside, 1, DefaultShutdownTimeout) })
	if err == nil {
		t.Fatal("Supervisor.new outside boot did not trap; the bound would be per call rather than per downstream")
	}
	if !strings.Contains(err.Msg, "while `boot` builds the app value") {
		t.Errorf("the fault reads %q, which does not tell the programmer where to move the call", err.Msg)
	}

	// The positive, so the test above is not also what a permanently-refusing
	// constructor produces: the same call on a boot frame succeeds.
	inside := EnterBoot(NewFrame(context.Background()))
	if err := recoverTrap(func() { _ = newTestSupervisor(inside, 1, DefaultShutdownTimeout) }); err != nil {
		t.Fatalf("Supervisor.new INSIDE boot trapped: %v", err.Msg)
	}

	// And the propagation, which is what a frame flag is for: a callee
	// reached from boot is still in boot, with no name in common.
	callee := func(fr *Frame) { _ = newTestSupervisor(fr, 1, DefaultShutdownTimeout) }
	if err := recoverTrap(func() { callee(inside) }); err != nil {
		t.Fatalf("a constructor boot calls could not create a supervisor: %v", err.Msg)
	}
}

// TestSupervisorNewTakesANegativeBudgetAsNone pins a negative shutdown
// budget as no grace period, the meaning a negative duration has for
// Context.with_timeout, timer.sleep and Task.within. A max_running of 0 is
// not reachable here: std declares it a PositiveInt.
func TestSupervisorNewTakesANegativeBudgetAsNone(t *testing.T) {
	fr, done := supervisorFixture(t)
	defer done()

	if err := recoverTrap(func() {
		g := newTestSupervisor(fr, 1, Duration(-1))
		if g.s.shutdownTimeout != 0 {
			t.Errorf("a negative shutdown_timeout became %v, want 0", g.s.shutdownTimeout)
		}
	}); err != nil {
		t.Errorf("a negative shutdown_timeout trapped: %v", err.Msg)
	}
	// max_running: 1 is a supervisor holding one long-lived worker, which
	// std names as a legitimate shape.
	if err := recoverTrap(func() {
		_ = newTestSupervisor(fr, 1, 0)
	}); err != nil {
		t.Errorf("max_running: 1 with a zero budget was rejected: %v", err.Msg)
	}
}

// TestSupervisorMaxRunningIsAConcurrencyCeiling measures the peak, which is the
// only reading that can fail when the semaphore is wrong.
//
// A count of completions cannot: every task completes whatever the bound is. A
// peak of 2 against `max_running: 2` with eight tasks queued is the positive
// that says the semaphore was entered, and the same measurement with the bound
// raised is the control that says the meter can read higher — without it,
// "peak <= 2" is also what a serialized runtime reports.
func TestSupervisorMaxRunningIsAConcurrencyCeiling(t *testing.T) {
	fr, done := supervisorFixture(t)
	defer done()

	peakUnder := measurePeak(t, fr, 2, 8)
	if peakUnder > 2 {
		t.Errorf("peak concurrency %d exceeded max_running: 2", peakUnder)
	}
	if peakUnder < 2 {
		t.Errorf("peak concurrency %d never reached max_running: 2, so this test would pass against a runtime that ran everything serially", peakUnder)
	}

	// The control: the same eight tasks against a wider bound must read higher,
	// or the meter is measuring nothing.
	peakOver := measurePeak(t, fr, 6, 8)
	if peakOver <= peakUnder {
		t.Errorf("peak at max_running: 6 was %d, not above the %d measured at max_running: 2 — the meter is not sensitive to the bound",
			peakOver, peakUnder)
	}
}

// measurePeak runs n tasks under a supervisor of the given bound and returns the
// highest number that were ever inside a body at once.
//
// The barrier is what makes the reading the bound rather than whatever the
// scheduler happened to overlap: each admitted task holds its slot until
// `maxRunning` of them are inside, so the peak is forced to the ceiling if the
// ceiling permits it. Without it a correct semaphore of 6 could still read a
// peak of 1 on a quiet machine, and the control below would fail spuriously.
//
// The barrier is a counter plus a close rather than a WaitGroup, because a
// WaitGroup gives a wrong reading: a `Done()` past zero panics, the panic is
// caught by the task wrapper as an ordinary failure, and the failing task then
// skips its own decrement, which inflates `live` and reads a peak above the
// bound. The runtime would look broken when the meter was.
func measurePeak(t *testing.T, fr *Frame, maxRunning int64, n int) int64 {
	t.Helper()
	sup := newTestSupervisor(fr, maxRunning, DefaultShutdownTimeout)
	var mu sync.Mutex
	var live, peak, admitted int64
	release := make(chan struct{})
	var once sync.Once

	for range n {
		_ = SupervisorSpawn(fr, Site{}, sup, func(*Frame) Unit {
			mu.Lock()
			live++
			admitted++
			if live > peak {
				peak = live
			}
			full := admitted >= maxRunning
			mu.Unlock()
			if full {
				once.Do(func() { close(release) })
			}
			<-release
			mu.Lock()
			live--
			mu.Unlock()
			return Unit{}
		})
	}
	if out := SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever}); out.Tag != TagFlushed {
		t.Fatalf("flush did not complete: tag %d", out.Tag)
	}
	mu.Lock()
	defer mu.Unlock()
	return peak
}

// TestSupervisorFlushBoundReportsRatherThanUnwinds pins the asymmetry std draws
// between a flush bound and an ambient deadline: the bound returns a value
// either way, and nothing is canceled.
//
// The second half is the one a "did it time out?" assertion would miss. A flush
// that timed out by canceling would report TimedOut too, and the work would
// then be gone — so the test waits for the abandoned task to finish afterward
// and asserts it did its work.
func TestSupervisorFlushBoundReportsRatherThanUnwinds(t *testing.T) {
	fr, done := supervisorFixture(t)
	defer done()

	sup := newTestSupervisor(fr, 1, Duration(2*time.Second))
	finished := make(chan struct{})
	var didWork atomic.Bool
	_ = SupervisorSpawn(fr, Site{}, sup, func(taskFr *Frame) Unit {
		TimerSleep(taskFr, Duration(60*time.Millisecond))
		didWork.Store(true)
		close(finished)
		return Unit{}
	})

	out := SupervisorFlushBounded(fr, sup, Wait{Tag: TagUpTo, UpTo: Duration(5 * time.Millisecond)})
	if out.Tag != TagTimedOut {
		t.Fatalf("a 5ms bound over a 60ms task reported tag %d, want TimedOut(%d)", out.Tag, TagTimedOut)
	}

	select {
	case <-finished:
	case <-time.After(5 * time.Second):
		t.Fatal("the task never finished, so the bound canceled it — a flush bound must not cancel")
	}
	if !didWork.Load() {
		t.Error("the task did not complete its work; the flush bound canceled rather than reported")
	}

	// The paired positive: an unbounded flush on the same supervisor reports
	// Flushed, so TimedOut above is not simply what this function always says.
	if out := SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever}); out.Tag != TagFlushed {
		t.Errorf("an unbounded flush of finished work reported tag %d, want Flushed", out.Tag)
	}
}

// TestSupervisorFlushOfAnIdleSupervisorIsFlushed: with nothing enrolled a
// bounded flush is Flushed, even with a bound of 0, every time. A flush that
// learned the supervisor was idle from a goroutine it started answered
// TimedOut whenever its timer fired first, which a bound of 0 or 1 ms on a
// busy machine (or on Windows) did.
func TestSupervisorFlushOfAnIdleSupervisorIsFlushed(t *testing.T) {
	fr, done := supervisorFixture(t)
	defer done()

	sup := newTestSupervisor(fr, 1, Duration(time.Second))
	_ = SupervisorSpawn(fr, Site{}, sup, func(*Frame) Unit { return Unit{} })
	if out := SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever}); out.Tag != TagFlushed {
		t.Fatalf("an unbounded flush reported tag %d, want Flushed", out.Tag)
	}
	timedOut := 0
	for range 200 {
		if SupervisorFlushBounded(fr, sup, Wait{Tag: TagUpTo, UpTo: 0}).Tag != TagFlushed {
			timedOut++
		}
	}
	if timedOut != 0 {
		t.Errorf("%d of 200 flushes of an idle supervisor with a bound of 0 timed out", timedOut)
	}
}

// flushNow is a flush with a bound of 0: Flushed when no ordinary task is
// outstanding, and TimedOut, at once, when one is.
func flushNow(fr *Frame, sup Supervisor) FlushOutcome {
	return SupervisorFlushBounded(fr, sup, Wait{Tag: TagUpTo, UpTo: 0})
}

// TestSupervisorFlush_AnActorAloneIsNoWork: a supervisor whose only task is
// an actor, open and waiting on its inbox, is Flushed at once. The actor
// runs until the drain closes its inbox, so a flush that waited for it
// never returned.
func TestSupervisorFlush_AnActorAloneIsNoWork(t *testing.T) {
	fr, done := supervisorFixture(t)
	defer done()
	sup := newTestSupervisor(fr, 2, DefaultShutdownTimeout)

	var log closeLog
	actor := serveActor(t, fr, sup, "actor", &log, nil, nil)

	if out := flushNow(fr, sup); out.Tag != TagFlushed {
		t.Fatalf("a flush of a supervisor holding only an actor reported tag %d, want Flushed(%d)", out.Tag, TagFlushed)
	}
	if actor.ended() || actor.inbox.isClosed() {
		t.Error("the flush ended the actor; a flush stops nothing")
	}
}

// TestSupervisorFlush_AnActorsHelperIsNoWork: a helper served under an
// actor (`Owner.serve` on `Actor.owner`) closes with the actor, so a flush
// does not wait for it either.
func TestSupervisorFlush_AnActorsHelperIsNoWork(t *testing.T) {
	fr, done := supervisorFixture(t)
	defer done()
	sup := newTestSupervisor(fr, 3, DefaultShutdownTimeout)

	var log closeLog
	pool := serveActor(t, fr, sup, "pool", &log, nil, nil)
	link := serveUnder(t, fr, sup, pool.closer(), "link", &log, nil, nil)

	if out := flushNow(fr, sup); out.Tag != TagFlushed {
		t.Fatalf("a flush of a supervisor holding an actor and its helper reported tag %d, want Flushed(%d)", out.Tag, TagFlushed)
	}
	if link.ended() || pool.ended() {
		t.Error("the flush ended the actor or its helper; a flush stops nothing")
	}
}

// TestSupervisorFlush_WaitsForATaskBesideAnActor: with an actor under the
// same supervisor, a flush still waits for an ordinary task that is
// running. While the task runs, a flush with a bound reports TimedOut and
// stops nothing; the task then calls the actor, is answered and ends, and
// an unbounded flush reports Flushed with the call answered. Every step is
// ordered by an event the task or the test sends.
func TestSupervisorFlush_WaitsForATaskBesideAnActor(t *testing.T) {
	fr, done := supervisorFixture(t)
	defer done()
	sup := newTestSupervisor(fr, 2, DefaultShutdownTimeout)

	var log closeLog
	actor := serveActor(t, fr, sup, "actor", &log, func(f *Frame, v any) {
		testPut(f, Site{}, v.(*queue), int64(1))
	}, nil)

	running := make(chan struct{})
	release := make(chan struct{})
	answered := false
	_ = SupervisorSpawn(fr, Site{}, sup, func(f *Frame) Unit {
		close(running)
		<-release
		reply := newQueue(1)
		if testPut(f, Site{}, actor.inbox, reply) {
			_, answered = testTake(f, Site{}, reply)
		}
		return Unit{}
	})

	<-running
	if out := flushNow(fr, sup); out.Tag != TagTimedOut {
		t.Fatalf("a bounded flush while an ordinary task runs reported tag %d, want TimedOut(%d)", out.Tag, TagTimedOut)
	}
	close(release)
	if out := SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever}); out.Tag != TagFlushed {
		t.Fatalf("an unbounded flush reported tag %d, want Flushed(%d)", out.Tag, TagFlushed)
	}
	if !answered {
		t.Error("flush returned before the ordinary task's call to the actor was answered")
	}
	if actor.ended() {
		t.Error("the flush ended the actor; a flush stops nothing")
	}
}

// TestSupervisorDrainIsAGracePeriodNotAnUnwindWindow guards against a drain
// that cancels first.
//
// Under cancel-first the sleeping task sees a dead context at its first safe
// point and unwinds without doing its work, so a generous budget behaves like a
// zero one. The assertion is therefore on the work having happened, not on the
// drain having returned.
//
// The paired negative is the same task under a budget shorter than its sleep:
// the drain must then give up on it, which is what says the budget is a real
// ceiling and not merely ignored.
func TestSupervisorDrainIsAGracePeriodNotAnUnwindWindow(t *testing.T) {
	// The positive: a generous budget lets in-flight work finish.
	func() {
		fr, done := supervisorFixture(t)
		defer done()
		sup := newTestSupervisor(fr, 1, Duration(3*time.Second))
		var completed atomic.Bool
		_ = SupervisorSpawn(fr, Site{}, sup, func(taskFr *Frame) Unit {
			TimerSleep(taskFr, Duration(40*time.Millisecond))
			completed.Store(true)
			return Unit{}
		})
		DrainSupervisors()
		if !completed.Load() {
			t.Error("a 40ms task under a 3s drain budget did not finish: the drain canceled first, " +
				"which makes every budget decorative")
		}
	}()

	// The negative: a budget shorter than the work is a ceiling.
	func() {
		fr, done := supervisorFixture(t)
		defer done()
		sup := newTestSupervisor(fr, 1, Duration(10*time.Millisecond))
		started := make(chan struct{})
		var completed atomic.Bool
		_ = SupervisorSpawn(fr, Site{}, sup, func(taskFr *Frame) Unit {
			close(started)
			TimerSleep(taskFr, Duration(3*time.Second))
			completed.Store(true)
			return Unit{}
		})
		<-started
		begin := time.Now()
		DrainSupervisors()
		if elapsed := time.Since(begin); elapsed > 2*time.Second {
			t.Errorf("the drain took %v for a 10ms budget: it waited for the straggler instead of abandoning it", elapsed)
		}
		if completed.Load() {
			t.Error("the 3s task completed under a 10ms budget, so the budget bounded nothing")
		}
	}()
}

// TestSupervisorRestartDispositions is the disposition table, all three rows,
// each read as a count of runs rather than as a boolean.
//
// A count is what separates the three: Temporary runs once whatever happens,
// Transient re-runs a failing body and not a returning one, Permanent re-runs
// both. A "did it restart?" assertion cannot tell Transient from Permanent on a
// failing body, which is the pair most likely to be confused.
func TestSupervisorRestartDispositions(t *testing.T) {
	for _, c := range []struct {
		name      string
		restart   uint8
		fail      bool
		wantRuns  int64
		wantTag   uint8
		reasoning string
	}{
		{"temporary never restarts a failure", TagTemporary, true, 1, TagFailed,
			"Temporary is the default because a supervisor holds whatever you spawn and most of that is meant to finish"},
		{"transient restarts a failure", TagTransient, true, 2, TagFailed,
			"Transient retries broken work; max_restarts: 1 is what stops it at two runs"},
		{"transient does NOT restart a clean return", TagTransient, false, 1, TagCompleted,
			"a task that returned is done — this is the row that separates Transient from Permanent"},
		{"permanent restarts a clean return", TagPermanent, false, 2, TagFailed,
			"a worker with no end returning on its own is a bug, and Permanent is what turns that from silence into a report"},
	} {
		t.Run(c.name, func(t *testing.T) {
			fr, done := supervisorFixture(t)
			defer done()

			// `max_restarts: 1` bounds every restarting row at two runs, which
			// costs one backoff delay of 0.5-1s per row. Two rather than three
			// deliberately: the delay curve is fixed at 1s then 2s (jittered,
			// and not configurable — std says why), so a third run would add up
			// to two more real seconds per row for a distinction the second run
			// already draws.
			//
			// MaxElapsed is the default and must stay generous. A short one,
			// such as 500ms, is crossed by the jittered first delay (0.5-1s),
			// so the elapsed budget gives up before `max_restarts` binds. That
			// is the elapsed budget working as documented: which of the two
			// bounds binds depends on how fast the failures come.
			var runs atomic.Int64
			sup := SupervisorNewExact(fr, SmallInt(1), Duration(2*time.Second),
				Restart{Tag: c.restart},
				Backoff{Tag: TagExponential, MaxRestarts: SmallInt(1), MaxElapsed: BackoffDefaultMaxElapsed},
				GiveUp{Tag: TagReport})

			h := SupervisorSpawn(fr, Site{}, sup, func(*Frame) Unit {
				runs.Add(1)
				if c.fail {
					Trap("deliberate")
				}
				return Unit{}
			})
			if out := SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever}); out.Tag != TagFlushed {
				t.Fatalf("flush did not complete: tag %d", out.Tag)
			}
			if got := runs.Load(); got != c.wantRuns {
				t.Errorf("the body ran %d time(s), want %d — %s", got, c.wantRuns, c.reasoning)
			}
			if got := h.t.tag; got != c.wantTag {
				t.Errorf("the handle settled at tag %d, want %d", got, c.wantTag)
			}
		})
	}
}

// TestSupervisorPermanentReturnIsReportedAsAFailure pins the synthesized
// failure's text, because it is the one failure message the runtime writes
// itself rather than forwarding.
//
// A program under `Restart.Permanent` whose worker exits prints it, so it is
// an observable string and is pinned here.
func TestSupervisorPermanentReturnIsReportedAsAFailure(t *testing.T) {
	fr, done := supervisorFixture(t)
	defer done()

	sup := SupervisorNewExact(fr, SmallInt(1), Duration(time.Second),
		Restart{Tag: TagPermanent},
		Backoff{Tag: TagExponential, MaxRestarts: SmallInt(0), MaxElapsed: BackoffDefaultMaxElapsed},
		GiveUp{Tag: TagReport})
	h := SupervisorSpawn(fr, Site{}, sup, func(*Frame) Unit { return Unit{} })
	if out := SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever}); out.Tag != TagFlushed {
		t.Fatalf("flush did not complete: tag %d", out.Tag)
	}
	if h.t.tag != TagFailed {
		t.Fatalf("a permanent worker that returned settled at tag %d, want Failed(%d)", h.t.tag, TagFailed)
	}
	const want = "permanent task returned on its own; work under this supervisor is expected to run until it is stopped"
	if h.t.fail.Msg != want {
		t.Errorf("the synthesized failure reads\n  %q\nwant\n  %q", h.t.fail.Msg, want)
	}
	if h.t.fail.Tag != TagErrored {
		t.Errorf("it is tagged %d; it must be Errored(%d) so it reports and restarts through the ordinary path rather than needing a fourth outcome",
			h.t.fail.Tag, TagErrored)
	}
}

// TestSupervisorCanceledTaskIsNotAFailure pins the corpus's own shape:
// `Task.cancel` on a supervised task, then `Task.outcome` reporting Canceled.
//
// Being canceled is never a restart trigger under any disposition — a policy
// that fought its own shutdown would never let the program exit — so this runs
// under Permanent, where a wrong classification would restart forever.
func TestSupervisorCanceledTaskIsNotAFailure(t *testing.T) {
	fr, done := supervisorFixture(t)
	defer done()

	sup := SupervisorNewExact(fr, SmallInt(2), Duration(time.Second),
		Restart{Tag: TagPermanent},
		Backoff{Tag: TagExponential, MaxRestarts: SmallInt(BackoffDefaultMaxRestarts), MaxElapsed: BackoffDefaultMaxElapsed},
		GiveUp{Tag: TagReport})

	var runs atomic.Int64
	entered := make(chan struct{})
	var once sync.Once
	h := SupervisorSpawn(fr, Site{}, sup, func(taskFr *Frame) Unit {
		runs.Add(1)
		once.Do(func() { close(entered) })
		TimerSleep(taskFr, Duration(30*time.Second))
		return Unit{}
	})
	<-entered
	TaskCancel(h)
	if out := SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever}); out.Tag != TagFlushed {
		t.Fatalf("flush did not complete after the cancel: tag %d", out.Tag)
	}
	if got := TaskOutcomeOf(fr, Site{}, h); got.Tag != TagCanceled {
		t.Errorf("outcome is tag %d, want Canceled(%d)", got.Tag, TagCanceled)
	}
	if got := runs.Load(); got != 1 {
		t.Errorf("the body ran %d times; a canceled task was restarted, which would fight the thing that stopped it", got)
	}
}

// TestSupervisorGiveUpExitRecordsRatherThanExits pins the library rule: a
// background goroutine must not end somebody else's process, so `GiveUp.Exit`
// records a fatal and the program's own exit path reads it.
//
// The paired negative is `GiveUp.Report` over the identical failure, which must
// record nothing — without it, "a fatal is present" is also what a runtime that
// recorded every failure would produce.
func TestSupervisorGiveUpExitRecordsRatherThanExits(t *testing.T) {
	run := func(giveUp uint8) error {
		fr, done := supervisorFixture(t)
		defer done()
		sup := SupervisorNewExact(fr, SmallInt(1), Duration(time.Second),
			Restart{Tag: TagTemporary},
			Backoff{Tag: TagExponential, MaxRestarts: SmallInt(0), MaxElapsed: BackoffDefaultMaxElapsed},
			GiveUp{Tag: giveUp})
		_ = SupervisorSpawn(fr, Site{}, sup, func(*Frame) Unit {
			Trap("the downstream is gone")
			return Unit{}
		})
		if out := SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever}); out.Tag != TagFlushed {
			t.Fatalf("flush did not complete: tag %d", out.Tag)
		}
		return SupervisorFatal()
	}

	fatal := run(TagExit)
	if fatal == nil {
		t.Fatal("GiveUp.Exit recorded no fatal, so the program would exit 0 after its supervisor gave up")
	}
	if !strings.Contains(fatal.Error(), "the downstream is gone") {
		t.Errorf("the fatal reads %q and does not carry the task's own failure", fatal.Error())
	}

	if fatal := run(TagReport); fatal != nil {
		t.Errorf("GiveUp.Report recorded a fatal (%v); Report is the default and must let the program carry on", fatal)
	}
}

// TestBackoffDelayIsJitteredAndBounded pins the three properties of the delay
// curve that a wrong implementation would break silently.
//
// Jitter is asserted by variance, which is the only way to see it: a fixed
// delay of the right magnitude passes every bound check. The equal-jitter shape
// puts the answer in [d/2, d], so the test asserts both that every sample is in
// range and that not every sample is the same value.
func TestBackoffDelayIsJitteredAndBounded(t *testing.T) {
	for _, c := range []struct {
		step int
		base time.Duration
	}{
		{0, backoffFrom}, {1, 2 * backoffFrom}, {2, 4 * backoffFrom}, {9, backoffCap},
	} {
		lo, hi := c.base/2, c.base
		distinct := map[Duration]bool{}
		for range 40 {
			got := time.Duration(backoffDelay(c.step))
			if got < lo || got > hi {
				t.Fatalf("step %d produced %v, outside the equal-jitter window [%v, %v]", c.step, got, lo, hi)
			}
			distinct[Duration(got)] = true
		}
		if len(distinct) < 2 {
			t.Errorf("step %d produced one value across 40 samples, so jitter is absent — a supervisor restarting "+
				"fifty identical tasks would retry them all at the same instant", c.step)
		}
	}
	// The ceiling, asserted past the doubling range: without the clamp, step 30
	// would be 2^30 seconds.
	if got := time.Duration(backoffDelay(30)); got > backoffCap {
		t.Errorf("step 30 produced %v, above the %v ceiling", got, backoffCap)
	}
}

// TestBackoffZeroValueIsTheBuiltInSchedule pins backoffOrDefault, which is what
// stops a Go embedder's zero-value Backoff from meaning "never restart".
//
// A zero Tag reaching decideRestart unmodified would fall through its
// `!= TagExponential` arm and give up on the first failure — silently turning
// every disposition into Temporary.
func TestBackoffZeroValueIsTheBuiltInSchedule(t *testing.T) {
	got := backoffOrDefault(Backoff{})
	if got.Tag != TagExponential {
		t.Fatalf("the zero value resolved to tag %d, want Exponential(%d)", got.Tag, TagExponential)
	}
	if got.MaxRestarts != SmallInt(BackoffDefaultMaxRestarts) || got.MaxElapsed != BackoffDefaultMaxElapsed {
		t.Errorf("the zero value resolved to {%d, %v}, want the declared defaults {%d, %v}",
			got.MaxRestarts, got.MaxElapsed, BackoffDefaultMaxRestarts, BackoffDefaultMaxElapsed)
	}
	// A stated schedule is passed through unchanged, or the default would be
	// overwriting what a caller asked for.
	stated := Backoff{Tag: TagExponential, MaxRestarts: SmallInt(3), MaxElapsed: Duration(time.Minute)}
	if got := backoffOrDefault(stated); got != stated {
		t.Errorf("a stated schedule came back as %+v, want %+v", got, stated)
	}
}

// TestSupervisorClassifiesLikeTaskSpawn runs the same three bodies as a
// block's task and as a supervised task, which classify with one function
// (endingOf) under separate lifecycles, and requires the same answer.
func TestSupervisorClassifiesLikeTaskSpawn(t *testing.T) {
	for _, c := range []struct {
		name string
		body func(*Frame) Unit
		want uint8
	}{
		{"a Nomi fault is Errored", func(*Frame) Unit { Trap("boom"); return Unit{} }, TagFailed},
		{"a Go panic is Failed too", func(*Frame) Unit { panic("go-level") }, TagFailed},
		{"a clean return is Completed", func(*Frame) Unit { return Unit{} }, TagCompleted},
	} {
		t.Run(c.name, func(t *testing.T) {
			// The block path.
			blockFr := EnterScope(NewFrame(context.Background()))
			h := taskSpawn(blockFr, Site{}, c.body)
			ScopeExit(blockFr, Site{})
			blockOutcome := h.t.tag
			blockFail := h.t.fail

			// The supervisor path, under Temporary so one run settles it.
			fr, done := supervisorFixture(t)
			defer done()
			sup := newTestSupervisor(fr, 1, Duration(time.Second))
			sh := SupervisorSpawn(fr, Site{}, sup, c.body)
			if out := SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever}); out.Tag != TagFlushed {
				t.Fatalf("flush did not complete: tag %d", out.Tag)
			}

			if blockOutcome != c.want || sh.t.tag != c.want {
				t.Fatalf("block settled at %d and supervisor at %d, want %d for both", blockOutcome, sh.t.tag, c.want)
			}
			if blockFail.Tag != sh.t.fail.Tag || blockFail.Msg != sh.t.fail.Msg {
				t.Errorf("the two classifiers disagree: block {%d,%q} vs supervisor {%d,%q}",
					blockFail.Tag, blockFail.Msg, sh.t.fail.Tag, sh.t.fail.Msg)
			}
		})
	}
}

// TestSupervisorDrainSettlesAPermanentWorkerEarly is the settle check's
// demonstrated firing, read as elapsed time against the budget.
//
// A permanent worker parked on an empty inbox never finishes, so the WaitGroup
// never closes and the drain would spend its full budget on every clean
// shutdown. The settle check ends it once every running task is parked with no
// scheduled wake — which the task registry records (rt/deadlock.go).
//
// A worker sleeping rather than parked is the other case: a timer has a
// scheduled wake, so work is genuinely still coming and the budget must be
// honored in full. This test covers only the parked case.
func TestSupervisorDrainSettlesAPermanentWorkerEarly(t *testing.T) {
	fr, done := supervisorFixture(t)
	defer done()

	sup := SupervisorNewExact(fr, SmallInt(1), Duration(3*time.Second),
		Restart{Tag: TagPermanent},
		Backoff{Tag: TagExponential, MaxRestarts: SmallInt(BackoffDefaultMaxRestarts), MaxElapsed: BackoffDefaultMaxElapsed},
		GiveUp{Tag: TagReport})

	ch := newQueue(1)
	parked := make(chan struct{})
	var once sync.Once
	_ = SupervisorSpawn(fr, Site{}, sup, func(taskFr *Frame) Unit {
		once.Do(func() { close(parked) })
		// Blocks forever: nothing ever puts, and nothing closes it.
		_ = takeOpt[int64](taskFr, Site{}, ch)
		return Unit{}
	})
	<-parked
	// The park is recorded once the take has actually blocked, which is
	// after `parked` closes. A short wait rather than a synchronization point,
	// because the registry is deliberately not observable from outside rt.
	time.Sleep(20 * time.Millisecond)

	begin := time.Now()
	DrainSupervisors()
	elapsed := time.Since(begin)
	if elapsed > 2*time.Second {
		t.Errorf("the drain spent %v of a 3s budget on a worker that was parked with no scheduled wake; "+
			"the settle check did not fire", elapsed)
	}
}

// recoverTrap runs f and returns the Nomi fault it raised, or nil.
//
// Named for what it catches: a Go panic that is not an *Error is re-panicked,
// so a test using this cannot accidentally pass by swallowing an rt defect.
func recoverTrap(f func()) (err *Error) {
	defer func() {
		switch r := recover().(type) {
		case nil:
		case *Error:
			err = r
		default:
			panic(r)
		}
	}()
	f()
	return nil
}

// A drain hook runs when the drain starts, before any supervisor's grace
// period, so what takes new work stops before the wait for work already
// taken. One registered after the drain began runs at once, and an
// unregistered one never runs.
func TestOnDrain_RunsBeforeTheGracePeriod(t *testing.T) {
	ResetSupervisors()
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	sup := newTestSupervisor(fr, 1, Duration(3*time.Second))
	release := make(chan struct{})
	SupervisorSpawn(fr, Site{}, sup, func(*Frame) Unit { <-release; return Unit{} })

	hooked := make(chan struct{})
	OnDrain(func() { close(hooked); close(release) })
	unregistered := false
	OnDrain(func() { unregistered = true })()

	start := time.Now()
	DrainSupervisors()
	select {
	case <-hooked:
	default:
		t.Fatal("the drain hook did not run")
	}
	if elapsed := time.Since(start); elapsed > time.Second {
		t.Fatalf("the drain took %v: the hook ran after the grace period, not before it", elapsed)
	}
	if unregistered {
		t.Fatal("an unregistered hook ran")
	}
	late := false
	OnDrain(func() { late = true })
	if !late {
		t.Fatal("a hook registered after the drain began did not run at once")
	}
}

// A stream's queue a supervisor serves closes when the drain starts, so a
// supervised reader parked on it ends then and the drain does not wait out
// its grace period for it; a stream served once the drain has begun closes
// at once.
func TestSupervisorServe_AStreamClosesWhenTheDrainStarts(t *testing.T) {
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	sup := newTestSupervisor(fr, 2, Duration(3*time.Second))

	stream := newQueue(1)
	if !SupervisorServe(fr, Site{}, sup, Closer{}, Closer{q: stream}, func(*Frame) Unit { return Unit{} }, nil) {
		t.Fatal("the supervisor refused to serve a stream before its drain")
	}
	ended := make(chan struct{})
	SupervisorSpawn(fr, Site{}, sup, func(f *Frame) Unit {
		for takeOpt[Int](f, Site{}, stream).Tag == TagSome {
		}
		close(ended)
		return Unit{}
	})

	start := time.Now()
	DrainSupervisors()
	select {
	case <-ended:
	default:
		t.Fatal("the reader parked on the stream did not end at the drain")
	}
	if elapsed := time.Since(start); elapsed > time.Second {
		t.Fatalf("the drain took %v: it waited for the parked reader", elapsed)
	}
}

// `slept?` answers true for a sleep the drain does not cut short, ends a
// supervised task sleeping in it when the drain starts, answering false, so
// the drain does not wait out the grace period for it, and answers false at
// once after the drain began.
func TestTimerSlept_EndsAtTheDrain(t *testing.T) {
	ResetSupervisors()
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	sup := newTestSupervisor(fr, 1, Duration(3*time.Second))

	if !TimerSlept(fr, Duration(time.Millisecond)) {
		t.Fatal("a sleep before the drain answered false")
	}

	slept := make(chan bool, 1)
	asleep := make(chan struct{})
	SupervisorSpawn(fr, Site{}, sup, func(f *Frame) Unit {
		close(asleep)
		slept <- TimerSlept(f, Duration(time.Hour))
		return Unit{}
	})
	<-asleep

	start := time.Now()
	DrainSupervisors()
	select {
	case got := <-slept:
		if got {
			t.Fatal("a sleep the drain ended answered true")
		}
	default:
		t.Fatal("the task sleeping in slept? did not end at the drain")
	}
	if elapsed := time.Since(start); elapsed > time.Second {
		t.Fatalf("the drain took %v: it waited for the sleeping task", elapsed)
	}

	if TimerSlept(fr, Duration(time.Hour)) {
		t.Fatal("a sleep after the drain began answered true")
	}
}
