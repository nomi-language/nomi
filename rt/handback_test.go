package rt

import (
	"context"
	"testing"
)

// takeAllQueued takes what q holds without waiting: what a reader reads
// before it would wait, and whether q then reads as closed.
func takeAllQueued(t *testing.T, q *queue) (got []int64, closed bool) {
	t.Helper()
	for range 100 {
		q.mu.Lock()
		v, ok, woke, ready := q.tryTakeLocked()
		q.mu.Unlock()
		if woke != nil {
			woke.p.release()
		}
		if !ready {
			return got, false
		}
		if !ok {
			return got, true
		}
		got = append(got, v.(int64))
	}
	t.Fatal("the queue never ran dry")
	return nil, false
}

func equalInts(a, b []int64) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i] != b[i] {
			return false
		}
	}
	return true
}

// TestQueueEnqueue_QueuesPastCapacityInOrder: an enqueue to a full queue,
// as an actor's hand-back is, returns at once, and a reader reads it after
// the values already buffered, then the ones enqueued after it.
func TestQueueEnqueue_QueuesPastCapacityInOrder(t *testing.T) {
	fr := NewFrame(context.Background())
	q := newQueue(2)
	testPut(fr, Site{}, q, int64(1))
	testPut(fr, Site{}, q, int64(2))
	q.enqueue(int64(3), true)
	q.enqueue(int64(4), true)
	if got, _ := takeAllQueued(t, q); !equalInts(got, []int64{1, 2, 3, 4}) {
		t.Errorf("read %v, want [1 2 3 4]", got)
	}
	// With room again, a put and an enqueue take the buffer as usual.
	q.enqueue(int64(5), true)
	testPut(fr, Site{}, q, int64(6))
	if got, _ := takeAllQueued(t, q); !equalInts(got, []int64{5, 6}) {
		t.Errorf("read %v, want [5 6]", got)
	}
}

// TestQueueEnqueue_GoesAheadOfAWaitingPut: a put that waits for room is
// read after a value enqueued while it waited.
func TestQueueEnqueue_GoesAheadOfAWaitingPut(t *testing.T) {
	fr := NewFrame(context.Background())
	q := newQueue(1)
	testPut(fr, Site{}, q, int64(1))
	put := make(chan struct{})
	go func() {
		testPut(NewFrame(context.Background()), Site{}, q, int64(3))
		close(put)
	}()
	waitsOn(t, q, false)
	q.enqueue(int64(2), true)
	var got []int64
	for range 3 {
		got = append(got, takeOpt[int64](fr, Site{}, q).Some)
	}
	<-put
	if !equalInts(got, []int64{1, 2, 3}) {
		t.Errorf("read %v, want [1 2 3]", got)
	}
}

// TestQueueEnqueue_WakesAWaitingReader: on a queue with no buffer an
// enqueue goes to a reader that waits, and with none it waits for one.
func TestQueueEnqueue_WakesAWaitingReader(t *testing.T) {
	fr := NewFrame(context.Background())
	q := newQueue(0)
	q.enqueue(int64(1), true)
	if got := takeOpt[int64](fr, Site{}, q); got.Tag != TagSome || got.Some != 1 {
		t.Errorf("read %v, want Some(1)", got)
	}
	read := make(chan Option[int64])
	go func() { read <- takeOpt[int64](NewFrame(context.Background()), Site{}, q) }()
	waitsOn(t, q, true)
	q.enqueue(int64(2), true)
	if got := <-read; got.Tag != TagSome || got.Some != 2 {
		t.Errorf("the waiting reader read %v, want Some(2)", got)
	}
}

// TestQueueEnqueue_ReachesAReaderDrainingAClosedQueue: an enqueue that
// says closedToo, an actor's hand-back, to a closed queue is read before
// the close, as a buffered value is; one that does not is dropped.
func TestQueueEnqueue_ReachesAReaderDrainingAClosedQueue(t *testing.T) {
	fr := NewFrame(context.Background())
	q := newQueue(1)
	testPut(fr, Site{}, q, int64(1))
	q.close()
	if !q.enqueue(int64(2), true) {
		t.Error("an enqueue to a closed queue that said closedToo answered false")
	}
	if q.enqueue(int64(3), false) {
		t.Error("an enqueue to a closed queue answered true")
	}
	got, closed := takeAllQueued(t, q)
	if !equalInts(got, []int64{1, 2}) || !closed {
		t.Errorf("read %v then closed %v, want [1 2] then closed", got, closed)
	}
}
