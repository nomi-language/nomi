package rt

import (
	"context"
	"testing"
	"time"
)

// Helpers for the tests of the queue (queue.go) and its users. A test puts
// and takes as a stream's producer and reader do, with their wait kinds.

// testPut puts v on q at site, as a stream's producer does.
func testPut(fr *Frame, site Site, q *queue, v any) bool {
	return q.put(fr, waitStreamRoom, site, v, nil)
}

// testTake takes the next value from q at site, as a stream's reader does:
// ok is false once q is closed and drained.
func testTake(fr *Frame, site Site, q *queue) (any, bool) {
	return q.take(fr, waitStreamValue, site)
}

// takeWithin is what a take from q answers within wait: the value and true,
// nil and false for a closed queue, or timedOut when nothing came. The take
// runs on a frame of its own, which the wait's end cancels; a value it took
// as the wait ended is answered, never lost.
func takeWithin(q *queue, wait time.Duration) (v any, ok, timedOut bool) {
	ctx, cancel := context.WithCancel(context.Background())
	type answer struct {
		v        any
		ok, done bool
	}
	got := make(chan answer, 1)
	go func() {
		took := false
		defer func() {
			if !took {
				recover()
				got <- answer{}
			}
		}()
		v, ok := testTake(NewFrame(ctx), Site{}, q)
		took = true
		got <- answer{v, ok, true}
	}()
	timer := time.NewTimer(wait)
	defer timer.Stop()
	var a answer
	select {
	case a = <-got:
	case <-timer.C:
		cancel()
		a = <-got
	}
	cancel()
	return a.v, a.ok, !a.done
}

// waitsOn waits until a put waits on q, or with taking, a take.
func waitsOn(t *testing.T, q *queue, taking bool) {
	t.Helper()
	deadline := time.Now().Add(10 * time.Second)
	for {
		q.mu.Lock()
		waits := q.putq.head != nil
		if taking {
			waits = q.takeq.head != nil
		}
		q.mu.Unlock()
		if waits {
			return
		}
		if time.Now().After(deadline) {
			t.Fatal("nothing came to wait on the queue")
		}
		time.Sleep(50 * time.Microsecond)
	}
}

// takeOpt is testTake's answer as an Option of T: None once q is closed
// and drained.
func takeOpt[T any](fr *Frame, site Site, q *queue) Option[T] {
	v, ok := testTake(fr, site, q)
	if !ok {
		return None[T]()
	}
	return Some(v.(T))
}
