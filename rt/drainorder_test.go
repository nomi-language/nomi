package rt

import (
	"context"
	"slices"
	"sync"
	"testing"
	"time"
)

// The order the drain and a block's end close what their tasks serve
// (served.go): streams first, then the actors one at a time, the one started
// last first, each ending before the next closes.

// closeLog records names in the order the actors ended. It panics past
// closeLogBound entries, so a test that loops on it fails at once.
type closeLog struct {
	mu    sync.Mutex
	names []string
}

const closeLogBound = 64

func (l *closeLog) add(name string) {
	l.mu.Lock()
	defer l.mu.Unlock()
	if len(l.names) == closeLogBound {
		panic("closeLog: past its bound")
	}
	l.names = append(l.names, name)
}

func (l *closeLog) all() []string {
	l.mu.Lock()
	defer l.mu.Unlock()
	return slices.Clone(l.names)
}

// testActor is an actor's task served under a supervisor or a block: it
// reads inbox until it closes, hands each message to handle, then runs
// stopped and records its name.
type testActor struct {
	name  string
	inbox *queue
	srv   *server
}

// serveActor starts a testActor under sup. handle and stopped may be nil.
func serveActor(t *testing.T, fr *Frame, sup Supervisor, name string, log *closeLog, handle func(*Frame, any), stopped func(*Frame)) *testActor {
	t.Helper()
	a := &testActor{name: name, inbox: newQueue(4)}
	if !SupervisorServe(fr, Site{}, sup, Closer{q: a.inbox, actor: true}, a.body(log, handle, stopped), nil) {
		t.Fatalf("the supervisor refused to serve %s", name)
	}
	a.srv = lastServed(&sup.s.reg.served)
	return a
}

func (a *testActor) body(log *closeLog, handle func(*Frame, any), stopped func(*Frame)) func(*Frame) Unit {
	return func(f *Frame) Unit {
		for {
			v, ok := testTake(f, Site{}, a.inbox)
			if !ok {
				break
			}
			if handle != nil {
				handle(f, v)
			}
		}
		if stopped != nil {
			stopped(f)
		}
		log.add(a.name)
		return Unit{}
	}
}

// lastServed answers the task s listed last.
func lastServed(s *servers) *server {
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.list[len(s.list)-1]
}

// ended reports whether a's task has ended for good.
func (a *testActor) ended() bool {
	l := &a.srv.task.end
	l.mu.Lock()
	defer l.mu.Unlock()
	return l.count == 0
}

// TestDrain_ActorsCloseInReverseOrderOfStartAcrossSupervisors: four actors
// under two supervisors, started alternately, close in reverse order of
// start, not supervisor by supervisor. Each, as its inbox closes, finds
// every actor started after it ended and every one started before it open.
func TestDrain_ActorsCloseInReverseOrderOfStartAcrossSupervisors(t *testing.T) {
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	first := newTestSupervisor(fr, 4, Duration(5*time.Second))
	second := newTestSupervisor(fr, 4, Duration(5*time.Second))

	var log closeLog
	var actors []*testActor
	var mu sync.Mutex
	var wrong []string
	check := func(name string) func(*Frame) {
		return func(*Frame) {
			mu.Lock()
			defer mu.Unlock()
			seen := false
			for _, a := range actors {
				if a.name == name {
					seen = true
					continue
				}
				if !seen && a.inbox.isClosed() {
					wrong = append(wrong, name+" found "+a.name+", started before it, closed")
				}
				if seen && !a.ended() {
					wrong = append(wrong, name+" closed before "+a.name+", started after it, ended")
				}
			}
		}
	}
	for i, name := range []string{"a1", "b1", "a2", "b2"} {
		sup := first
		if i%2 == 1 {
			sup = second
		}
		a := serveActor(t, fr, sup, name, &log, nil, check(name))
		mu.Lock()
		actors = append(actors, a)
		mu.Unlock()
	}

	DrainSupervisors()

	if got, want := log.all(), []string{"b2", "a2", "b1", "a1"}; !slices.Equal(got, want) {
		t.Errorf("the actors ended in the order %v, want %v", got, want)
	}
	if len(wrong) > 0 {
		t.Errorf("an actor closed out of turn: %v", wrong)
	}
	for _, a := range actors {
		if a.srv.task.tag != TagCompleted {
			t.Errorf("%s settled as tag %d, want TagCompleted (%d)", a.name, a.srv.task.tag, TagCompleted)
		}
	}
}

// TestDrain_AStoppedFunctionCallsAnEarlierActor: an actor's stopped function
// calls the actor started before it, under another supervisor, a hundred
// times, and each call is answered: the earlier actor stays open until the
// later one has ended. The drain then starts no actor: a serve from the
// stopped function answers false.
func TestDrain_AStoppedFunctionCallsAnEarlierActor(t *testing.T) {
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	queues := newTestSupervisor(fr, 1, Duration(5*time.Second))
	workers := newTestSupervisor(fr, 1, Duration(5*time.Second))

	var log closeLog
	queue := serveActor(t, fr, queues, "queue", &log, func(f *Frame, v any) {
		testPut(f, Site{}, v.(*queue), int64(1))
	}, nil)

	const calls = 100
	answered, servedLate := 0, true
	serveActor(t, fr, workers, "worker", &log, nil, func(f *Frame) {
		for range calls {
			reply := newQueue(1)
			if !testPut(f, Site{}, queue.inbox, reply) {
				return
			}
			if _, ok := testTake(f, Site{}, reply); !ok {
				return
			}
			answered++
		}
		servedLate = SupervisorServe(f, Site{}, workers, Closer{q: newQueue(1), actor: true}, func(*Frame) Unit { return Unit{} }, nil)
	})

	DrainSupervisors()

	if answered != calls {
		t.Errorf("the queue answered %d of the worker's %d calls from its stopped function", answered, calls)
	}
	if servedLate {
		t.Error("an actor started while the actors were closing was served")
	}
	if got, want := log.all(), []string{"worker", "queue"}; !slices.Equal(got, want) {
		t.Errorf("the actors ended in the order %v, want %v", got, want)
	}
}

// TestDrain_AnOrdinaryTaskCallsAnActorInItsGrace: an ordinary task still
// running when the drain starts sends to an actor and is answered, since the
// actors close only after the ordinary tasks have ended.
func TestDrain_AnOrdinaryTaskCallsAnActorInItsGrace(t *testing.T) {
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	sup := newTestSupervisor(fr, 2, Duration(5*time.Second))

	var log closeLog
	actor := serveActor(t, fr, sup, "actor", &log, func(f *Frame, v any) {
		testPut(f, Site{}, v.(*queue), int64(1))
	}, nil)

	draining := make(chan struct{})
	OnDrain(func() { close(draining) })
	answered := false
	SupervisorSpawn(fr, Site{}, sup, func(f *Frame) Unit {
		<-draining
		reply := newQueue(1)
		if testPut(f, Site{}, actor.inbox, reply) {
			_, answered = testTake(f, Site{}, reply)
		}
		return Unit{}
	})

	DrainSupervisors()

	if !answered {
		t.Error("a call from an ordinary task in its grace period was not answered")
	}
}

// TestDrain_AStuckActorIsCanceledAtTheBound: an actor whose stopped function
// never returns holds the phase until its bound, the longest shutdown budget
// among the actors' supervisors. Then it is canceled, the actor started
// before it has its inbox closed and ends, and the drain returns.
func TestDrain_AStuckActorIsCanceledAtTheBound(t *testing.T) {
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	sup := newTestSupervisor(fr, 3, Duration(50*time.Millisecond))

	var log closeLog
	early := serveActor(t, fr, sup, "early", &log, nil, nil)
	stuck := serveActor(t, fr, sup, "stuck", &log, nil, func(f *Frame) {
		TimerSleep(f, Duration(time.Hour))
	})
	late := serveActor(t, fr, sup, "late", &log, nil, nil)

	DrainSupervisors()

	if late.srv.task.tag != TagCompleted {
		t.Errorf("the actor started last settled as tag %d, want TagCompleted (%d)", late.srv.task.tag, TagCompleted)
	}
	if !stuck.ended() || stuck.srv.task.tag != TagCanceled {
		t.Errorf("the stuck actor ended %v as tag %d, want canceled (%d)", stuck.ended(), stuck.srv.task.tag, TagCanceled)
	}
	if !early.inbox.isClosed() || !early.ended() {
		t.Errorf("the actor started first: inbox closed %v, ended %v; want both", early.inbox.isClosed(), early.ended())
	}
	if got := log.all(); len(got) == 0 || got[0] != "late" || slices.Contains(got, "stuck") {
		t.Errorf("the actors ended in the order %v, want late first and stuck never", got)
	}
}

// TestDrain_AnActorTheDrainClosedIsNotRestarted: a Permanent supervisor's
// actor returns when the drain closes its inbox, and that return is no
// failure: the task is not started again.
func TestDrain_AnActorTheDrainClosedIsNotRestarted(t *testing.T) {
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	sup := SupervisorNewExact(fr, SmallInt(1), Duration(5*time.Second),
		Restart{Tag: TagPermanent},
		Backoff{Tag: TagExponential, MaxRestarts: SmallInt(BackoffDefaultMaxRestarts), MaxElapsed: BackoffDefaultMaxElapsed},
		GiveUp{Tag: TagReport})

	var log closeLog
	a := serveActor(t, fr, sup, "actor", &log, nil, nil)

	DrainSupervisors()

	if got := log.all(); !slices.Equal(got, []string{"actor"}) {
		t.Errorf("the actor's body ran to its end %d times (%v), want once", len(got), got)
	}
	if a.srv.task.tag != TagCompleted {
		t.Errorf("the actor settled as tag %d, want TagCompleted (%d)", a.srv.task.tag, TagCompleted)
	}
}

// TestScopeFinish_ActorsCloseInReverseOrderOfStart: a block's end closes its
// actors as the drain does, the one started last first, each ended before
// the next closes, after a stream it serves.
func TestScopeFinish_ActorsCloseInReverseOrderOfStart(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	var log closeLog
	serve := func(name string, actor bool) *queue {
		q := newQueue(1)
		if !ScopeServe(fr, Site{}, ScopeOf(fr), Closer{q: q, actor: actor}, func(f *Frame) Unit {
			for takeOpt[int64](f, Site{}, q).Tag == TagSome {
			}
			log.add(name)
			return Unit{}
		}) {
			t.Fatalf("the block refused to serve %s", name)
		}
		return q
	}
	serve("a1", true)
	serve("stream", false)
	serve("a2", true)
	serve("a3", true)

	ScopeFinish(fr, Site{})
	ScopeExit(fr, Site{})

	if got, want := log.all(), []string{"stream", "a3", "a2", "a1"}; !slices.Equal(got, want) {
		t.Errorf("the block's tasks ended in the order %v, want %v", got, want)
	}
}
