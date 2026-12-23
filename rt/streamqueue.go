package rt

import "fmt"

// StreamQueue is std/streams/host's `Queue<T>`: the values a std::streams
// `Stream` holds between its producer and its reader, in the order they
// were put. It is the bounded queue of queue.go under named entry points,
// with its waits, its close and its deadlock reports: a put waits while the
// queue is full, a take while it is empty, and closing it wakes both. A value is held as the machine's own,
// so the queue has no Go type parameter.
//
// Its waits pass no Site, since a host call's adapter has none to give, so
// a deadlock report names what a stream's task waits for and not where.
type StreamQueue struct{ c *queue }

// StreamQueueNew is `Queue.new(capacity)`: an open queue that holds up to
// capacity values before a put waits; at zero every put waits for a take.
func StreamQueueNew(capacity Int) StreamQueue {
	n, ok := capacity.Int64()
	if !ok || n < 0 {
		Trap(fmt.Sprintf("Queue.new: a capacity of %s values", capacity))
	}
	return StreamQueue{c: newQueue(n)}
}

// StreamQueuePut is `Queue.put?(queue, value)`: v is queued, waiting while
// the queue is full, and the call answers true; false, dropping v, when the
// queue is closed, or closes while the put waits. The wait is a
// cancellation point, as every wait is.
func StreamQueuePut(fr *Frame, q StreamQueue, v Value) bool {
	return q.c.put(fr, waitStreamRoom, Site{}, v, nil)
}

// StreamQueueTake is `Queue.take(queue)`: a list of the first value queued,
// waiting for one, and the empty list once the queue is closed and every
// value in it taken. A list, since an adapter cannot build an Option of a
// type parameter. A take its cancellation stops has taken nothing.
func StreamQueueTake(fr *Frame, q StreamQueue) *List[Value] {
	v, ok := q.c.take(fr, waitStreamValue, Site{})
	if !ok {
		return nil
	}
	return Cons(v, nil)
}

// StreamQueueClose is `Queue.close(queue)`: no value is queued after it,
// the values queued already are still taken, and a waiting put answers
// false. Closing a closed queue does nothing.
func StreamQueueClose(q StreamQueue) Unit {
	q.c.close()
	return Unit{}
}

// StreamQueueClosed is `Queue.closed?(queue)`: whether the queue is closed,
// whatever it still holds.
func StreamQueueClosed(q StreamQueue) bool {
	return q.c.isClosed()
}

// StreamQueueCloser is `Queue.closer(queue)`: the Closer `ConcurrentScope.serve`
// takes, which closes the queue when the scope begins to end (served.go).
func StreamQueueCloser(q StreamQueue) Closer {
	return Closer{q: q.c}
}
