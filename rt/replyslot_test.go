package rt

import (
	"context"
	"runtime"
	"sync"
	"sync/atomic"
	"testing"
)

// A ReplySlot is one call's answer: the caller waits on it, the handler
// answers it in ReplySlotRun, and the caller withdraws from it when it
// leaves without the answer.

// stateOf reads slot's state under its lock.
func stateOf(slot ReplySlot) slotState {
	slot.s.mu.Lock()
	defer slot.s.mu.Unlock()
	return slot.s.state
}

// untilWaiting returns once a caller waits on slot.
func untilWaiting(slot ReplySlot) {
	for {
		slot.s.mu.Lock()
		parked := slot.s.q.head != nil
		slot.s.mu.Unlock()
		if parked {
			return
		}
		runtime.Gosched()
	}
}

// TestReplySlot_Transitions: each move from each state, made in order on
// one goroutine, and what each operation answers.
func TestReplySlot_Transitions(t *testing.T) {
	fr := NewFrame(context.Background())
	t.Run("answered then waited for", func(t *testing.T) {
		slot := ReplySlotNew()
		if !ReplySlotAnswer(slot, int64(7)) {
			t.Fatal("answering a waiting slot answered false")
		}
		if stateOf(slot) != slotAnswered {
			t.Fatalf("state %d after an answer, want answered", stateOf(slot))
		}
		if !ReplySlotWait(fr, slot) || ReplySlotValue(slot) != int64(7) {
			t.Fatal("the wait did not give the answer")
		}
		if stateOf(slot) != slotClaimed {
			t.Fatalf("state %d after the wait, want claimed", stateOf(slot))
		}
		if ReplySlotAnswer(slot, int64(8)) {
			t.Error("a second answer answered true, so nobody would take it back")
		}
		if ReplySlotValue(slot) != int64(7) {
			t.Error("a second answer replaced the first")
		}
		if !ReplySlotWithdraw(slot) {
			t.Error("withdrawing from a claimed slot answered false, so a caller stopped before its call returned would lose the answer")
		}
		if ReplySlotWithdraw(slot) {
			t.Error("a second withdrawal answered true")
		}
	})
	t.Run("refused then waited for", func(t *testing.T) {
		slot := ReplySlotNew()
		ReplySlotRefuse(slot, "stopped")
		if ReplySlotWait(fr, slot) || ReplySlotValue(slot) != "stopped" {
			t.Fatal("the wait did not give the refusal")
		}
		ReplySlotRefuse(slot, "again")
		if ReplySlotValue(slot) != "stopped" {
			t.Error("a second refusal replaced the first")
		}
		if ReplySlotWithdraw(slot) {
			t.Error("withdrawing from a refusal the caller took answered true")
		}
	})
	t.Run("waited on then answered", func(t *testing.T) {
		slot := ReplySlotNew()
		go func() {
			untilWaiting(slot)
			ReplySlotAnswer(slot, int64(9))
		}()
		if !ReplySlotWait(fr, slot) || ReplySlotValue(slot) != int64(9) {
			t.Fatal("the waiting caller did not get the answer")
		}
		if stateOf(slot) != slotClaimed {
			t.Errorf("state %d after the wait, want claimed", stateOf(slot))
		}
	})
	t.Run("withdrawn then answered", func(t *testing.T) {
		slot := ReplySlotNew()
		if ReplySlotWithdraw(slot) {
			t.Error("withdrawing from a slot with no answer answered true")
		}
		if ReplySlotAnswer(slot, int64(1)) {
			t.Error("an answer after the caller withdrew answered true, so the actor would not take it back")
		}
		ReplySlotRefuse(slot, "stopped")
		if stateOf(slot) != slotWithdrawn {
			t.Errorf("state %d, want withdrawn", stateOf(slot))
		}
	})
	t.Run("answered then withdrawn", func(t *testing.T) {
		slot := ReplySlotNew()
		ReplySlotAnswer(slot, int64(2))
		if !ReplySlotWithdraw(slot) {
			t.Fatal("withdrawing from an untaken answer answered false, so the caller would not hand it back")
		}
		if ReplySlotValue(slot) != int64(2) {
			t.Error("the untaken answer is lost")
		}
		if ReplySlotWithdraw(slot) {
			t.Error("a second withdrawal answered true")
		}
	})
	t.Run("refused then withdrawn", func(t *testing.T) {
		slot := ReplySlotNew()
		ReplySlotRefuse(slot, "stopped")
		if ReplySlotWithdraw(slot) {
			t.Error("withdrawing from a refusal answered true, as if a value were to be handed back")
		}
	})
}

// TestReplySlot_AnswerAndWithdrawalRaceToOneHandBack: whichever of an
// answer and a withdrawal comes first, exactly one side has the value to
// hand back: the answer when it came second, the withdrawal when it came
// second. Both orders are driven in turn, then the two are raced.
func TestReplySlot_AnswerAndWithdrawalRaceToOneHandBack(t *testing.T) {
	handBacks := func(answered, withdrew bool) int {
		n := 0
		if !answered {
			n++
		}
		if withdrew {
			n++
		}
		return n
	}
	slot := ReplySlotNew()
	answered := ReplySlotAnswer(slot, int64(1))
	withdrew := ReplySlotWithdraw(slot)
	if !answered || !withdrew {
		t.Errorf("answer then withdrawal: answer? %v, withdraw? %v; want true, true (the caller hands back)", answered, withdrew)
	}
	slot = ReplySlotNew()
	withdrew = ReplySlotWithdraw(slot)
	answered = ReplySlotAnswer(slot, int64(1))
	if answered || withdrew {
		t.Errorf("withdrawal then answer: answer? %v, withdraw? %v; want false, false (the actor takes it back)", answered, withdrew)
	}
	const rounds = 2000
	orders := [2]int{}
	for range rounds {
		slot := ReplySlotNew()
		var answered, withdrew bool
		var wg sync.WaitGroup
		wg.Add(2)
		go func() { defer wg.Done(); answered = ReplySlotAnswer(slot, int64(1)) }()
		go func() { defer wg.Done(); withdrew = ReplySlotWithdraw(slot) }()
		wg.Wait()
		if n := handBacks(answered, withdrew); n != 1 {
			t.Fatalf("answer? %v and withdraw? %v hand the value back %d times, want once", answered, withdrew, n)
		}
		if withdrew {
			orders[0]++
		} else {
			orders[1]++
		}
	}
	t.Logf("%d rounds: answer first %d, withdrawal first %d", rounds, orders[0], orders[1])
}

// TestReplySlot_AWaitEndsWithItsTask: a caller canceled while it waits
// unwinds, and the slot is left waiting for its withdrawal.
func TestReplySlot_AWaitEndsWithItsTask(t *testing.T) {
	block := EnterScope(NewFrame(context.Background()))
	slot := ReplySlotNew()
	var returned atomic.Bool
	h := taskSpawn(block, Site{}, func(task *Frame) Unit {
		ReplySlotWait(task, slot)
		returned.Store(true)
		return Unit{}
	})
	untilWaiting(slot)
	TaskCancel(h)
	ScopeExit(block, Site{})
	if h.t.tag != TagCanceled {
		t.Errorf("the waiting task settled as tag %d, want TagCanceled (%d)", h.t.tag, TagCanceled)
	}
	if returned.Load() {
		t.Error("the wait returned to a canceled caller")
	}
	if stateOf(slot) != slotWaiting {
		t.Errorf("state %d after the caller unwound, want waiting until it withdraws", stateOf(slot))
	}
}

// TestReplySlot_ACleanupWaitsThroughTheStop: a deferred call's frame
// (Unstoppable) of a canceled task still waits for the answer.
func TestReplySlot_ACleanupWaitsThroughTheStop(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	cleanup := Unstoppable(NewFrame(ctx))
	slot := ReplySlotNew()
	go func() {
		untilWaiting(slot)
		ReplySlotAnswer(slot, int64(3))
	}()
	if !ReplySlotWait(cleanup, slot) || ReplySlotValue(slot) != int64(3) {
		t.Fatal("the cleanup's wait did not get the answer")
	}
}

// TestReplySlotRun_AWithdrawnSlotRunsNothing: a caller that withdrew
// before the handler started gets no run of it.
func TestReplySlotRun_AWithdrawnSlotRunsNothing(t *testing.T) {
	fr := NewFrame(context.Background())
	slot := ReplySlotNew()
	ReplySlotWithdraw(slot)
	ran := false
	out := ReplySlotRun(fr, slot, func(*Frame) int64 {
		ran = true
		return 1
	})
	if ran {
		t.Error("the body ran for a caller that withdrew before the call")
	}
	if out.Tag != TagCanceled {
		t.Errorf("the answer's tag is %d, want TagCanceled (%d)", out.Tag, TagCanceled)
	}
}

// TestReplySlotRun_AWithdrawalStopsTheBodyAndRunsItsDefers: a withdrawal
// while the body computes, waiting on nothing, stops it at its next safe
// point, its deferred cleanup runs, and the answer is Canceled. The same
// holds for a body that waits.
func TestReplySlotRun_AWithdrawalStopsTheBodyAndRunsItsDefers(t *testing.T) {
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
			never := newQueue(0)
			takeOpt[Unit](fr, Site{}, never)
		}},
	} {
		t.Run(c.name, func(t *testing.T) {
			fr := NewFrame(context.Background())
			slot := ReplySlotNew()
			started := make(chan struct{})
			go func() {
				<-started
				ReplySlotWithdraw(slot)
			}()
			var cleaned, after atomic.Bool
			out := ReplySlotRun(fr, slot, func(body *Frame) int64 {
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
				t.Error("the withdrawal ended the actor's own frame")
			}
		})
	}
}

// TestReplySlotRun_AWithdrawalWhileItRunsIsCanceled: a withdrawal while the
// body runs, before it answers, makes the run Canceled even when the body
// returns before a safe point sees it, and an answer the body sends after
// it answers true: the actor keeps its earlier state, so nothing goes back.
// A withdrawal after the body answered stops nothing.
func TestReplySlotRun_AWithdrawalWhileItRunsIsCanceled(t *testing.T) {
	fr := NewFrame(context.Background())
	slot := ReplySlotNew()
	var answered bool
	out := ReplySlotRun(fr, slot, func(*Frame) int64 {
		ReplySlotWithdraw(slot)
		answered = ReplySlotAnswer(slot, int64(5))
		return 1
	})
	if out.Tag != TagCanceled {
		t.Errorf("the answer's tag is %d, want TagCanceled (%d)", out.Tag, TagCanceled)
	}
	if !answered {
		t.Error("an answer from a stopped handler answered false, so the actor would take back what it never handed out")
	}

	slot = ReplySlotNew()
	var withdrew bool
	out = ReplySlotRun(fr, slot, func(*Frame) int64 {
		ReplySlotAnswer(slot, int64(5))
		withdrew = ReplySlotWithdraw(slot)
		return 1
	})
	if out.Tag != TagCompleted || out.Completed != 1 {
		t.Errorf("a withdrawal after the answer gave tag %d, want Completed(1)", out.Tag)
	}
	if !withdrew {
		t.Error("the withdrawal after the answer answered false, so the caller would not hand it back")
	}
}

// TestReplySlotRun_ANormalReturnLeavesNothingRegistered: a body that
// returns answers its value and leaves the slot with no handler to stop, so
// a later withdrawal stops nothing.
func TestReplySlotRun_ANormalReturnLeavesNothingRegistered(t *testing.T) {
	fr := NewFrame(context.Background())
	slot := ReplySlotNew()
	var bodyFrame *Frame
	out := ReplySlotRun(fr, slot, func(body *Frame) int64 {
		bodyFrame = body
		return 42
	})
	if out.Tag != TagCompleted || out.Completed != 42 {
		t.Fatalf("the answer is tag %d with %d, want Completed(42)", out.Tag, out.Completed)
	}
	slot.s.mu.Lock()
	registered := slot.s.stop != nil
	slot.s.mu.Unlock()
	if registered {
		t.Error("the slot still holds the handler's stop after a normal return")
	}
	ReplySlotWithdraw(slot)
	if bodyFrame.Stopping() {
		t.Error("the body's stop flag was set on the normal path")
	}
}

// TestReplySlotRun_ATrapIsFailed: a trap in the body is the answer, as a
// task's trap is its outcome, and does not reach the actor.
func TestReplySlotRun_ATrapIsFailed(t *testing.T) {
	fr := NewFrame(context.Background())
	out := ReplySlotRun(fr, ReplySlotNew(), func(*Frame) int64 {
		Trap("line 3: boom")
		return 1
	})
	if out.Tag != TagFailed || out.Failed.Tag != TagErrored || out.Failed.Msg != "line 3: boom" {
		t.Errorf("the answer is tag %d with failure {%d, %q}, want Failed(Errored(\"line 3: boom\"))",
			out.Tag, out.Failed.Tag, out.Failed.Msg)
	}
}

// TestReplySlotRun_TheActorsOwnCancellationPassesThrough: canceling the
// task that runs the body stops the body and unwinds that task, which
// settles Canceled, rather than answering Canceled to it.
func TestReplySlotRun_TheActorsOwnCancellationPassesThrough(t *testing.T) {
	block := EnterScope(NewFrame(context.Background()))
	slot := ReplySlotNew()
	started := make(chan struct{})
	var cleaned, answered atomic.Bool
	h := taskSpawn(block, Site{}, func(task *Frame) Unit {
		ReplySlotRun(task, slot, func(body *Frame) Unit {
			defer cleaned.Store(true)
			close(started)
			never := newQueue(0)
			takeOpt[Unit](body, Site{}, never)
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
		t.Error("ReplySlotRun answered a task that was itself canceled")
	}
	if !cleaned.Load() {
		t.Error("the body's deferred cleanup did not run")
	}
}

// TestReplySlotRun_ACallThatDoesNotWaitMakesNoContext: a body that returns
// without waiting leaves the slot with no Go context made for it.
func TestReplySlotRun_ACallThatDoesNotWaitMakesNoContext(t *testing.T) {
	block := EnterScope(NewFrame(context.Background()))
	slot := ReplySlotNew()
	h := taskSpawn(block, Site{}, func(actor *Frame) Unit {
		ReplySlotRun(actor, slot, func(*Frame) Unit {
			ReplySlotAnswer(slot, int64(1))
			return Unit{}
		})
		return Unit{}
	})
	TaskAwait(block, Site{}, h)
	ScopeExit(block, Site{})
	if slot.s.call.made.Load() != nil {
		t.Error("a call whose handler never waited made a context")
	}
}

// TestReplySlotRun_AWithdrawalBeforeTheFirstWaitEndsIt: a withdrawal while
// the body computes, before it has waited, ends the wait it starts next at
// once, and the run is Canceled.
func TestReplySlotRun_AWithdrawalBeforeTheFirstWaitEndsIt(t *testing.T) {
	fr := NewFrame(context.Background())
	slot := ReplySlotNew()
	var waited atomic.Bool
	out := ReplySlotRun(fr, slot, func(body *Frame) int64 {
		ReplySlotWithdraw(slot)
		if slot.s.call.made.Load() != nil {
			t.Error("the withdrawal made a context before anything waited")
		}
		never := newQueue(0)
		takeOpt[Unit](body, Site{}, never)
		waited.Store(true)
		return 1
	})
	if out.Tag != TagCanceled {
		t.Errorf("the answer's tag is %d, want TagCanceled (%d)", out.Tag, TagCanceled)
	}
	if waited.Load() {
		t.Error("the wait after the withdrawal returned")
	}
}

// TestReplySlotRun_TheActorsFlagIsItsOwnAfterAWithdrawal: a withdrawal sets
// the stop flag the body shares with the actor, and once the body has
// ended the actor's frame is not stopping. The actor's own cancellation
// after that still sets it.
func TestReplySlotRun_TheActorsFlagIsItsOwnAfterAWithdrawal(t *testing.T) {
	block := EnterScope(NewFrame(context.Background()))
	slot := ReplySlotNew()
	afterRun := make(chan bool, 1)
	h := taskSpawn(block, Site{}, func(actor *Frame) Unit {
		out := ReplySlotRun(actor, slot, func(body *Frame) Unit {
			ReplySlotWithdraw(slot)
			for {
				SafePoint(body)
			}
		})
		if out.Tag != TagCanceled {
			t.Errorf("the answer's tag is %d, want TagCanceled (%d)", out.Tag, TagCanceled)
		}
		afterRun <- actor.Stopping()
		never := newQueue(0)
		takeOpt[Unit](actor, Site{}, never)
		return Unit{}
	})
	if <-afterRun {
		t.Error("the actor's frame is stopping after a withdrawal stopped its handler")
	}
	TaskCancel(h)
	ScopeExit(block, Site{})
	if h.t.tag != TagCanceled {
		t.Errorf("the actor settled as tag %d after its cancel, want TagCanceled (%d)", h.t.tag, TagCanceled)
	}
}

// TestReplySlotRun_TheActorsCancellationStopsABodyThatComputes: canceling
// the actor while its handler computes, waiting on nothing, stops the body
// at its next safe point and unwinds the actor.
func TestReplySlotRun_TheActorsCancellationStopsABodyThatComputes(t *testing.T) {
	block := EnterScope(NewFrame(context.Background()))
	started := make(chan struct{})
	var cleaned, answered atomic.Bool
	h := taskSpawn(block, Site{}, func(actor *Frame) Unit {
		ReplySlotRun(actor, ReplySlotNew(), func(body *Frame) Unit {
			defer cleaned.Store(true)
			close(started)
			for {
				SafePoint(body)
			}
		})
		answered.Store(true)
		return Unit{}
	})
	<-started
	TaskCancel(h)
	ScopeExit(block, Site{})
	if h.t.tag != TagCanceled {
		t.Errorf("the actor settled as tag %d, want TagCanceled (%d)", h.t.tag, TagCanceled)
	}
	if answered.Load() {
		t.Error("ReplySlotRun answered an actor that was itself canceled")
	}
	if !cleaned.Load() {
		t.Error("the body's deferred cleanup did not run")
	}
}

// BenchmarkReplySlot_Call is one call's crossings into rt, as std::actors
// makes them: the caller, a main line, makes a slot and waits on it, and
// the actor, a task, runs the handler with ReplySlotRun, which answers it.
// A Go channel stands in for the inbox.
func BenchmarkReplySlot_Call(b *testing.B) {
	main := NewFrame(context.Background())
	end := MainLine(main, "bench")
	defer end()
	block := EnterScope(main)
	inbox := make(chan ReplySlot)
	taskSpawn(block, Site{}, func(actor *Frame) Unit {
		for slot := range inbox {
			ReplySlotRun(actor, slot, func(*Frame) Unit {
				ReplySlotAnswer(slot, int64(1))
				return Unit{}
			})
		}
		return Unit{}
	})
	b.ReportAllocs()
	for b.Loop() {
		slot := ReplySlotNew()
		inbox <- slot
		if !ReplySlotWait(block, slot) {
			b.Fatal("the call was refused")
		}
		ReplySlotValue(slot)
		ReplySlotWithdraw(slot)
	}
	close(inbox)
	ScopeExit(block, Site{})
}

// TestReplySlotRun_ASecondRunWaitsOnAContextOfItsOwn: a slot whose caller
// still waits runs again, as an actor tries a caller of `Actor.get_and_update_when_ready`
// after each change. A wait in the second run waits for its value, though
// the first run's context was canceled as that run ended.
func TestReplySlotRun_ASecondRunWaitsOnAContextOfItsOwn(t *testing.T) {
	fr := NewFrame(context.Background())
	slot := ReplySlotNew()
	for run := 1; run <= 2; run++ {
		q := newQueue(1)
		stop := make(chan struct{})
		fed := make(chan struct{})
		// Feeds q once the body's take has parked, so the take waits.
		go func() {
			defer close(fed)
			for {
				select {
				case <-stop:
					return
				default:
				}
				q.mu.Lock()
				parked := q.takeq.head != nil
				q.mu.Unlock()
				if parked {
					q.enqueue(int64(run), false)
					return
				}
				runtime.Gosched()
			}
		}()
		out := ReplySlotRun(fr, slot, func(body *Frame) int64 {
			v, _ := q.take(body, waitMessage, Site{})
			return v.(int64)
		})
		close(stop)
		<-fed
		if out.Tag != TagCompleted || out.Completed != int64(run) {
			t.Fatalf("run %d answered tag %d with %v, want Completed with %d", run, out.Tag, out.Completed, run)
		}
	}
}
