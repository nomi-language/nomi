package rt

import (
	"context"
	"testing"
	"testing/synctest"
)

// A put waits while the queue is full and goes on when a take makes room;
// a close wakes a waiting put, which answers false.
func TestStreamQueue_APutWaitsForRoom(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		fr := NewFrame(context.Background())
		q := StreamQueueNew(SmallInt(1))
		StreamQueuePut(fr, q, int64(1))
		put := make(chan bool)
		go func() { put <- StreamQueuePut(NewFrame(context.Background()), q, int64(2)) }()
		synctest.Wait()
		select {
		case <-put:
			t.Fatal("a put on a full queue did not wait")
		default:
		}
		if got := StreamQueueTake(fr, q); got == nil || got.Head != int64(1) {
			t.Fatalf("the first take answered %v, want [1]", got)
		}
		if !<-put {
			t.Fatal("the waiting put answered false on an open queue")
		}
		go func() { put <- StreamQueuePut(NewFrame(context.Background()), q, int64(3)) }()
		synctest.Wait()
		StreamQueueClose(q)
		if <-put {
			t.Fatal("a put the close woke answered true")
		}
		if got := StreamQueueTake(fr, q); got == nil || got.Head != int64(2) {
			t.Fatalf("a take after the close answered %v, want [2]", got)
		}
		if got := StreamQueueTake(fr, q); got != nil {
			t.Fatalf("a take of a drained closed queue answered %v, want []", got)
		}
	})
}

// A take its cancellation stops takes nothing: the value put after it is
// the next take's.
func TestStreamQueue_ACanceledTakeTakesNothing(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		q := StreamQueueNew(SmallInt(1))
		ctx, cancel := context.WithCancel(context.Background())
		done := make(chan any)
		go func() {
			defer func() { done <- recover() }()
			StreamQueueTake(NewFrame(ctx), q)
		}()
		synctest.Wait()
		cancel()
		if <-done == nil {
			t.Fatal("a canceled take returned")
		}
		fr := NewFrame(context.Background())
		StreamQueuePut(fr, q, int64(4))
		if got := StreamQueueTake(fr, q); got == nil || got.Head != int64(4) {
			t.Fatalf("the take after a canceled one answered %v, want [4]", got)
		}
	})
}
