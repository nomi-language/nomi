package rt

import (
	"bytes"
	"context"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/nomi-language/nomi/rt/vclock"
)

// A supervised task's ended function (SupervisorSpawnWithEnd), which
// std::tasks' `Owner.serve` for a Supervisor runs. Each case runs in a
// virtual-time case, so a backoff between restarts costs no real time.

// endedEvents records, in order, what a case's bodies and ended functions
// did, from the task goroutines.
type endedEvents struct {
	mu   sync.Mutex
	seen []string
}

func (e *endedEvents) add(s string) {
	e.mu.Lock()
	e.seen = append(e.seen, s)
	e.mu.Unlock()
}

func (e *endedEvents) String() string {
	e.mu.Lock()
	defer e.mu.Unlock()
	return strings.Join(e.seen, " ")
}

// lockedDiag is a supervisor's diagnostic output, written from task
// goroutines.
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

// endedCase runs body in a virtual-time case on a boot frame whose
// diagnostics go to the returned text, and drains the case's supervisors
// at its end, inside the bubble, as a test case's end does.
func endedCase(t *testing.T, body func(fr *Frame)) string {
	t.Helper()
	ResetSupervisors()
	defer ResetSupervisors()
	var diag lockedDiag
	err := RunBubbled(vclock.RunCase, func() error {
		body(EnterBoot(NewFrame(WithDiagnosticOutput(context.Background(), &diag))))
		return nil
	}, nil)
	if err != nil {
		t.Fatalf("the case: %v", err)
	}
	return diag.String()
}

// endedSupervisor is a supervisor of one slot under restart with
// max_restarts: 1.
func endedSupervisor(fr *Frame, restart uint8) Supervisor {
	return SupervisorNewExact(fr, SmallInt(1), Duration(time.Second),
		Restart{Tag: restart},
		Backoff{Tag: TagExponential, MaxRestarts: SmallInt(1), MaxElapsed: BackoffDefaultMaxElapsed},
		GiveUp{Tag: TagReport})
}

// The ended function runs once, after the last attempt, whichever way the
// task ends for good, and never between restarts: under Transient and
// Permanent the body runs twice before it.
func TestSupervisorEnded_RunsOnceWhenTheTaskEndsForGood(t *testing.T) {
	for _, c := range []struct {
		name    string
		restart uint8
		fail    bool
		want    string
		wantTag uint8
	}{
		{"temporary, after a failure", TagTemporary, true, "body ended", TagFailed},
		{"transient, after a failure past the budget", TagTransient, true, "body body ended", TagFailed},
		{"transient, after a return", TagTransient, false, "body ended", TagCompleted},
		{"permanent, after a return past the budget", TagPermanent, false, "body body ended", TagFailed},
	} {
		t.Run(c.name, func(t *testing.T) {
			var events endedEvents
			var tag uint8
			endedCase(t, func(fr *Frame) {
				sup := endedSupervisor(fr, c.restart)
				h := SupervisorSpawnWithEnd(fr, Site{}, sup, func(*Frame) Unit {
					events.add("body")
					if c.fail {
						Trap("deliberate")
					}
					return Unit{}
				}, func(*Frame) Unit {
					events.add("ended")
					return Unit{}
				})
				SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever})
				tag = h.t.tag
			})
			if got := events.String(); got != c.want {
				t.Errorf("the task ran %q, want %q", got, c.want)
			}
			if tag != c.wantTag {
				t.Errorf("the handle settled at tag %d, want %d", tag, c.wantTag)
			}
		})
	}
}

// A canceled task does not run its ended function: canceled by
// `Task.cancel` while its body runs, while it waits out a backoff, or by
// the drain at the case's end.
func TestSupervisorEnded_NotRunForACanceledTask(t *testing.T) {
	for _, c := range []struct {
		name string
		run  func(fr *Frame, sup Supervisor, ended func(*Frame) Unit)
	}{
		{"canceled while its body runs", func(fr *Frame, sup Supervisor, ended func(*Frame) Unit) {
			entered := make(chan struct{})
			h := SupervisorSpawnWithEnd(fr, Site{}, sup, func(taskFr *Frame) Unit {
				close(entered)
				TimerSleep(taskFr, Duration(time.Hour))
				return Unit{}
			}, ended)
			<-entered
			TaskCancel(h)
			SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever})
		}},
		{"canceled while it waits to restart", func(fr *Frame, sup Supervisor, ended func(*Frame) Unit) {
			failed := make(chan struct{})
			h := SupervisorSpawnWithEnd(fr, Site{}, sup, func(*Frame) Unit {
				close(failed)
				Trap("deliberate")
				return Unit{}
			}, ended)
			<-failed
			TimerSleep(fr, Duration(100*time.Millisecond))
			TaskCancel(h)
			SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever})
		}},
		{"canceled by the drain", func(fr *Frame, sup Supervisor, ended func(*Frame) Unit) {
			_ = SupervisorSpawnWithEnd(fr, Site{}, sup, func(taskFr *Frame) Unit {
				TimerSleep(taskFr, Duration(time.Hour))
				return Unit{}
			}, ended)
		}},
	} {
		t.Run(c.name, func(t *testing.T) {
			var events endedEvents
			endedCase(t, func(fr *Frame) {
				c.run(fr, endedSupervisor(fr, TagTransient), func(*Frame) Unit {
					events.add("ended")
					return Unit{}
				})
			})
			if got := events.String(); got != "" {
				t.Errorf("a canceled task ran %q", got)
			}
		})
	}
}

// The ended function runs after the task has let its `max_running` slot
// go: under a supervisor of one slot, the first task's ended function
// waits for the second task, which can run only once the slot is free.
func TestSupervisorEnded_HoldsNoSlot(t *testing.T) {
	var out FlushOutcome
	endedCase(t, func(fr *Frame) {
		sup := endedSupervisor(fr, TagTemporary)
		started, release := make(chan struct{}), make(chan struct{})
		var once sync.Once
		_ = SupervisorSpawnWithEnd(fr, Site{}, sup, func(*Frame) Unit {
			close(started)
			return Unit{}
		}, func(*Frame) Unit {
			<-release
			return Unit{}
		})
		// The first task has the slot before the second asks for it.
		<-started
		_ = SupervisorSpawn(fr, Site{}, sup, func(*Frame) Unit {
			once.Do(func() { close(release) })
			return Unit{}
		})
		out = SupervisorFlushBounded(fr, sup, Wait{Tag: TagUpTo, UpTo: Duration(time.Minute)})
		// Let a first task stuck on the slot end before the drain.
		once.Do(func() { close(release) })
	})
	if out.Tag != TagFlushed {
		t.Errorf("the flush answered tag %d, want Flushed(%d): the ended function held the slot the second task needed", out.Tag, TagFlushed)
	}
}

// A task counts as unfinished from the spawn's return until its last
// attempt has let its slot go, and has left the count when its ended
// function runs: a run that tells another task its slot is free in ended
// is never read as still going. A restart keeps it counted.
func TestSupervisorEnded_RunsAfterTheTaskLeavesTheUnfinishedCount(t *testing.T) {
	var seen []int64
	endedCase(t, func(fr *Frame) {
		sup := endedSupervisor(fr, TagTransient)
		attempts := 0
		failedOnce, release := make(chan struct{}), make(chan struct{})
		_ = SupervisorSpawnWithEnd(fr, Site{}, sup, func(*Frame) Unit {
			attempts++
			if attempts == 1 {
				close(failedOnce)
				Trap("deliberate")
			}
			<-release
			return Unit{}
		}, func(*Frame) Unit {
			seen = append(seen, SupervisorUnfinished(sup))
			return Unit{}
		})
		seen = append(seen, SupervisorUnfinished(sup))
		<-failedOnce
		// Past the first attempt's failure, waiting out its backoff.
		TimerSleep(fr, Duration(100*time.Millisecond))
		seen = append(seen, SupervisorUnfinished(sup))
		close(release)
		SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever})
		seen = append(seen, SupervisorUnfinished(sup))
	})
	// At the spawn's return, during the backoff, in ended, after the flush.
	if want := []int64{1, 1, 0, 0}; !slices.Equal(seen, want) {
		t.Errorf("the unfinished count read %v, want %v", seen, want)
	}
}

// A trap in the ended function is reported on the supervisor's
// diagnostic output, leaves the handle as the body left it, and takes
// nothing else down: the supervisor runs the next task.
func TestSupervisorEnded_ATrapInItIsReportedAndContained(t *testing.T) {
	var tag uint8
	var after bool
	diag := endedCase(t, func(fr *Frame) {
		sup := endedSupervisor(fr, TagTemporary)
		h := SupervisorSpawnWithEnd(fr, Site{}, sup, func(*Frame) Unit { return Unit{} }, func(*Frame) Unit {
			Trap("the end broke")
			return Unit{}
		})
		SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever})
		tag = h.t.tag
		_ = SupervisorSpawn(fr, Site{}, sup, func(*Frame) Unit {
			after = true
			return Unit{}
		})
		SupervisorFlushBounded(fr, sup, Wait{Tag: TagForever})
	})
	if !strings.Contains(diag, "after it ended: the end broke") {
		t.Errorf("the trap was not reported; the diagnostic output reads %q", diag)
	}
	if tag != TagCompleted {
		t.Errorf("the handle settled at tag %d, want Completed(%d): the body returned", tag, TagCompleted)
	}
	if !after {
		t.Error("the supervisor ran no task after the trap in an ended function")
	}
}
