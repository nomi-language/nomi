package rt

import (
	"context"
	"testing"
	"testing/synctest"
	"time"
)

// std/actors/host's Inbox (actorinbox.go): an actor's queue, a queue
// (queue.go) read through its own entry points.

// closedLetter is what a test's inbox answers once it is closed and
// drained, a value no test puts.
const closedLetter = "closed"

func newInbox(size int64) ActorInbox {
	return ActorInboxNew(SmallInt(size), closedLetter)
}

// takeAll takes what the inbox holds without waiting, up to its closed
// letter or the first take that would wait, and answers whether it ended
// on the closed letter.
func takeAll(t *testing.T, in ActorInbox) ([]Value, bool) {
	t.Helper()
	var got []Value
	for {
		in.c.mu.Lock()
		ready := in.c.n > 0 || len(in.c.over) > 0 || in.c.closed
		in.c.mu.Unlock()
		if !ready {
			return got, false
		}
		v := ActorInboxTake(NewFrame(context.Background()), in)
		if v == closedLetter {
			return got, true
		}
		got = append(got, v)
	}
}

func sameValues(got []Value, want ...Value) bool {
	if len(got) != len(want) {
		return false
	}
	for i := range got {
		if got[i] != want[i] {
			return false
		}
	}
	return true
}

// TestActorInbox_TakesInOrderThenAnswersClosed: what is put is taken in
// order, a put to a closed inbox answers false, and a closed inbox hands
// out what it holds before its closed letter, which it answers from then
// on.
func TestActorInbox_TakesInOrderThenAnswersClosed(t *testing.T) {
	fr := NewFrame(context.Background())
	in := newInbox(4)
	for _, v := range []int64{1, 2, 3} {
		if !ActorInboxPut(fr, in, v) {
			t.Fatalf("a put of %d to an open inbox answered false", v)
		}
	}
	ActorInboxClose(in)
	ActorInboxClose(in)
	if ActorInboxPut(fr, in, int64(4)) {
		t.Fatal("a put to a closed inbox answered true")
	}
	got, closed := takeAll(t, in)
	if !sameValues(got, int64(1), int64(2), int64(3)) || !closed {
		t.Fatalf("took %v (closed %v), want [1 2 3] and closed", got, closed)
	}
	if v := ActorInboxTake(fr, in); v != closedLetter {
		t.Errorf("a second take after the drain answered %v, want the closed letter", v)
	}
}

// TestActorInbox_APutWaitingForRoomAnswersTheClose: a put to a full inbox
// waits, and a close while it waits ends the wait with false.
func TestActorInbox_APutWaitingForRoomAnswersTheClose(t *testing.T) {
	in := newInbox(1)
	ActorInboxPut(NewFrame(context.Background()), in, int64(1))
	put := make(chan bool, 1)
	go func() { put <- ActorInboxPut(NewFrame(context.Background()), in, int64(2)) }()
	for {
		in.c.mu.Lock()
		waiting := in.c.putq.head != nil
		in.c.mu.Unlock()
		if waiting {
			break
		}
		time.Sleep(time.Millisecond)
	}
	ActorInboxClose(in)
	if <-put {
		t.Fatal("a put waiting when the inbox closed answered true")
	}
	if got, closed := takeAll(t, in); !sameValues(got, int64(1)) || !closed {
		t.Errorf("took %v (closed %v), want [1] and closed", got, closed)
	}
}

// TestActorInbox_PutNowNeverWaits: a put with room answers Some(true), one
// to a full inbox Some(false) and drops its message, one to a closed inbox
// None.
func TestActorInbox_PutNowNeverWaits(t *testing.T) {
	in := newInbox(1)
	if got := ActorInboxPutNow(in, int64(1)); got.Tag != TagSome || !got.Some {
		t.Fatalf("a put with room answered %+v, want Some(true)", got)
	}
	if got := ActorInboxPutNow(in, int64(2)); got.Tag != TagSome || got.Some {
		t.Fatalf("a put to a full inbox answered %+v, want Some(false)", got)
	}
	ActorInboxClose(in)
	if got := ActorInboxPutNow(in, int64(3)); got.Tag != TagNone {
		t.Fatalf("a put to a closed inbox answered %+v, want None", got)
	}
	if got, closed := takeAll(t, in); !sameValues(got, int64(1)) || !closed {
		t.Errorf("took %v (closed %v), want [1] and closed", got, closed)
	}
}

// TestActorInbox_HandBackQueuesPastTheSizeAndOnAClosedInbox: a hand-back
// never waits: past a full inbox's size, behind what it holds, and on a
// closed inbox, ahead of the closed letter.
func TestActorInbox_HandBackQueuesPastTheSizeAndOnAClosedInbox(t *testing.T) {
	in := newInbox(1)
	ActorInboxPut(NewFrame(context.Background()), in, int64(1))
	ActorInboxHandBack(in, int64(2))
	ActorInboxClose(in)
	ActorInboxHandBack(in, int64(3))
	if got, closed := takeAll(t, in); !sameValues(got, int64(1), int64(2), int64(3)) || !closed {
		t.Errorf("took %v (closed %v), want [1 2 3] and closed", got, closed)
	}
}

// TestActorInbox_PutAfterQueuesOnTheClockAndDropsOnClose: on a virtual
// clock a delayed message is there once its delay has passed, past a full
// inbox's size, one of zero or less at once, and one whose inbox closed
// first is dropped, leaving the inbox fed by nothing.
func TestActorInbox_PutAfterQueuesOnTheClockAndDropsOnClose(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		in := newInbox(1)
		ActorInboxPutAfter(nil, in, Duration(time.Second), int64(1))
		ActorInboxPutAfter(nil, in, 0, int64(2))
		ActorInboxPutAfter(nil, in, Duration(2*time.Second), int64(3))
		time.Sleep(time.Second - time.Nanosecond)
		synctest.Wait()
		if got, _ := takeAll(t, in); !sameValues(got, int64(2)) {
			t.Fatalf("took %v before the delay passed, want [2]", got)
		}
		ActorInboxPut(NewFrame(context.Background()), in, int64(4))
		time.Sleep(time.Nanosecond)
		synctest.Wait()
		if got, _ := takeAll(t, in); !sameValues(got, int64(4), int64(1)) {
			t.Fatalf("took %v once the delay passed, want [4 1]", got)
		}
		time.Sleep(time.Second)
		synctest.Wait()
		if got, _ := takeAll(t, in); !sameValues(got, int64(3)) {
			t.Fatalf("took %v once the longer delay passed, want [3]", got)
		}
		ActorInboxPutAfter(nil, in, Duration(time.Second), int64(5))
		ActorInboxClose(in)
		ActorInboxPutAfter(nil, in, Duration(time.Second), int64(6))
		time.Sleep(2 * time.Second)
		synctest.Wait()
		if got, closed := takeAll(t, in); len(got) != 0 || !closed {
			t.Fatalf("took %v (closed %v), want nothing and closed", got, closed)
		}
		tasks.mu.Lock()
		fed := in.c.fed
		tasks.mu.Unlock()
		if fed != 0 {
			t.Errorf("the inbox is fed %d times once its timers have fired, want 0", fed)
		}
	})
}

// servedBy lists in as served by the task whose frames carry fr's record,
// in a set of its own, and answers the set and the task's entry, whose
// runs a test ends with endRun.
func servedBy(fr *Frame, in ActorInbox) (*servers, *server) {
	s := &servers{}
	var e *server
	s.start(Owner{}, ActorInboxCloser(in), func(x *server) bool {
		x.task = &taskEnd{rec: fr.task}
		e = x
		return true
	})
	return s, e
}

// fedCount is how many feeders q counts (taskRegistry.feed).
func fedCount(q *queue) int {
	tasks.mu.Lock()
	defer tasks.mu.Unlock()
	return q.fed
}

// TestActorInbox_ARunsEndDropsWhatItSentItself: what the actor's own task
// sent its inbox with put_after is dropped when its run ends, pending or
// queued, and the room it leaves takes a waiting put. What any other task
// sent stays and arrives, and the inbox is fed by nothing once the timers
// are done.
func TestActorInbox_ARunsEndDropsWhatItSentItself(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		own := NewFrame(context.Background())
		own.task = &taskRec{name: "the actor"}
		in := newInbox(3)
		s, e := servedBy(own, in)
		ActorInboxPutAfter(own, in, 0, int64(1))
		ActorInboxPutAfter(nil, in, 0, int64(2))
		ActorInboxPutAfter(own, in, 0, int64(3))
		// Past the full buffer.
		ActorInboxHandBack(in, int64(4))
		ActorInboxPutAfter(own, in, Duration(time.Second), int64(5))
		ActorInboxPutAfter(own, in, Duration(time.Hour), int64(8))
		ActorInboxPutAfter(nil, in, Duration(time.Hour), int64(6))
		time.Sleep(time.Second)
		synctest.Wait()
		put := make(chan bool, 1)
		go func() { put <- ActorInboxPut(NewFrame(context.Background()), in, int64(7)) }()
		synctest.Wait()
		if n := fedCount(in.c); n != 2 {
			t.Fatalf("the inbox is fed %d times before the run ends, want 2", n)
		}
		s.endRun(e)
		synctest.Wait()
		select {
		case ok := <-put:
			if !ok {
				t.Fatal("the waiting put answered false")
			}
		default:
			// Closed, so the put ends and the bubble with it.
			ActorInboxClose(in)
			t.Fatal("the put still waits once the run's messages left room")
		}
		if n := fedCount(in.c); n != 1 {
			t.Errorf("the inbox is fed %d times once the run ended, want 1", n)
		}
		time.Sleep(2 * time.Hour)
		synctest.Wait()
		if got, _ := takeAll(t, in); !sameValues(got, int64(2), int64(4), int64(7), int64(6)) {
			t.Errorf("took %v, want [2 4 7 6]", got)
		}
		if n := fedCount(in.c); n != 0 {
			t.Errorf("the inbox is fed %d times once its timers have fired, want 0", n)
		}
		// The next run's own message stays.
		ActorInboxPutAfter(own, in, Duration(time.Second), int64(9))
		time.Sleep(time.Second)
		synctest.Wait()
		if got, _ := takeAll(t, in); !sameValues(got, int64(9)) {
			t.Errorf("took %v from the next run, want [9]", got)
		}
	})
}

// TestActorInbox_ATimerFiringAsItsRunEndsIsLetGoOnce: a timer of the run
// that has begun to fire when the run ends, too late to stop, delivers
// nothing and lets go of its feed once. The test holds the set's lock
// past the timer's time, so the timer waits for it, and ends the run
// under that lock, as endRun does.
func TestActorInbox_ATimerFiringAsItsRunEndsIsLetGoOnce(t *testing.T) {
	own := NewFrame(context.Background())
	own.task = &taskRec{name: "the actor"}
	for attempt := range 10 {
		in := newInbox(1)
		s, e := servedBy(own, in)
		ActorInboxPutAfter(own, in, Duration(time.Millisecond), int64(1))
		s.mu.Lock()
		time.Sleep(time.Duration(attempt+1) * 20 * time.Millisecond)
		s.dropRun(e)
		// Still counted: the timer has begun and lets its feed go itself.
		raced := fedCount(in.c) == 1
		s.mu.Unlock()
		for range 10000 {
			if fedCount(in.c) != 1 {
				break
			}
			time.Sleep(time.Millisecond)
		}
		if n := fedCount(in.c); n != 0 {
			t.Fatalf("the inbox is fed %d times once the timer let go, want 0", n)
		}
		if got, _ := takeAll(t, in); len(got) != 0 {
			t.Fatalf("took %v, want nothing", got)
		}
		if raced {
			return
		}
	}
	t.Fatal("the timer never began to fire before the run ended")
}

// TestActorInbox_WhatTheBodySendsAsItStartsIsItsRuns: an actor's first
// state arms its timer while the start that runs it has not returned, and
// the message still belongs to the run.
func TestActorInbox_WhatTheBodySendsAsItStartsIsItsRuns(t *testing.T) {
	own := NewFrame(context.Background())
	own.task = &taskRec{name: "the actor"}
	in := newInbox(1)
	s := &servers{}
	var e *server
	sent := make(chan struct{})
	s.start(Owner{}, ActorInboxCloser(in), func(started *server) bool {
		e = started
		go func() {
			ActorInboxPutAfter(own, in, 0, int64(1))
			close(sent)
		}()
		// The body runs on while the start is still under way.
		time.Sleep(20 * time.Millisecond)
		e.task = &taskEnd{rec: own.task}
		return true
	})
	<-sent
	s.endRun(e)
	if got, _ := takeAll(t, in); len(got) != 0 {
		t.Errorf("took %v once the run ended, want nothing", got)
	}
}

// TestActorInbox_TheCloserClosesTheInbox: the Closer `Owner.serve` takes
// closes this inbox, and so does a drain it was hooked to.
func TestActorInbox_TheCloserClosesTheInbox(t *testing.T) {
	in := newInbox(1)
	closer := ActorInboxCloser(in)
	if closer.q != in.c {
		t.Fatal("the closer is not the inbox's")
	}
	closer.q.close()
	if ActorInboxPut(NewFrame(context.Background()), in, int64(1)) {
		t.Error("a put after the closer closed the inbox answered true")
	}
}

// TestDeadlock_AnActorWaitingForAMessageIsReported: a take nobody puts to
// reads as an actor's wait, and so does a put to a full inbox nobody takes
// from.
func TestDeadlock_AnActorWaitingForAMessageIsReported(t *testing.T) {
	r := startMainLine(t, func(fr *Frame) {
		ActorInboxTake(fr, newInbox(1))
	})
	wantReport(t, reportOf(t, r.fault(t)), "main waits for a message to its actor")
	r = startMainLine(t, func(fr *Frame) {
		in := newInbox(1)
		ActorInboxPut(fr, in, int64(1))
		ActorInboxPut(fr, in, int64(2))
	})
	wantReport(t, reportOf(t, r.fault(t)), "main waits for room in an actor's inbox")
}

// TestDeadlock_ATakeAPutAfterFeedsIsNotReported: an actor waiting for a
// delayed message is not deadlocked, and takes it when its time comes.
func TestDeadlock_ATakeAPutAfterFeedsIsNotReported(t *testing.T) {
	settleRegistry(t)
	synctest.Test(t, func(t *testing.T) {
		fr := NewFrame(context.Background())
		end := MainLine(fr, "the test")
		defer end()
		in := newInbox(1)
		ActorInboxPutAfter(nil, in, Duration(time.Hour), int64(7))
		start := time.Now()
		var got Value
		if err := recoverFault(func() { got = ActorInboxTake(fr, in) }); err != nil {
			t.Fatalf("the take faulted: %s", err.Msg)
		}
		if got != int64(7) {
			t.Errorf("the take answered %v, want 7", got)
		}
		if waited := time.Since(start); waited != time.Hour {
			t.Errorf("the take waited %v, want 1h", waited)
		}
	})
}

// TestDeadlock_APutAfterItsRunDroppedFeedsNothing: a message the actor
// sent itself, dropped as its run ended, no longer feeds the inbox, so a
// take nothing else can end is reported.
func TestDeadlock_APutAfterItsRunDroppedFeedsNothing(t *testing.T) {
	r := startMainLine(t, func(fr *Frame) {
		in := newInbox(1)
		s, e := servedBy(fr, in)
		ActorInboxPutAfter(fr, in, Duration(time.Hour), int64(7))
		s.endRun(e)
		ActorInboxTake(fr, in)
	})
	wantReport(t, reportOf(t, r.fault(t)), "main waits for a message to its actor")
}
