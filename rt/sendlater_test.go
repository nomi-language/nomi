package rt

import (
	"context"
	"testing"
	"testing/synctest"
	"time"
)

// The queue's puts that never wait, which std::actors' `Actor.cast_now`
// and `Actor.cast_after` are made of (ActorInboxPutNow, ActorInboxPutAfter):
// putNow and enqueueAfter.

// TestQueuePutNow_AnswersWhetherItQueued: a put with room answers that it
// queued, one to a full queue that it did not and leaves the queue as it
// was, and one to a closed queue that the queue is closed.
func TestQueuePutNow_AnswersWhetherItQueued(t *testing.T) {
	q := newQueue(1)
	if sent, open := q.putNow(int64(1)); !sent || !open {
		t.Fatalf("a put with room answered (%v, %v), want (true, true)", sent, open)
	}
	if sent, open := q.putNow(int64(2)); sent || !open {
		t.Fatalf("a put to a full queue answered (%v, %v), want (false, true)", sent, open)
	}
	q.close()
	if sent, open := q.putNow(int64(3)); sent || open {
		t.Fatalf("a put to a closed queue answered (%v, %v), want (false, false)", sent, open)
	}
	if got, closed := takeAllQueued(t, q); !equalInts(got, []int64{1}) || !closed {
		t.Errorf("read %v (closed %v), want [1] and closed", got, closed)
	}
}

// TestQueuePutNow_HandsToAWaitingTake: on a queue with no buffer a put
// queues when a take waits, and does not when none does.
func TestQueuePutNow_HandsToAWaitingTake(t *testing.T) {
	q := newQueue(0)
	if sent, _ := q.putNow(int64(1)); sent {
		t.Fatal("a put with no take waiting queued")
	}
	took := make(chan Option[int64], 1)
	go func() {
		took <- takeOpt[int64](NewFrame(context.Background()), Site{}, q)
	}()
	waitsOn(t, q, true)
	if sent, _ := q.putNow(int64(2)); !sent {
		t.Fatal("a put to a waiting take did not queue")
	}
	if got := <-took; got.Tag != TagSome || got.Some != 2 {
		t.Errorf("the take got %+v, want Some(2)", got)
	}
}

// TestQueueEnqueueAfter_QueuesOnceItsWaitHasPassed: on a virtual clock,
// the value is not there before its wait has passed and is there after,
// and a wait of zero or less queues it at once.
func TestQueueEnqueueAfter_QueuesOnceItsWaitHasPassed(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		q := newQueue(4)
		q.enqueueAfter(Duration(time.Second), int64(1), nil)
		q.enqueueAfter(0, int64(2), nil)
		q.enqueueAfter(-Duration(time.Second), int64(3), nil)
		if got, _ := takeAllQueued(t, q); !equalInts(got, []int64{2, 3}) {
			t.Fatalf("read %v at once, want [2 3]", got)
		}
		time.Sleep(time.Second - time.Nanosecond)
		synctest.Wait()
		if got, _ := takeAllQueued(t, q); len(got) != 0 {
			t.Fatalf("read %v before the wait passed, want nothing", got)
		}
		time.Sleep(time.Nanosecond)
		synctest.Wait()
		if got, _ := takeAllQueued(t, q); !equalInts(got, []int64{1}) {
			t.Fatalf("read %v once the wait passed, want [1]", got)
		}
	})
}

// TestQueueEnqueueAfter_QueuesPastAFullBuffer: a timer that fires on a
// full queue queues its value past the capacity, after what is buffered,
// and does not wait.
func TestQueueEnqueueAfter_QueuesPastAFullBuffer(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		fr := NewFrame(context.Background())
		q := newQueue(1)
		testPut(fr, Site{}, q, int64(1))
		q.enqueueAfter(Duration(time.Second), int64(2), nil)
		time.Sleep(time.Second)
		synctest.Wait()
		if got, _ := takeAllQueued(t, q); !equalInts(got, []int64{1, 2}) {
			t.Fatalf("read %v, want [1 2]", got)
		}
	})
}

// TestQueueEnqueueAfter_DropsOnAClosedQueue: a value whose queue closed
// before its timer fired is dropped, and so is one put after a close,
// which arms no timer.
func TestQueueEnqueueAfter_DropsOnAClosedQueue(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		q := newQueue(2)
		q.enqueueAfter(Duration(time.Second), int64(1), nil)
		q.close()
		q.enqueueAfter(Duration(time.Second), int64(2), nil)
		q.enqueueAfter(0, int64(3), nil)
		time.Sleep(2 * time.Second)
		synctest.Wait()
		if got, closed := takeAllQueued(t, q); len(got) != 0 || !closed {
			t.Fatalf("read %v (closed %v), want nothing and closed", got, closed)
		}
		tasks.mu.Lock()
		fed := q.fed
		tasks.mu.Unlock()
		if fed != 0 {
			t.Errorf("the queue is fed %d times once its timers have fired, want 0", fed)
		}
	})
}

// TestDeadlock_ATakeAnEnqueueAfterFeedsIsNotReported: a main line waiting
// on a queue a pending enqueueAfter will put on is not deadlocked, and the
// value arrives when its time comes.
func TestDeadlock_ATakeAnEnqueueAfterFeedsIsNotReported(t *testing.T) {
	settleRegistry(t)
	synctest.Test(t, func(t *testing.T) {
		fr := NewFrame(context.Background())
		end := MainLine(fr, "the test")
		defer end()
		q := newQueue(0)
		q.enqueueAfter(Duration(time.Hour), int64(7), nil)
		start := time.Now()
		var got Option[int64]
		if err := recoverFault(func() {
			got = takeOpt[int64](fr, at(5), q)
		}); err != nil {
			t.Fatalf("the take faulted: %s", err.Msg)
		}
		if got.Tag != TagSome || got.Some != 7 {
			t.Errorf("the take answered %+v, want Some(7)", got)
		}
		if waited := time.Since(start); waited != time.Hour {
			t.Errorf("the take waited %v, want 1h", waited)
		}
	})
}
