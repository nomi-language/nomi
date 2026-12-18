package rt

import (
	"context"
	"strings"
	"sync"
	"testing"
	"testing/synctest"
	"time"
)

// The task registry's deadlock report (package doc, "Deadlock"): each shape
// of deadlock is reported to its main line with every task's wait, each wait
// that something outside the tasks could end is not reported while it could,
// and tasks handing off at speed are never reported.

// at is a Site in a test's program, p.nomi.
func at(line int) Site { return Site{File: "p.nomi", Line: line} }

// mainRun is a main line running body on a goroutine of its own.
type mainRun struct {
	fr    *Frame
	ended chan *Error
}

// settleRegistry waits for the tasks earlier tests left to end: a record
// with no main line, or one still running, stops every report.
func settleRegistry(t *testing.T) {
	t.Helper()
	for range 10000 {
		tasks.mu.Lock()
		empty := tasks.first == nil
		tasks.mu.Unlock()
		if empty {
			return
		}
		time.Sleep(time.Millisecond)
	}
	t.Fatal("tasks of an earlier test are still recorded")
}

// startMainLine runs body as a main line named main.
func startMainLine(t *testing.T, body func(fr *Frame)) *mainRun {
	t.Helper()
	settleRegistry(t)
	fr := NewFrame(context.Background())
	end := MainLine(fr, "main")
	r := &mainRun{fr: fr, ended: make(chan *Error, 1)}
	go func() {
		defer end()
		r.ended <- recoverFault(func() { body(fr) })
	}()
	return r
}

// fault is what the main line ended with. A main line still waiting long
// after it should have ended is a report that never came, so the guard
// fails the test rather than hanging it.
func (r *mainRun) fault(t *testing.T) *Error {
	t.Helper()
	select {
	case err := <-r.ended:
		return err
	case <-time.After(30 * time.Second):
		t.Fatal("the main line still waits: no deadlock was reported")
		return nil
	}
}

// waitsNow waits until the main line is blocked with no record running,
// and answers whether it is still waiting, unreported.
func (r *mainRun) waitsNow(t *testing.T) bool {
	t.Helper()
	for range 10000 {
		tasks.mu.Lock()
		still := r.fr.task.blocked && tasks.running == 0
		tasks.mu.Unlock()
		if still {
			return r.fr.task.deadlock == ""
		}
		time.Sleep(time.Millisecond)
	}
	t.Fatal("the main line never blocked")
	return false
}

func reportOf(t *testing.T, err *Error) string {
	t.Helper()
	if err == nil {
		t.Fatal("the main line ended with no fault")
	}
	return err.Msg
}

func wantReport(t *testing.T, got string, lines ...string) {
	t.Helper()
	want := DeadlockText + "\n  " + strings.Join(lines, "\n  ")
	if got != want {
		t.Errorf("the report is\n%s\nwant\n%s", got, want)
	}
}

// A main line alone on a queue nobody puts on.
func TestDeadlock_ATakeNobodyPutsOnIsReported(t *testing.T) {
	r := startMainLine(t, func(fr *Frame) {
		ch := newQueue(0)
		takeOpt[int64](fr, at(9), ch)
	})
	wantReport(t, reportOf(t, r.fault(t)), "main waits for a stream's next value at p.nomi:9")
}

// A put nobody takes.
func TestDeadlock_APutNobodyTakesIsReported(t *testing.T) {
	r := startMainLine(t, func(fr *Frame) {
		ch := newQueue(1)
		testPut(fr, at(3), ch, int64(1))
		testPut(fr, at(4), ch, int64(2))
	})
	wantReport(t, reportOf(t, r.fault(t)), "main waits for room in a stream's buffer at p.nomi:4")
}

// The pipeline whose last queue nobody closes: the consumer waits for a
// value, and the main line waits for the consumer.
func TestDeadlock_AConsumerOfAQueueNobodyClosesIsReported(t *testing.T) {
	r := startMainLine(t, func(fr *Frame) {
		scope := EnterScope(fr)
		defer ScopeExit(scope, at(20))
		cooked := newQueue(4)
		producer := taskSpawn(scope, at(21), func(tf *Frame) Unit {
			for i := range int64(3) {
				testPut(tf, at(11), cooked, i)
			}
			return Unit{}
		})
		consumer := taskSpawn(scope, at(22), func(tf *Frame) int64 {
			sum := int64(0)
			for {
				got := takeOpt[int64](tf, at(15), cooked)
				if got.Tag != TagSome {
					return sum
				}
				sum += got.Some
			}
		})
		TaskAwait(scope, at(23), producer)
		TaskAwait(scope, at(24), consumer)
	})
	wantReport(t, reportOf(t, r.fault(t)),
		"main waits for a task to end at p.nomi:24",
		"the task spawned at p.nomi:22 waits for a stream's next value at p.nomi:15")
}

// A task traps before it reports, and its collector waits for the report.
func TestDeadlock_ACollectorOfATrappedTaskIsReported(t *testing.T) {
	r := startMainLine(t, func(fr *Frame) {
		scope := EnterScope(fr)
		defer ScopeExit(scope, at(30))
		done := newQueue(4)
		for _, n := range []int64{1, 2, 3} {
			_ = taskSpawn(scope, at(31), func(tf *Frame) Unit {
				if n == 2 {
					Trap("line 12: found nothing")
				}
				testPut(tf, at(40), done, n)
				return Unit{}
			})
		}
		for line := 32; line <= 34; line++ {
			takeOpt[int64](scope, at(line), done)
		}
	})
	wantReport(t, reportOf(t, r.fault(t)), "main waits for a stream's next value at p.nomi:34")
}

// A pool's task waiting for a `max_running` slot its sibling never gives
// back.
func TestDeadlock_ATaskWaitingForASlotIsReported(t *testing.T) {
	ResetSupervisors()
	defer ResetSupervisors()
	r := startMainLine(t, func(fr *Frame) {
		pool := newTestPool(EnterBoot(fr), 1, Duration(time.Second))
		never := newQueue(0)
		var handles []Task[Unit]
		for range 2 {
			handles = append(handles, TaskPoolSpawn(fr, at(51), pool, func(tf *Frame) Unit {
				takeOpt[int64](tf, at(60), never)
				return Unit{}
			}))
		}
		TaskAwait(fr, at(52), handles[1])
	})
	err := reportOf(t, r.fault(t))
	for _, line := range []string{
		"main waits for a task to end at p.nomi:52",
		"the supervised task spawned at p.nomi:51 waits for a stream's next value at p.nomi:60",
		"the supervised task spawned at p.nomi:51 waits for a max_running slot at p.nomi:51",
	} {
		if !strings.Contains(err, "\n  "+line) {
			t.Errorf("the report has no line %q:\n%s", line, err)
		}
	}
}

// A task waiting for a `once` another task forces, while that force waits
// on a queue nobody puts on.
func TestDeadlock_ATaskWaitingForAOnceIsReported(t *testing.T) {
	r := startMainLine(t, func(fr *Frame) {
		scope := EnterScope(fr)
		defer ScopeExit(scope, at(70))
		never := newQueue(0)
		cell := NewOnceCell[int64]("config")
		forcing := make(chan struct{})
		rhs := func(rf *Frame) int64 {
			close(forcing)
			return takeOpt[int64](rf, at(80), never).Some
		}
		first := taskSpawn(scope, at(71), func(tf *Frame) int64 { return cell.Get(tf, at(81), rhs) })
		<-forcing
		second := taskSpawn(scope, at(72), func(tf *Frame) int64 { return cell.Get(tf, at(82), rhs) })
		TaskAwait(scope, at(73), first)
		TaskAwait(scope, at(74), second)
	})
	wantReport(t, reportOf(t, r.fault(t)),
		"main waits for a task to end at p.nomi:73",
		"the task spawned at p.nomi:71 waits for a stream's next value at p.nomi:80",
		"the task spawned at p.nomi:72 waits for a once value another task is computing at p.nomi:82")
}

// Every kind of wait reads in a report: waitKind is the closed set, and a
// kind with no text would leave its line blank.
func TestDeadlock_EveryWaitKindReads(t *testing.T) {
	seen := map[string]waitKind{}
	for k := waitKind(1); k < waitKinds; k++ {
		text := k.text()
		if text == "" {
			t.Errorf("wait kind %d has no text", k)
		}
		if other, dup := seen[text]; dup {
			t.Errorf("wait kinds %d and %d read the same: %q", other, k, text)
		}
		seen[text] = k
	}
}

// Under a virtual clock the registry reports the deadlock before the bubble
// finds every goroutine blocked, with the same waits.
func TestDeadlock_UnderAVirtualClockIsReported(t *testing.T) {
	settleRegistry(t)
	synctest.Test(t, func(t *testing.T) {
		fr := NewFrame(context.Background())
		end := MainLine(fr, "the test")
		defer end()
		err := recoverFault(func() {
			ch := newQueue(0)
			takeOpt[int64](fr, at(5), ch)
		})
		wantReport(t, reportOf(t, err), "the test waits for a stream's next value at p.nomi:5")
	})
}

// A wait under a deadline could end: nothing is reported, and the deadline
// stops the wait when it passes.
func TestDeadlock_AWaitUnderADeadlineIsNotReported(t *testing.T) {
	settleRegistry(t)
	synctest.Test(t, func(t *testing.T) {
		ctx, cancel := context.WithTimeout(context.Background(), time.Hour)
		defer cancel()
		fr := NewFrame(ctx)
		end := MainLine(fr, "the test")
		defer end()
		err := recoverFault(func() {
			scope := EnterScope(fr)
			defer ScopeExit(scope, at(4))
			ch := newQueue(0)
			h := taskSpawn(scope, at(5), func(tf *Frame) Option[int64] { return takeOpt[int64](tf, at(6), ch) })
			TaskOutcomeOf(scope, at(7), h)
		})
		if err == nil || strings.HasPrefix(err.Msg, DeadlockText) {
			t.Fatalf("a wait under a deadline ended with %v, want the deadline's cancellation", err)
		}
	})
}

// A stream's queue a supervisor serves could close: the drain closes it, so
// nothing is reported while the main line waits on it, and the drain's close
// ends the wait. The queue is listed with no task, as SupervisorServe lists
// it, since the registry this test reads must hold no task but the main
// line.
func TestDeadlock_AQueueTheDrainClosesIsNotReported(t *testing.T) {
	ResetSupervisors()
	defer ResetSupervisors()
	ch := newQueue(1)
	supervisors().served.start(ch, false, nil, func(*server) bool { return true })
	var got Option[int64]
	r := startMainLine(t, func(fr *Frame) {
		got = takeOpt[int64](fr, at(9), ch)
	})
	if !r.waitsNow(t) {
		t.Fatal("a wait on a queue the drain closes was reported")
	}
	DrainSupervisors()
	if err := r.fault(t); err != nil {
		t.Fatalf("the main line faulted: %s", err.Msg)
	}
	if got.Tag != TagNone {
		t.Errorf("the drained queue answered %v, want None", got)
	}
}

// A task in a call into Go runs: nothing is reported while it is there, and
// the value it puts once it returns ends the main line's wait.
func TestDeadlock_ATaskInACallIntoGoIsNotReported(t *testing.T) {
	gate := make(chan struct{})
	var got Option[int64]
	r := startMainLine(t, func(fr *Frame) {
		scope := EnterScope(fr)
		defer ScopeExit(scope, at(2))
		ch := newQueue(0)
		h := taskSpawn(scope, at(3), func(tf *Frame) Unit {
			<-gate // a host function waiting on the outside world
			testPut(tf, at(5), ch, int64(7))
			return Unit{}
		})
		got = takeOpt[int64](scope, at(6), ch)
		TaskAwait(scope, at(7), h)
	})
	for range 10000 {
		tasks.mu.Lock()
		blocked := r.fr.task.blocked
		running := tasks.running
		tasks.mu.Unlock()
		if blocked {
			if running != 1 {
				t.Fatalf("with the task in Go, %d records run, want 1", running)
			}
			break
		}
		time.Sleep(time.Millisecond)
	}
	close(gate)
	if err := r.fault(t); err != nil {
		t.Fatalf("the main line faulted: %s", err.Msg)
	}
	if got.Tag != TagSome || got.Some != 7 {
		t.Errorf("the main line took %v, want Some(7)", got)
	}
}

// While a wake source outside the tasks is armed (a drain) nothing is
// reported, and once it is disarmed the deadlock is.
func TestDeadlock_NothingIsReportedWhileASourceIsArmed(t *testing.T) {
	tasks.arm()
	disarmed := false
	defer func() {
		if !disarmed {
			tasks.disarm()
		}
	}()
	r := startMainLine(t, func(fr *Frame) {
		ch := newQueue(0)
		takeOpt[int64](fr, at(3), ch)
	})
	if !r.waitsNow(t) {
		t.Fatal("a deadlock was reported while a drain ran")
	}
	disarmed = true
	tasks.disarm()
	wantReport(t, reportOf(t, r.fault(t)), "main waits for a stream's next value at p.nomi:3")
}

// The false-report guard: putters and takers hand off over a queue with no
// buffer and a buffered one by turns, many times over, each side blocking
// and waking the other, and the registry never reports.
func TestDeadlock_HandOffsAtSpeedAreNeverReported(t *testing.T) {
	const pairs, each = 8, 2000
	var mu sync.Mutex
	sum := int64(0)
	r := startMainLine(t, func(fr *Frame) {
		scope := EnterScope(fr)
		defer ScopeExit(scope, at(1))
		rendezvous := newQueue(0)
		buffered := newQueue(2)
		var putters, takers []Task[Unit]
		for range pairs {
			putters = append(putters, taskSpawn(scope, at(2), func(tf *Frame) Unit {
				for i := range int64(each) {
					if i%2 == 0 {
						testPut(tf, at(3), rendezvous, int64(1))
					} else {
						testPut(tf, at(4), buffered, int64(1))
					}
				}
				return Unit{}
			}))
			takers = append(takers, taskSpawn(scope, at(5), func(tf *Frame) Unit {
				for i := range each {
					from := rendezvous
					if i%2 == 1 {
						from = buffered
					}
					got, _ := testTake(tf, at(6), from)
					mu.Lock()
					sum += got.(int64)
					mu.Unlock()
				}
				return Unit{}
			}))
		}
		for _, h := range putters {
			TaskAwait(scope, at(7), h)
		}
		for _, h := range takers {
			TaskAwait(scope, at(8), h)
		}
	})
	if err := r.fault(t); err != nil {
		t.Fatalf("hand-offs were reported: %s", err.Msg)
	}
	if want := int64(pairs * each); sum != want {
		t.Errorf("the takers took %d values, want %d", sum, want)
	}
}

// A record two goroutines wait on at once leaves the registry unsure, and
// it reports nothing again.
func TestDeadlock_ARecordWaitedOnTwiceStopsReports(t *testing.T) {
	settleRegistry(t)
	defer func() {
		tasks.mu.Lock()
		tasks.unsure = false
		tasks.mu.Unlock()
	}()
	fr := NewFrame(context.Background())
	end := MainLine(fr, "main")
	defer end()
	fr.task.busy.Store(true)
	p := parkerOf(fr)
	if p.rec != nil {
		t.Fatal("a second wait on a busy record was recorded")
	}
	tasks.mu.Lock()
	unsure := tasks.unsure
	tasks.mu.Unlock()
	if !unsure {
		t.Error("the registry still trusts a record two goroutines wait on")
	}
	fr.task.busy.Store(false)
}
