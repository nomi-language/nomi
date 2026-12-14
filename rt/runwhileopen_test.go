package rt

import (
	"context"
	"sync/atomic"
	"testing"
)

// TaskRunWhileOpen runs a body on the caller's goroutine until a channel
// closes, as std::actors runs a call's handler for its caller.

// TestTaskRunWhileOpen_AClosedChannelRunsNothing: a caller that withdrew
// before the handler started gets no run of it.
func TestTaskRunWhileOpen_AClosedChannelRunsNothing(t *testing.T) {
	fr := NewFrame(context.Background())
	ch := ChannelUnbuffered[Unit]()
	SenderClose(ch.Sender)
	ran := false
	out := TaskRunWhileOpen(fr, Site{}, ch.Receiver, func(*Frame) int64 {
		ran = true
		return 1
	})
	if ran {
		t.Error("the body ran on a channel closed before the call")
	}
	if out.Tag != TagCanceled {
		t.Errorf("the answer's tag is %d, want TagCanceled (%d)", out.Tag, TagCanceled)
	}
}

// TestTaskRunWhileOpen_ClosingStopsTheBodyAndRunsItsDefers: a close while
// the body computes, waiting on nothing, stops it at its next safe point,
// its deferred cleanup runs, and the answer is Canceled. The same holds for
// a body that waits.
func TestTaskRunWhileOpen_ClosingStopsTheBodyAndRunsItsDefers(t *testing.T) {
	for _, c := range []struct {
		name string
		work func(*Frame)
	}{
		{"computing", func(fr *Frame) {
			for {
				SafePoint(fr)
			}
		}},
		{"waiting", func(fr *Frame) {
			never := ChannelUnbuffered[Unit]()
			ReceiverReceive(fr, Site{}, never.Receiver)
		}},
	} {
		t.Run(c.name, func(t *testing.T) {
			fr := NewFrame(context.Background())
			ch := ChannelUnbuffered[Unit]()
			started := make(chan struct{})
			go func() {
				<-started
				SenderClose(ch.Sender)
			}()
			var cleaned, after atomic.Bool
			out := TaskRunWhileOpen(fr, Site{}, ch.Receiver, func(body *Frame) int64 {
				defer cleaned.Store(true)
				close(started)
				c.work(body)
				after.Store(true)
				return 1
			})
			if out.Tag != TagCanceled {
				t.Errorf("the answer's tag is %d, want TagCanceled (%d)", out.Tag, TagCanceled)
			}
			if !cleaned.Load() {
				t.Error("the body's deferred cleanup did not run")
			}
			if after.Load() {
				t.Error("the body went on past the point it was stopped at")
			}
			if fr.Ended() {
				t.Error("the close ended the caller's own frame")
			}
		})
	}
}

// TestTaskRunWhileOpen_ANormalReturnLeavesNothingRegistered: a body that
// returns answers its value and leaves no hook on the channel, so a later
// close cancels nothing.
func TestTaskRunWhileOpen_ANormalReturnLeavesNothingRegistered(t *testing.T) {
	fr := NewFrame(context.Background())
	ch := ChannelUnbuffered[Unit]()
	var bodyFrame *Frame
	out := TaskRunWhileOpen(fr, Site{}, ch.Receiver, func(body *Frame) int64 {
		bodyFrame = body
		return 42
	})
	if out.Tag != TagCompleted || out.Completed != 42 {
		t.Fatalf("the answer is tag %d with %d, want Completed(42)", out.Tag, out.Completed)
	}
	ch.Sender.c.mu.Lock()
	hooks := len(ch.Sender.c.closeHooks)
	ch.Sender.c.mu.Unlock()
	if hooks != 0 {
		t.Errorf("%d close hooks are left on the channel after a normal return", hooks)
	}
	SenderClose(ch.Sender)
	if bodyFrame.Stopping() {
		t.Error("the body's stop flag was set on the normal path")
	}
}

// TestTaskRunWhileOpen_ATrapIsFailed: a trap in the body is the answer, as
// a task's trap is its outcome, and does not reach the caller.
func TestTaskRunWhileOpen_ATrapIsFailed(t *testing.T) {
	fr := NewFrame(context.Background())
	ch := ChannelUnbuffered[Unit]()
	out := TaskRunWhileOpen(fr, Site{}, ch.Receiver, func(*Frame) int64 {
		Trap("line 3: boom")
		return 1
	})
	if out.Tag != TagFailed || out.Failed.Tag != TagErrored || out.Failed.Msg != "line 3: boom" {
		t.Errorf("the answer is tag %d with failure {%d, %q}, want Failed(Errored(\"line 3: boom\"))",
			out.Tag, out.Failed.Tag, out.Failed.Msg)
	}
}

// TestTaskRunWhileOpen_TheCallersOwnCancellationPassesThrough: canceling
// the task that runs the body stops the body and unwinds that task, which
// settles Canceled, rather than answering Canceled to it.
func TestTaskRunWhileOpen_TheCallersOwnCancellationPassesThrough(t *testing.T) {
	block := EnterScope(NewFrame(context.Background()))
	ch := ChannelUnbuffered[Unit]()
	started := make(chan struct{})
	var cleaned, answered atomic.Bool
	h := TaskSpawn(block, Site{}, func(task *Frame) Unit {
		TaskRunWhileOpen(task, Site{}, ch.Receiver, func(body *Frame) Unit {
			defer cleaned.Store(true)
			close(started)
			never := ChannelUnbuffered[Unit]()
			ReceiverReceive(body, Site{}, never.Receiver)
			return Unit{}
		})
		answered.Store(true)
		return Unit{}
	})
	<-started
	TaskCancel(h)
	ScopeExit(block, Site{})
	if h.t.tag != TagCanceled {
		t.Errorf("the task settled as tag %d, want TagCanceled (%d)", h.t.tag, TagCanceled)
	}
	if answered.Load() {
		t.Error("TaskRunWhileOpen answered a task that was itself canceled")
	}
	if !cleaned.Load() {
		t.Error("the body's deferred cleanup did not run")
	}
}
