package rt

import (
	"context"
	"fmt"
	"slices"
	"sync"
	"sync/atomic"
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
func serveActor(t *testing.T, fr *Frame, sup Owner, name string, log *closeLog, handle func(*Frame, any), stopped func(*Frame)) *testActor {
	t.Helper()
	return serveUnder(t, fr, sup, Closer{}, name, log, handle, stopped)
}

// under is the owner of the actor of names, or o for a zero Closer.
func under(o Owner, of Closer) Owner {
	if of.q == nil {
		return o
	}
	return OwnerOfActor(of)
}

// serveUnder starts a testActor under sup as a helper of the actor of
// names, or as one of the supervisor's own for a zero Closer.
func serveUnder(t *testing.T, fr *Frame, sup Owner, of Closer, name string, log *closeLog, handle func(*Frame, any), stopped func(*Frame)) *testActor {
	t.Helper()
	a := &testActor{name: name, inbox: newQueue(4)}
	if !OwnerServe(fr, Site{}, under(sup, of), a.closer(), a.body(log, handle, stopped), nil) {
		t.Fatalf("the supervisor refused to serve %s", name)
	}
	a.srv = a.inbox.served.Load()
	return a
}

// scopeActor starts a testActor in the block fr runs, as a helper of the
// actor of names, or as one of the block's own for a zero Closer.
func scopeActor(t *testing.T, fr *Frame, of Closer, name string, log *closeLog) *testActor {
	t.Helper()
	a := &testActor{name: name, inbox: newQueue(4)}
	if !OwnerServe(fr, Site{}, under(ScopeOwner(fr), of), a.closer(), a.body(log, nil, nil), nil) {
		t.Fatalf("the block refused to serve %s", name)
	}
	a.srv = a.inbox.served.Load()
	return a
}

// closer is what names a as the actor a helper belongs to.
func (a *testActor) closer() Closer {
	return Closer{q: a.inbox, actor: true}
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

// ended reports whether a's task has ended for good.
func (a *testActor) ended() bool { return hasEnded(a.srv.task) }

func hasEnded(t *taskEnd) bool {
	l := &t.end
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
	first := newTestOwner(fr, Duration(5*time.Second))
	second := newTestOwner(fr, Duration(5*time.Second))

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
	queues := newTestOwner(fr, Duration(5*time.Second))
	workers := newTestOwner(fr, Duration(5*time.Second))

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
		servedLate = OwnerServe(f, Site{}, workers, Closer{q: newQueue(1), actor: true}, func(*Frame) Unit { return Unit{} }, nil)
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

// TestDrain_AnOrdinaryTaskCallsAnActorInItsGrace: a pool's task still
// running when the drain starts sends to an actor and is answered, since the
// actors close only after the ordinary tasks have ended.
func TestDrain_AnOrdinaryTaskCallsAnActorInItsGrace(t *testing.T) {
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	sup := newTestOwner(fr, Duration(5*time.Second))
	pool := newTestOwner(fr, Duration(5*time.Second))

	var log closeLog
	actor := serveActor(t, fr, sup, "actor", &log, func(f *Frame, v any) {
		testPut(f, Site{}, v.(*queue), int64(1))
	}, nil)

	draining := make(chan struct{})
	OnDrain(func() { close(draining) })
	answered := false
	OwnerSpawn(fr, Site{}, pool, func(f *Frame) Unit {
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
	sup := newTestOwner(fr, Duration(50*time.Millisecond))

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
	sup := OwnerNewExact(fr, Duration(5*time.Second),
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
		if !OwnerServe(fr, Site{}, ScopeOwner(fr), Closer{q: q, actor: actor}, func(f *Frame) Unit {
			for takeOpt[int64](f, Site{}, q).Tag == TagSome {
			}
			log.add(name)
			return Unit{}
		}, nil) {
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

// endsWithin reports whether a's task ends within ten seconds: an event the
// test waits for, with a bound so a task that never ends fails the test.
func (a *testActor) endsWithin() bool {
	return waitLatches(nil, wait{timed: true, after: Duration(10 * time.Second), afterWon: 1}, &a.srv.task.end) == 0
}

// TestDrain_HelpersCloseJustBeforeTheirActor: a pool started first, a
// worker started second, then two links the pool owns and a helper of the
// first link, all started after the worker. The drain closes the worker,
// then the pool's helpers, the one started last first and each helper's own
// before it, then the pool. The worker's stopped function finds every
// helper open, and the pool's finds every helper ended.
func TestDrain_HelpersCloseJustBeforeTheirActor(t *testing.T) {
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	pools := newTestOwner(fr, Duration(5*time.Second))
	workers := newTestOwner(fr, Duration(5*time.Second))

	var log closeLog
	var mu sync.Mutex
	var helpers []*testActor
	var wrong []string
	pool := serveActor(t, fr, pools, "pool", &log, nil, func(*Frame) {
		mu.Lock()
		defer mu.Unlock()
		for _, h := range helpers {
			if !h.ended() {
				wrong = append(wrong, "the pool closed before "+h.name+" ended")
			}
		}
	})
	serveActor(t, fr, workers, "worker", &log, nil, func(*Frame) {
		mu.Lock()
		defer mu.Unlock()
		for _, h := range helpers {
			if h.inbox.isClosed() {
				wrong = append(wrong, "the worker found "+h.name+" closed")
			}
		}
	})
	link1 := serveUnder(t, fr, pools, pool.closer(), "link1", &log, nil, nil)
	link2 := serveUnder(t, fr, pools, pool.closer(), "link2", &log, nil, nil)
	nested := serveUnder(t, fr, pools, link1.closer(), "link1's own", &log, nil, nil)
	mu.Lock()
	helpers = []*testActor{link1, link2, nested}
	mu.Unlock()

	DrainSupervisors()

	if got, want := log.all(), []string{"worker", "link2", "link1's own", "link1", "pool"}; !slices.Equal(got, want) {
		t.Errorf("the actors ended in the order %v, want %v", got, want)
	}
	if len(wrong) > 0 {
		t.Errorf("a helper closed out of turn: %v", wrong)
	}
}

// TestDrain_AHelperStartsWhileTheActorsClose: the worker's stopped function,
// run as the actors close, starts a helper of the pool, which is still
// open, and calls it; the helper answers, and closes before the pool. The
// pool's stopped function can start no helper of its own, since it has
// closed, and neither can anything once it has ended.
func TestDrain_AHelperStartsWhileTheActorsClose(t *testing.T) {
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	sup := newTestOwner(fr, Duration(5*time.Second))

	var log closeLog
	reply := func(f *Frame, v any) { testPut(f, Site{}, v.(*queue), int64(1)) }
	var pool *testActor
	var underClosed bool
	pool = serveActor(t, fr, sup, "pool", &log, nil, func(f *Frame) {
		underClosed = OwnerServe(f, Site{}, OwnerOfActor(pool.closer()), Closer{q: newQueue(1), actor: true}, func(*Frame) Unit { return Unit{} }, nil)
	})
	answered := false
	serveActor(t, fr, sup, "worker", &log, nil, func(f *Frame) {
		late := &testActor{name: "late", inbox: newQueue(4)}
		if !OwnerServe(f, Site{}, OwnerOfActor(pool.closer()), late.closer(), late.body(&log, reply, nil), nil) {
			return
		}
		back := newQueue(1)
		if testPut(f, Site{}, late.inbox, back) {
			_, answered = testTake(f, Site{}, back)
		}
	})

	DrainSupervisors()

	if !answered {
		t.Error("a helper the worker's stopped function started did not answer it")
	}
	if got, want := log.all(), []string{"worker", "late", "pool"}; !slices.Equal(got, want) {
		t.Errorf("the actors ended in the order %v, want %v", got, want)
	}
	if underClosed {
		t.Error("the closing pool started a helper")
	}
	if OwnerServe(fr, Site{}, OwnerOfActor(pool.closer()), Closer{q: newQueue(1), actor: true}, func(*Frame) Unit { return Unit{} }, nil) {
		t.Error("a helper of an actor that has ended was served")
	}
}

// TestDrain_AStuckHelperIsCanceledAtTheBound: a helper whose stopped
// function never returns holds the phase until the bound. Then it is
// canceled, and the pool's other helper and the pool itself have their
// inboxes closed and end.
func TestDrain_AStuckHelperIsCanceledAtTheBound(t *testing.T) {
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	sup := newTestOwner(fr, Duration(50*time.Millisecond))

	var log closeLog
	pool := serveActor(t, fr, sup, "pool", &log, nil, nil)
	worker := serveActor(t, fr, sup, "worker", &log, nil, nil)
	quick := serveUnder(t, fr, sup, pool.closer(), "quick", &log, nil, nil)
	stuck := serveUnder(t, fr, sup, pool.closer(), "stuck", &log, nil, func(f *Frame) {
		TimerSleep(f, Duration(time.Hour))
	})

	DrainSupervisors()

	if worker.srv.task.tag != TagCompleted {
		t.Errorf("the worker settled as tag %d, want TagCompleted (%d)", worker.srv.task.tag, TagCompleted)
	}
	if !stuck.ended() || stuck.srv.task.tag != TagCanceled {
		t.Errorf("the stuck helper ended %v as tag %d, want canceled (%d)", stuck.ended(), stuck.srv.task.tag, TagCanceled)
	}
	for _, a := range []*testActor{quick, pool} {
		if !a.inbox.isClosed() || !a.ended() {
			t.Errorf("%s: inbox closed %v, ended %v; want both", a.name, a.inbox.isClosed(), a.ended())
		}
	}
	if got := log.all(); len(got) == 0 || got[0] != "worker" || slices.Contains(got, "stuck") {
		t.Errorf("the actors ended in the order %v, want the worker first and the stuck helper never", got)
	}
}

// TestDrain_ARestartedActorStartsWithNoHelpers: an actor starts a helper
// and traps; its supervisor starts it again, and it starts another. The
// first run's helper has been closed by the time the second run starts,
// and ends; the second run's is open until the drain closes it just before
// the actor.
func TestDrain_ARestartedActorStartsWithNoHelpers(t *testing.T) {
	fr, cleanup := supervisorFixture(t)
	defer cleanup()
	sup := OwnerNewExact(fr, Duration(5*time.Second),
		Restart{Tag: TagTransient},
		Backoff{Tag: TagExponential, MaxRestarts: SmallInt(1), MaxElapsed: BackoffDefaultMaxElapsed},
		GiveUp{Tag: TagReport})

	var log closeLog
	inbox := newQueue(4)
	actor := Closer{q: inbox, actor: true}
	started := make(chan *testActor, 2)
	var runs atomic.Int64
	body := func(f *Frame) Unit {
		n := runs.Add(1)
		h := &testActor{name: fmt.Sprintf("helper of run %d", n), inbox: newQueue(4)}
		if OwnerServe(f, Site{}, OwnerOfActor(actor), h.closer(), h.body(&log, nil, nil), nil) {
			h.srv = h.inbox.served.Load()
			started <- h
		} else {
			started <- nil
		}
		if n == 1 {
			Trap("deliberate")
		}
		for {
			if _, ok := testTake(f, Site{}, inbox); !ok {
				break
			}
		}
		log.add("actor")
		return Unit{}
	}
	if !OwnerServe(fr, Site{}, sup, actor, body, nil) {
		t.Fatal("the supervisor refused to serve the actor")
	}
	next := func() *testActor {
		select {
		case h := <-started:
			if h == nil {
				t.Fatal("a run of the actor could not start its helper")
			}
			return h
		case <-time.After(10 * time.Second):
			t.Fatal("the actor did not start a helper within ten seconds")
			return nil
		}
	}
	first, second := next(), next()

	if !first.srv.closed.Load() || !first.endsWithin() {
		t.Errorf("the first run's helper: closed %v, ended %v; want both", first.srv.closed.Load(), first.ended())
	}
	if second.inbox.isClosed() {
		t.Error("the second run's helper was closed while the actor ran")
	}

	DrainSupervisors()

	if got, want := log.all(), []string{"helper of run 1", "helper of run 2", "actor"}; !slices.Equal(got, want) {
		t.Errorf("the tasks ended in the order %v, want %v", got, want)
	}
}

// TestScopeFinish_HelpersCloseJustBeforeTheirActor: a block closes an
// actor's helpers as the drain does, just before the actor, whenever they
// were started, and a helper's own before it. Once the block has ended,
// nothing starts under its actors.
func TestScopeFinish_HelpersCloseJustBeforeTheirActor(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	var log closeLog
	pool := scopeActor(t, fr, Closer{}, "pool", &log)
	scopeActor(t, fr, Closer{}, "worker", &log)
	link := scopeActor(t, fr, pool.closer(), "link", &log)
	scopeActor(t, fr, link.closer(), "link's own", &log)

	ScopeFinish(fr, Site{})
	ScopeExit(fr, Site{})

	if got, want := log.all(), []string{"worker", "link's own", "link", "pool"}; !slices.Equal(got, want) {
		t.Errorf("the block's actors ended in the order %v, want %v", got, want)
	}
	if OwnerServe(fr, Site{}, OwnerOfActor(pool.closer()), Closer{q: newQueue(1), actor: true}, func(*Frame) Unit { return Unit{} }, nil) {
		t.Error("a helper of an actor that has ended was served")
	}
}

// TestScopeFinish_AHelperEndsWithItsActor: an actor stopped while the block
// runs ends, and its helper ends with it, closed as its owner would close
// it. The actor's owner is then closed to helpers.
func TestScopeFinish_AHelperEndsWithItsActor(t *testing.T) {
	fr := EnterScope(NewFrame(context.Background()))
	var log closeLog
	pool := scopeActor(t, fr, Closer{}, "pool", &log)
	link := scopeActor(t, fr, pool.closer(), "link", &log)

	pool.inbox.close()

	if !pool.endsWithin() || !link.endsWithin() {
		t.Fatalf("pool ended %v, link ended %v; want both", pool.ended(), link.ended())
	}
	if !link.srv.closed.Load() {
		t.Error("the link ended with its inbox open to its owner")
	}
	if h := OwnerSpawn(fr, Site{}, OwnerOfActor(pool.closer()), func(*Frame) Unit { return Unit{} }); h.t.tag != TagCanceled {
		t.Errorf("a task on the stopped pool's owner settled as tag %d, want TagCanceled (%d)", h.t.tag, TagCanceled)
	}

	ScopeFinish(fr, Site{})
	ScopeExit(fr, Site{})

	if got, want := log.all(), []string{"pool", "link"}; !slices.Equal(got, want) {
		t.Errorf("the block's actors ended in the order %v, want %v", got, want)
	}
}
