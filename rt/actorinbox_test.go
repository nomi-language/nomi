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
		ActorInboxPutAfter(in, Duration(time.Second), int64(1))
		ActorInboxPutAfter(in, 0, int64(2))
		ActorInboxPutAfter(in, Duration(2*time.Second), int64(3))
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
		ActorInboxPutAfter(in, Duration(time.Second), int64(5))
		ActorInboxClose(in)
		ActorInboxPutAfter(in, Duration(time.Second), int64(6))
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

// TestActorInbox_TheCloserClosesTheInbox: the Closer `ConcurrentScope.serve` takes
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
		ActorInboxPutAfter(in, Duration(time.Hour), int64(7))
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
