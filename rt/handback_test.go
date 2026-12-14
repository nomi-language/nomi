package rt

import (
	"context"
	"testing"
)

// receiveAll drains c's receiver until it is empty, without waiting:
// what a reader reads before it would wait, and whether the channel then
// reads as closed.
func receiveAll(t *testing.T, ch Channel[int64]) (got []int64, closed bool) {
	t.Helper()
	c := ch.Receiver.c
	for range 100 {
		c.mu.Lock()
		v, ok, woke, ready := c.tryReceiveLocked()
		c.mu.Unlock()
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
	t.Fatal("the channel never ran dry")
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

// TestSenderHandBack_QueuesPastCapacityInOrder: a hand-back to a full
// channel returns at once, and a reader reads it after the values already
// buffered, then the ones handed back after it.
func TestSenderHandBack_QueuesPastCapacityInOrder(t *testing.T) {
	fr := NewFrame(context.Background())
	ch := ChannelBuffered[int64](2)
	SenderSend(fr, Site{}, ch.Sender, 1)
	SenderSend(fr, Site{}, ch.Sender, 2)
	SenderHandBack(ch.Sender, 3)
	SenderHandBack(ch.Sender, 4)
	if got, _ := receiveAll(t, ch); !equalInts(got, []int64{1, 2, 3, 4}) {
		t.Errorf("read %v, want [1 2 3 4]", got)
	}
	// With room again, a send and a hand-back take the buffer as usual.
	SenderHandBack(ch.Sender, 5)
	SenderSend(fr, Site{}, ch.Sender, 6)
	if got, _ := receiveAll(t, ch); !equalInts(got, []int64{5, 6}) {
		t.Errorf("read %v, want [5 6]", got)
	}
}

// TestSenderHandBack_GoesAheadOfAWaitingSend: a send that waits for room
// is read after a value handed back while it waited.
func TestSenderHandBack_GoesAheadOfAWaitingSend(t *testing.T) {
	fr := NewFrame(context.Background())
	ch := ChannelBuffered[int64](1)
	SenderSend(fr, Site{}, ch.Sender, 1)
	sent := make(chan struct{})
	go func() {
		SenderSend(NewFrame(context.Background()), Site{}, ch.Sender, 3)
		close(sent)
	}()
	for {
		ch.Sender.c.mu.Lock()
		waiting := ch.Sender.c.sendq.head != nil
		ch.Sender.c.mu.Unlock()
		if waiting {
			break
		}
	}
	SenderHandBack(ch.Sender, 2)
	var got []int64
	for range 3 {
		got = append(got, ReceiverReceive(fr, Site{}, ch.Receiver).Some)
	}
	<-sent
	if !equalInts(got, []int64{1, 2, 3}) {
		t.Errorf("read %v, want [1 2 3]", got)
	}
}

// TestSenderHandBack_WakesAWaitingReader: on an unbuffered channel a
// hand-back goes to a reader that waits, and with none it waits for one.
func TestSenderHandBack_WakesAWaitingReader(t *testing.T) {
	fr := NewFrame(context.Background())
	ch := ChannelUnbuffered[int64]()
	SenderHandBack(ch.Sender, 1)
	if got := ReceiverReceive(fr, Site{}, ch.Receiver); got.Tag != TagSome || got.Some != 1 {
		t.Errorf("read %v, want Some(1)", got)
	}
	read := make(chan Option[int64])
	go func() { read <- ReceiverReceive(NewFrame(context.Background()), Site{}, ch.Receiver) }()
	for {
		ch.Sender.c.mu.Lock()
		waiting := ch.Sender.c.recvq.head != nil
		ch.Sender.c.mu.Unlock()
		if waiting {
			break
		}
	}
	SenderHandBack(ch.Sender, 2)
	if got := <-read; got.Tag != TagSome || got.Some != 2 {
		t.Errorf("the waiting reader read %v, want Some(2)", got)
	}
}

// TestSenderHandBack_ReachesAReaderDrainingAClosedChannel: a hand-back to
// a closed channel is read before the close, as a buffered value is.
func TestSenderHandBack_ReachesAReaderDrainingAClosedChannel(t *testing.T) {
	fr := NewFrame(context.Background())
	ch := ChannelBuffered[int64](1)
	SenderSend(fr, Site{}, ch.Sender, 1)
	SenderClose(ch.Sender)
	SenderHandBack(ch.Sender, 2)
	got, closed := receiveAll(t, ch)
	if !equalInts(got, []int64{1, 2}) || !closed {
		t.Errorf("read %v then closed %v, want [1 2] then closed", got, closed)
	}
}
