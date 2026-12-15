package rt

import (
	"strings"
	"sync/atomic"
	"testing"
	"testing/synctest"
	"time"
)

// A supervisor's `max_running` slots are its ordinary tasks' (runInSlot):
// an actor's task, an agent's among them, takes none, before or after a
// restart, and a task spawned on `Actor.owner` takes one like any task.
// Each case runs in a virtual-time case (endedCase), so a backoff costs no
// real time, a wait that never ends times out on the bubble's clock, and
// synctest.Wait orders a step after every task has blocked.

// slotActor starts an actor under sup that answers each message, a reply
// queue, with 1, and answers whether the supervisor served it.
func slotActor(fr *Frame, sup Supervisor, log *closeLog) (*testActor, bool) {
	a := &testActor{name: "agent", inbox: newQueue(4)}
	answer := func(f *Frame, v any) { testPut(f, Site{}, v.(*queue), int64(1)) }
	if !SupervisorServe(fr, Site{}, sup, Closer{}, a.closer(), a.body(log, answer, nil), nil) {
		return nil, false
	}
	a.srv = a.inbox.served.Load()
	return a, true
}

// askActor sends inbox a reply queue and answers whether the actor
// answered within a minute of the bubble's clock.
func askActor(fr *Frame, inbox *queue) bool {
	reply := newQueue(1)
	if !testPut(fr, Site{}, inbox, reply) {
		return false
	}
	_, ok, timedOut := takeWithin(reply, time.Minute)
	return ok && !timedOut
}

// A one-slot supervisor holding an actor runs an ordinary task: the
// actor's task took no slot. A slot it held would leave the task waiting
// for good, and the flush would time out.
func TestSupervisorSlots_AOneSlotSupervisorWithAnActorRunsATask(t *testing.T) {
	var served, ran, answered bool
	var out FlushOutcome
	endedCase(t, func(fr *Frame) {
		sup := newTestSupervisor(fr, 1, DefaultShutdownTimeout)
		var log closeLog
		var actor *testActor
		if actor, served = slotActor(fr, sup, &log); !served {
			return
		}
		_ = SupervisorSpawn(fr, Site{}, sup, func(*Frame) Unit {
			ran = true
			return Unit{}
		})
		out = SupervisorFlushBounded(fr, sup, Wait{Tag: TagUpTo, UpTo: Duration(time.Minute)})
		answered = askActor(fr, actor.inbox)
	})
	if !served {
		t.Fatal("the supervisor refused to serve the actor")
	}
	if out.Tag != TagFlushed || !ran {
		t.Errorf("the flush answered tag %d with the task run %v, want Flushed(%d) and run: the actor held the only slot", out.Tag, ran, TagFlushed)
	}
	if !answered {
		t.Error("the actor did not answer after the task ran")
	}
}

// An actor started on a supervisor whose every slot an ordinary task holds
// starts at once and answers while the task still runs.
func TestSupervisorSlots_AFullSupervisorStartsAnActorAtOnce(t *testing.T) {
	var served, answered bool
	var out FlushOutcome
	endedCase(t, func(fr *Frame) {
		sup := newTestSupervisor(fr, 1, DefaultShutdownTimeout)
		holding, release := make(chan struct{}), make(chan struct{})
		_ = SupervisorSpawn(fr, Site{}, sup, func(*Frame) Unit {
			close(holding)
			<-release
			return Unit{}
		})
		<-holding
		var log closeLog
		var actor *testActor
		actor, served = slotActor(fr, sup, &log)
		if served {
			answered = askActor(fr, actor.inbox)
		}
		close(release)
		out = SupervisorFlushBounded(fr, sup, Wait{Tag: TagUpTo, UpTo: Duration(time.Minute)})
	})
	if !served {
		t.Fatal("the supervisor refused to serve the actor")
	}
	if !answered {
		t.Error("an actor started on a full supervisor did not answer while the task held the slot: it waited for a slot")
	}
	if out.Tag != TagFlushed {
		t.Errorf("the flush answered tag %d, want Flushed(%d)", out.Tag, TagFlushed)
	}
}

// A task spawned on `Actor.owner` is an ordinary task of the actor's
// supervisor and waits for a slot like any: with the one slot held, it
// has not run once every task has blocked, and it runs after the holder
// ends. That the holder had the slot at all says the actor took none.
func TestSupervisorSlots_ATaskOnAnActorsOwnerWaitsForASlot(t *testing.T) {
	var served, open, ownedBySup bool
	var early string
	var waiting FlushOutcome
	var events endedEvents
	endedCase(t, func(fr *Frame) {
		sup := newTestSupervisor(fr, 1, DefaultShutdownTimeout)
		var log closeLog
		var actor *testActor
		if actor, served = slotActor(fr, sup, &log); !served {
			return
		}
		var owner any
		owner, open = ActorOwnerOf(actor.closer())
		var on Supervisor
		if on, ownedBySup = owner.(Supervisor); !ownedBySup || !open {
			return
		}
		holding, release := make(chan struct{}), make(chan struct{})
		_ = SupervisorSpawn(fr, Site{}, on, func(*Frame) Unit {
			close(holding)
			<-release
			events.add("holder")
			return Unit{}
		})
		<-holding
		_ = SupervisorSpawn(fr, Site{}, on, func(*Frame) Unit {
			events.add("helper")
			return Unit{}
		})
		synctest.Wait()
		early = events.String()
		waiting = flushNow(fr, on)
		close(release)
		SupervisorFlushBounded(fr, on, Wait{Tag: TagUpTo, UpTo: Duration(time.Minute)})
	})
	if !served || !open || !ownedBySup {
		t.Fatalf("the actor: served %v, open %v, owned by a supervisor %v", served, open, ownedBySup)
	}
	if early != "" {
		t.Errorf("with the one slot held, the tasks had already done %q: the task on Actor.owner took no slot", early)
	}
	if waiting.Tag != TagTimedOut {
		t.Errorf("a flush while the task waited for its slot answered tag %d, want TimedOut(%d)", waiting.Tag, TagTimedOut)
	}
	if got, want := events.String(), "holder helper"; got != want {
		t.Errorf("the tasks ran as %q, want %q", got, want)
	}
}

// An actor that traps is restarted by its supervisor's rule, after its
// backoff, and the restarted actor takes no slot either: it answers while
// an ordinary task holds the one slot. Its second failure, past
// max_restarts: 1, is reported and given up on.
func TestSupervisorSlots_ARestartedActorTakesNoSlot(t *testing.T) {
	var served, answered bool
	var runs atomic.Int64
	diag := endedCase(t, func(fr *Frame) {
		sup := endedSupervisor(fr, TagTransient)
		holding, release := make(chan struct{}), make(chan struct{})
		_ = SupervisorSpawn(fr, Site{}, sup, func(*Frame) Unit {
			close(holding)
			<-release
			return Unit{}
		})
		<-holding

		inbox := newQueue(4)
		served = SupervisorServe(fr, Site{}, sup, Closer{}, Closer{q: inbox, actor: true}, func(f *Frame) Unit {
			if runs.Add(1) == 1 {
				Trap("deliberate")
			}
			if v, ok := testTake(f, Site{}, inbox); ok {
				testPut(f, Site{}, v.(*queue), int64(1))
			}
			Trap("deliberate again")
			return Unit{}
		}, nil)
		if !served {
			close(release)
			return
		}
		answered = askActor(fr, inbox)
		close(release)
		SupervisorFlushBounded(fr, sup, Wait{Tag: TagUpTo, UpTo: Duration(time.Minute)})
		synctest.Wait()
	})
	if !served {
		t.Fatal("the supervisor refused to serve the actor")
	}
	if !answered {
		t.Error("the restarted actor did not answer while an ordinary task held the one slot: its restart waited for a slot")
	}
	if got := runs.Load(); got != 2 {
		t.Errorf("the actor's body ran %d times, want 2: one restart under Transient with max_restarts: 1", got)
	}
	for _, want := range []string{
		"(attempt 1): deliberate — retrying in ",
		"(attempt 2): deliberate again — giving up",
	} {
		if !strings.Contains(diag, want) {
			t.Errorf("the diagnostics lack %q:\n%s", want, diag)
		}
	}
}
