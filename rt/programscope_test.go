package rt

import (
	"bytes"
	"context"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/nomi-language/nomi/rt/vclock"
)

// The program's scope (programscope.go): what runs on it, how it reports a
// failure, and how it shuts down.
//
// The scope is package-level (the file header, "The scope is process-wide"),
// so what one test starts is still live in the next. programFixture resets on
// entry and on exit: on exit so the next test starts clean, and on entry so a
// test that runs after one which failed mid-drain does not read its scope. A
// test that waits out a time budget runs in programCase, on a virtual clock.

// programFixture returns a frame and a cleanup that drains.
func programFixture(t *testing.T) (*Frame, func()) {
	t.Helper()
	ResetProgram()
	return NewFrame(context.Background()), ResetProgram
}

// lockedDiag is a program's diagnostic output, written from task goroutines.
type lockedDiag struct {
	mu  sync.Mutex
	buf bytes.Buffer
}

func (d *lockedDiag) Write(p []byte) (int, error) {
	d.mu.Lock()
	defer d.mu.Unlock()
	return d.buf.Write(p)
}

func (d *lockedDiag) String() string {
	d.mu.Lock()
	defer d.mu.Unlock()
	return d.buf.String()
}

// programCase runs body in a virtual-time case, on a frame whose diagnostics
// go to the returned text, and drains the program's scope at its end, inside
// the bubble, as a test case's end does.
func programCase(t *testing.T, body func(fr *Frame)) string {
	t.Helper()
	ResetProgram()
	defer ResetProgram()
	var diag lockedDiag
	err := RunBubbled(vclock.RunCase, func() error {
		body(NewFrame(WithDiagnosticOutput(context.Background(), &diag)))
		return nil
	}, nil)
	if err != nil {
		t.Fatalf("the case: %v", err)
	}
	return diag.String()
}

// TestProgramScope_AFailureIsReportedAndTheNextTaskRuns: a task that traps
// is reported once on the diagnostic output of the program that spawned it,
// settles Failed and does not run again, and the scope runs the next task.
func TestProgramScope_AFailureIsReportedAndTheNextTaskRuns(t *testing.T) {
	var runs int
	var failed, next Task[Unit]
	diag := programCase(t, func(fr *Frame) {
		scope := TaskScopeOfProgram()
		failed = TaskScopeSpawn(fr, Site{}, scope, func(*Frame) Unit {
			runs++
			Trap("deliberate")
			return Unit{}
		})
		TaskScopeFlush(fr, scope)
		TimerSleep(fr, Duration(time.Hour))
		next = TaskScopeSpawn(fr, Site{}, scope, func(*Frame) Unit { return Unit{} })
		TaskScopeFlush(fr, scope)
	})
	if runs != 1 || failed.t.tag != TagFailed {
		t.Errorf("the failing task ran %d times and settled at tag %d, want once and Failed (%d)", runs, failed.t.tag, TagFailed)
	}
	if next.t.tag != TagCompleted {
		t.Errorf("the next task settled at tag %d, want Completed (%d)", next.t.tag, TagCompleted)
	}
	if want := "nomi: background task trapped: deliberate\n"; diag != want {
		t.Errorf("the diagnostic output reads %q, want %q", diag, want)
	}
}

// TestProgramScope_ACanceledTaskIsNotAFailure: `Task.cancel` on a background
// task settles it Canceled, and nothing is reported.
func TestProgramScope_ACanceledTaskIsNotAFailure(t *testing.T) {
	var got Outcome[Unit]
	diag := programCase(t, func(fr *Frame) {
		entered := make(chan struct{})
		h := TaskScopeSpawn(fr, Site{}, TaskScopeOfProgram(), func(taskFr *Frame) Unit {
			close(entered)
			TimerSleep(taskFr, Duration(time.Hour))
			return Unit{}
		})
		<-entered
		TaskCancel(h)
		got = TaskOutcomeOf(fr, Site{}, h)
	})
	if got.Tag != TagCanceled {
		t.Errorf("outcome is tag %d, want Canceled (%d)", got.Tag, TagCanceled)
	}
	if diag != "" {
		t.Errorf("a canceled task was reported: %q", diag)
	}
}

// TestProgramScope_TheEndedFunction: a served task's ended function
// (TaskScopeServe) runs once after the body returns or fails, not when the
// drain cancels the task, and a trap in it is reported and goes no further.
func TestProgramScope_TheEndedFunction(t *testing.T) {
	for _, c := range []struct {
		name  string
		body  func(*Frame) Unit
		traps bool
		runs  int
		diag  string
	}{
		{"after a return", func(*Frame) Unit { return Unit{} }, false, 1, ""},
		{"after a failure", func(*Frame) Unit { Trap("deliberate"); return Unit{} }, false, 1,
			"nomi: background task trapped: deliberate\n"},
		{"not after the drain's cancel", func(f *Frame) Unit { TimerSleep(f, Duration(time.Hour)); return Unit{} }, false, 0, ""},
		{"a trap in it", func(*Frame) Unit { return Unit{} }, true, 1,
			"nomi: background task trapped: the end broke\n"},
	} {
		t.Run(c.name, func(t *testing.T) {
			runs := 0
			diag := programCase(t, func(fr *Frame) {
				if !TaskScopeServe(fr, Site{}, TaskScopeOfProgram(), Closer{q: newQueue(1)}, c.body, func(*Frame) Unit {
					runs++
					if c.traps {
						Trap("the end broke")
					}
					return Unit{}
				}) {
					t.Error("the program's scope refused to serve a stream")
				}
				DrainProgram()
			})
			if runs != c.runs {
				t.Errorf("the ended function ran %d times, want %d", runs, c.runs)
			}
			if diag != c.diag {
				t.Errorf("the diagnostic output reads %q, want %q", diag, c.diag)
			}
		})
	}
}

// TestDrain_WaitsFiveSecondsAndThenCancels: the drain lets a background task
// run for shutdownWait. One that sleeps less finishes its work, since the
// drain does not cancel first, and one that sleeps longer is canceled when
// the wait runs out.
func TestDrain_WaitsFiveSecondsAndThenCancels(t *testing.T) {
	for _, c := range []struct {
		name     string
		sleeps   time.Duration
		finishes bool
		takes    time.Duration
	}{
		{"work within the wait", 4 * time.Second, true, 4 * time.Second},
		{"work past the wait", time.Hour, false, 5 * time.Second},
	} {
		t.Run(c.name, func(t *testing.T) {
			finished := false
			var took time.Duration
			programCase(t, func(fr *Frame) {
				_ = TaskScopeSpawn(fr, Site{}, TaskScopeOfProgram(), func(taskFr *Frame) Unit {
					TimerSleep(taskFr, Duration(c.sleeps))
					finished = true
					return Unit{}
				})
				begin := time.Now()
				DrainProgram()
				took = time.Since(begin)
			})
			if finished != c.finishes {
				t.Errorf("the task finished: %v, want %v", finished, c.finishes)
			}
			if took != c.takes {
				t.Errorf("the drain took %v, want %v", took, c.takes)
			}
		})
	}
}

// TestProgramScope_SpawnAndFlushRunTheWork is the control for everything
// below: if this fails, no other test here is measuring what its name says.
func TestProgramScope_SpawnAndFlushRunTheWork(t *testing.T) {
	fr, done := programFixture(t)
	defer done()

	scope := TaskScopeOfProgram()
	var ran atomic.Int64
	for range 5 {
		_ = TaskScopeSpawn(fr, Site{}, scope, func(*Frame) Unit {
			ran.Add(1)
			return Unit{}
		})
	}
	TaskScopeFlush(fr, scope)
	if got := ran.Load(); got != 5 {
		t.Errorf("%d of 5 tasks ran by the time flush returned; flush is not waiting for enrolled work", got)
	}
}

type spawnersValueKey struct{}

// A background task reads what the machine put on the spawning frame's
// context (its locale data, message tables, streams and files), and its
// lifetime stays the program's: ending the spawner's context does not
// stop it. A task that lost the values read empty locale data in a built
// executable, and every date a request handler wrote came out in root's
// patterns.
func TestBackgroundTaskReadsTheSpawnersContextValues(t *testing.T) {
	fr, done := programFixture(t)
	defer done()
	scope := TaskScopeOfProgram()

	spawnCtx, cancel := context.WithCancel(context.WithValue(context.Background(), spawnersValueKey{}, "machine data"))
	spawner := NewFrame(spawnCtx)
	cancel()
	var got any
	var stopped bool
	_ = TaskScopeSpawn(spawner, Site{}, scope, func(taskFr *Frame) Unit {
		got = taskFr.Context().Value(spawnersValueKey{})
		stopped = taskFr.Context().Err() != nil
		return Unit{}
	})
	TaskScopeFlush(fr, scope)
	if got != "machine data" {
		t.Errorf("the task's context reads %v for the spawner's value, want %q", got, "machine data")
	}
	if stopped {
		t.Error("the task stopped because the spawner's context ended; its lifetime is the program's")
	}
}

// flushNow reports whether no ordinary task of the program's scope is
// outstanding, stopping none: the wait the drain's grace period makes, given
// up on at once.
func flushNow(fr *Frame) bool {
	w := wait{ctx: fr.ctx, timed: true, afterWon: 1}
	return waitLatches(fr, w, &program().ordinary) == 0
}

// TestProgramScopeGrace_AnActorAloneIsNoWork: a scope whose only task is
// an actor, open and waiting on its inbox, has no ordinary task for the
// drain's grace period to wait for. The actor runs until the drain closes
// its inbox, so a grace period that waited for it would always run out.
func TestProgramScopeGrace_AnActorAloneIsNoWork(t *testing.T) {
	fr, done := programFixture(t)
	defer done()
	scope := TaskScopeOfProgram()

	var log closeLog
	actor := serveActor(t, fr, scope, "actor", &log, nil, nil)

	if !flushNow(fr) {
		t.Fatalf("a scope holding only an actor has ordinary work")
	}
	if actor.ended() || actor.inbox.isClosed() {
		t.Error("the wait ended the actor; it stops nothing")
	}
}

// TestProgramScopeGrace_AnActorsHelperIsNoWork: a helper served under an
// actor (`ConcurrentScope.serve` on `Actor.as_scope`) closes with the actor, so
// it is no ordinary work either.
func TestProgramScopeGrace_AnActorsHelperIsNoWork(t *testing.T) {
	fr, done := programFixture(t)
	defer done()
	scope := TaskScopeOfProgram()

	var log closeLog
	pool := serveActor(t, fr, scope, "pool", &log, nil, nil)
	link := serveUnder(t, fr, scope, pool.closer(), "link", &log, nil, nil)

	if !flushNow(fr) {
		t.Fatalf("a scope holding an actor and its helper has ordinary work")
	}
	if link.ended() || pool.ended() {
		t.Error("the wait ended the actor or its helper; it stops nothing")
	}
}

// TestTaskScopeFlush_WaitsForATaskThatCallsAnActor: a flush waits for a task
// that is running and calls an actor of the same scope. While the
// task runs, a flush given up on stops nothing; the task then calls the
// actor, is answered and ends, and a flush returns with the call answered.
// Every step is ordered by an event the task or the test sends.
func TestTaskScopeFlush_WaitsForATaskThatCallsAnActor(t *testing.T) {
	fr, done := programFixture(t)
	defer done()
	scope := TaskScopeOfProgram()

	var log closeLog
	actor := serveActor(t, fr, scope, "actor", &log, func(f *Frame, v any) {
		testPut(f, Site{}, v.(*queue), int64(1))
	}, nil)

	running := make(chan struct{})
	release := make(chan struct{})
	answered := false
	_ = TaskScopeSpawn(fr, Site{}, scope, func(f *Frame) Unit {
		close(running)
		<-release
		reply := newQueue(1)
		if testPut(f, Site{}, actor.inbox, reply) {
			_, answered = testTake(f, Site{}, reply)
		}
		return Unit{}
	})

	<-running
	if flushNow(fr) {
		t.Fatalf("a flush while a task runs waits for nothing")
	}
	close(release)
	TaskScopeFlush(fr, scope)
	if !answered {
		t.Error("flush returned before the task's call to the actor was answered")
	}
	if actor.ended() {
		t.Error("the flush ended the actor; a flush stops nothing")
	}
}

// TestProgramScope_ClassifiesLikeABlock runs the same three bodies as a
// block's task and as a background task, which classify with one function
// (endingOf) under separate lifecycles, and requires the same answer.
func TestProgramScope_ClassifiesLikeABlock(t *testing.T) {
	for _, c := range []struct {
		name string
		body func(*Frame) Unit
		want uint8
	}{
		{"a Nomi fault is Trapped", func(*Frame) Unit { Trap("boom"); return Unit{} }, TagFailed},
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

			// The program's path.
			fr, done := programFixture(t)
			defer done()
			scope := TaskScopeOfProgram()
			sh := TaskScopeSpawn(fr, Site{}, scope, c.body)
			TaskScopeFlush(fr, scope)

			if blockOutcome != c.want || sh.t.tag != c.want {
				t.Fatalf("block settled at %d and the program's scope at %d, want %d for both", blockOutcome, sh.t.tag, c.want)
			}
			if blockFail.Tag != sh.t.fail.Tag || blockFail.Msg != sh.t.fail.Msg {
				t.Errorf("the two classifiers disagree: block {%d,%q} vs program {%d,%q}",
					blockFail.Tag, blockFail.Msg, sh.t.fail.Tag, sh.t.fail.Msg)
			}
		})
	}
}

// A drain hook runs when the drain starts, before the grace
// period, so what takes new work stops before the wait for work already
// taken. One registered after the drain began runs at once, and an
// unregistered one never runs.
func TestOnDrain_RunsBeforeTheGracePeriod(t *testing.T) {
	ResetProgram()
	fr, cleanup := programFixture(t)
	defer cleanup()
	scope := TaskScopeOfProgram()
	release := make(chan struct{})
	TaskScopeSpawn(fr, Site{}, scope, func(*Frame) Unit { <-release; return Unit{} })

	hooked := make(chan struct{})
	OnDrain(func() { close(hooked); close(release) })
	unregistered := false
	OnDrain(func() { unregistered = true })()

	start := time.Now()
	DrainProgram()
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

// A stream's queue the program serves closes when the drain starts, so a
// background reader parked on it ends then and the drain does not wait out
// its grace period for it; a stream served once the drain has begun closes
// at once.
func TestProgramScopeServe_AStreamClosesWhenTheDrainStarts(t *testing.T) {
	fr, cleanup := programFixture(t)
	defer cleanup()
	scope := TaskScopeOfProgram()

	stream := newQueue(1)
	// The served task runs until the queue closes: one that ended before the
	// drain would leave the drain nothing to close.
	produce := func(f *Frame) Unit {
		takeOpt[Int](f, Site{}, stream)
		return Unit{}
	}
	if !TaskScopeServe(fr, Site{}, scope, Closer{q: stream}, produce, nil) {
		t.Fatal("the program's scope refused to serve a stream before its drain")
	}
	ended := make(chan struct{})
	TaskScopeSpawn(fr, Site{}, scope, func(f *Frame) Unit {
		for takeOpt[Int](f, Site{}, stream).Tag == TagSome {
		}
		close(ended)
		return Unit{}
	})

	start := time.Now()
	DrainProgram()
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
// background task sleeping in it when the drain starts, answering false, so
// the drain does not wait out the grace period for it, and answers false at
// once after the drain began.
func TestTimerSlept_EndsAtTheDrain(t *testing.T) {
	ResetProgram()
	fr, cleanup := programFixture(t)
	defer cleanup()
	scope := TaskScopeOfProgram()

	if !TimerSlept(fr, Duration(time.Millisecond)) {
		t.Fatal("a sleep before the drain answered false")
	}

	slept := make(chan bool, 1)
	asleep := make(chan struct{})
	TaskScopeSpawn(fr, Site{}, scope, func(f *Frame) Unit {
		close(asleep)
		slept <- TimerSlept(f, Duration(time.Hour))
		return Unit{}
	})
	<-asleep

	start := time.Now()
	DrainProgram()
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
