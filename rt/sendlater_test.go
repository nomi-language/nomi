package rt

import (
	"context"
	"testing"
	"testing/synctest"
	"time"
)

// std/channels' std-internal sends that never wait, which std::actors'
// `Actor.cast_now` and `Actor.cast_after` are made of: SenderSendNow and
// SenderSendAfter.

// TestSenderSendNow_AnswersWhetherItQueued: a send with room answers
// Ok(True), one to a full channel Ok(False) and leaves the channel as it
// was, and one to a closed channel Err.
func TestSenderSendNow_AnswersWhetherItQueued(t *testing.T) {
	ch := ChannelBuffered[int64](1)
	if got := SenderSendNow(ch.Sender, 1); got.Tag != TagOk || !got.Ok {
		t.Fatalf("a send with room answered %+v, want Ok(true)", got)
	}
	if got := SenderSendNow(ch.Sender, 2); got.Tag != TagOk || got.Ok {
		t.Fatalf("a send to a full channel answered %+v, want Ok(false)", got)
	}
	SenderClose(ch.Sender)
	if got := SenderSendNow(ch.Sender, 3); got.Tag != TagErr {
		t.Fatalf("a send to a closed channel answered %+v, want Err", got)
	}
	if got, closed := receiveAll(t, ch); !equalInts(got, []int64{1}) || !closed {
		t.Errorf("read %v (closed %v), want [1] and closed", got, closed)
	}
}

// TestSenderSendNow_HandsToAWaitingReceiver: on a channel with no buffer a
// send answers Ok(True) when a receiver waits, and Ok(False) when none does.
func TestSenderSendNow_HandsToAWaitingReceiver(t *testing.T) {
	ch := ChannelUnbuffered[int64]()
	if got := SenderSendNow(ch.Sender, 1); got.Tag != TagOk || got.Ok {
		t.Fatalf("a send with no receiver answered %+v, want Ok(false)", got)
	}
	received := make(chan Option[int64], 1)
	go func() {
		received <- ReceiverReceive(NewFrame(context.Background()), Site{}, ch.Receiver)
	}()
	for {
		ch.Sender.c.mu.Lock()
		waiting := ch.Sender.c.recvq.head != nil
		ch.Sender.c.mu.Unlock()
		if waiting {
			break
		}
		time.Sleep(time.Millisecond)
	}
	if got := SenderSendNow(ch.Sender, 2); got.Tag != TagOk || !got.Ok {
		t.Fatalf("a send to a waiting receiver answered %+v, want Ok(true)", got)
	}
	if got := <-received; got.Tag != TagSome || got.Some != 2 {
		t.Errorf("the receiver got %+v, want Some(2)", got)
	}
}

// TestSenderSendAfter_QueuesOnceItsWaitHasPassed: on a virtual clock, the
// value is not there before its wait has passed and is there after, and a
// wait of zero or less queues it at once.
func TestSenderSendAfter_QueuesOnceItsWaitHasPassed(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		ch := ChannelBuffered[int64](4)
		SenderSendAfter(ch.Sender, Duration(time.Second), 1)
		SenderSendAfter(ch.Sender, 0, 2)
		SenderSendAfter(ch.Sender, -Duration(time.Second), 3)
		if got, _ := receiveAll(t, ch); !equalInts(got, []int64{2, 3}) {
			t.Fatalf("read %v at once, want [2 3]", got)
		}
		time.Sleep(time.Second - time.Nanosecond)
		synctest.Wait()
		if got, _ := receiveAll(t, ch); len(got) != 0 {
			t.Fatalf("read %v before the wait passed, want nothing", got)
		}
		time.Sleep(time.Nanosecond)
		synctest.Wait()
		if got, _ := receiveAll(t, ch); !equalInts(got, []int64{1}) {
			t.Fatalf("read %v once the wait passed, want [1]", got)
		}
	})
}

// TestSenderSendAfter_QueuesPastAFullBuffer: a timer that fires on a full
// channel queues its value past the capacity, after what is buffered, and
// does not wait.
func TestSenderSendAfter_QueuesPastAFullBuffer(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		fr := NewFrame(context.Background())
		ch := ChannelBuffered[int64](1)
		SenderSend(fr, Site{}, ch.Sender, 1)
		SenderSendAfter(ch.Sender, Duration(time.Second), 2)
		time.Sleep(time.Second)
		synctest.Wait()
		if got, _ := receiveAll(t, ch); !equalInts(got, []int64{1, 2}) {
			t.Fatalf("read %v, want [1 2]", got)
		}
	})
}

// TestSenderSendAfter_DropsOnAClosedChannel: a value whose channel closed
// before its timer fired is dropped, and so is one sent to a channel closed
// already, which arms no timer.
func TestSenderSendAfter_DropsOnAClosedChannel(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		ch := ChannelBuffered[int64](2)
		SenderSendAfter(ch.Sender, Duration(time.Second), 1)
		SenderClose(ch.Sender)
		SenderSendAfter(ch.Sender, Duration(time.Second), 2)
		SenderSendAfter(ch.Sender, 0, 3)
		time.Sleep(2 * time.Second)
		synctest.Wait()
		if got, closed := receiveAll(t, ch); len(got) != 0 || !closed {
			t.Fatalf("read %v (closed %v), want nothing and closed", got, closed)
		}
		tasks.mu.Lock()
		fed := ch.Sender.c.fed
		tasks.mu.Unlock()
		if fed != 0 {
			t.Errorf("the channel is fed %d times once its timers have fired, want 0", fed)
		}
	})
}

// TestDeadlock_AReceiveASendAfterFeedsIsNotReported: a main line waiting
// on a channel a pending SenderSendAfter will send on is not deadlocked,
// and the value arrives when its time comes.
func TestDeadlock_AReceiveASendAfterFeedsIsNotReported(t *testing.T) {
	settleRegistry(t)
	synctest.Test(t, func(t *testing.T) {
		fr := NewFrame(context.Background())
		end := MainLine(fr, "the test")
		defer end()
		ch := ChannelUnbuffered[int64]()
		SenderSendAfter(ch.Sender, Duration(time.Hour), 7)
		start := time.Now()
		var got Option[int64]
		if err := recoverFault(func() {
			got = ReceiverReceive(fr, at(5), ch.Receiver)
		}); err != nil {
			t.Fatalf("the receive faulted: %s", err.Msg)
		}
		if got.Tag != TagSome || got.Some != 7 {
			t.Errorf("the receive answered %+v, want Some(7)", got)
		}
		if waited := time.Since(start); waited != time.Hour {
			t.Errorf("the receive waited %v, want 1h", waited)
		}
	})
}
