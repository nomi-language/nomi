package rt

import (
	"context"
	"sync"
	"sync/atomic"
)

// ReplySlot is std/actors/host's `Slot`: the one answer a call to an
// actor gets, and the link between the call's caller and the handler the
// actor runs for it (package doc, "Calls to an actor").
//
// A one-field struct over the slot, so the value is copyable and nothing a
// program lowers reaches inside it. The answer, or the refusal that says
// why none will come, is held as the machine's own value, untouched, so the
// slot has no type parameter and a letter on an actor's inbox carries it
// whatever the call answers.
type ReplySlot struct {
	s *replySlot
}

// slotState is where a call stands. A slot starts waiting and moves once to
// answered or withdrawn; answered moves to claimed when the caller's wait
// takes the answer, or to withdrawn when the caller leaves first. Claimed
// moves to withdrawn when the caller is stopped before its call returns
// the answer it took.
type slotState uint8

const (
	// slotWaiting: no answer yet, and the caller still wants one.
	slotWaiting slotState = iota
	// slotAnswered: the handler answered, or the actor refused the call,
	// and the caller has not taken it.
	slotAnswered
	// slotClaimed: the caller's wait took the answer.
	slotClaimed
	// slotWithdrawn: the caller left without taking an answer.
	slotWithdrawn
)

type replySlot struct {
	mu    sync.Mutex
	state slotState
	// v is the answer, or the refusal when refused is set, from the moment
	// the slot is answered.
	v       any
	refused bool
	// q holds the caller's entry while it waits (ReplySlotWait).
	q waitq
	// stop is call while the handler for the call runs (ReplySlotRun),
	// which a withdrawal stops; nil otherwise.
	stop *callContext
	// stopped says the caller withdrew while the handler ran, before it
	// answered: the run answers Canceled, however the handler ended, so
	// the actor keeps its earlier state.
	stopped bool
	// call is the context of the frame the handler runs on.
	call callContext
}

// callContext is the context of the frame a call's handler runs on
// (ReplySlotRun): the actor's frame's context, which the caller's
// withdrawal also ends. It is part of the slot, so a call makes nothing
// for it. A Go context a wait can select on is made only when something
// asks for the Done channel: a wait in the handler, or a context derived
// from this one. A withdrawal cancels that context if it was made, and
// otherwise marks this one ended, so the Done channel made later is
// already closed.
type callContext struct {
	// Context is the actor's frame's, whose deadline and values the
	// handler's frame has.
	context.Context
	s *replySlot
	// flag is the handler's frame's stop flag, which a withdrawal sets.
	flag *atomic.Bool
	// withdrawn is set by the caller's withdrawal while the handler runs.
	withdrawn atomic.Bool
	// made is the context Done made, nil until then. It is made, and a
	// withdrawal reads it, with s.mu held.
	made atomic.Pointer[cancelable]
}

// cancelable is a context and the function that cancels it.
type cancelable struct {
	ctx    context.Context
	cancel context.CancelFunc
}

// Done makes the context a withdrawal cancels, the first time it is asked,
// over the actor's: canceled at once when the caller has withdrawn.
func (c *callContext) Done() <-chan struct{} {
	if m := c.made.Load(); m != nil {
		return m.ctx.Done()
	}
	c.s.mu.Lock()
	defer c.s.mu.Unlock()
	m := c.made.Load()
	if m == nil {
		ctx, cancel := context.WithCancel(c.Context)
		m = &cancelable{ctx: ctx, cancel: cancel}
		if c.withdrawn.Load() {
			cancel()
		}
		c.made.Store(m)
	}
	return m.ctx.Done()
}

// Err is context.Canceled once the caller has withdrawn, and the actor's
// context's error otherwise.
func (c *callContext) Err() error {
	if m := c.made.Load(); m != nil {
		return m.ctx.Err()
	}
	if c.withdrawn.Load() {
		return context.Canceled
	}
	return c.Context.Err()
}

// Value answers from the context Done made, once it is made, so a context
// derived from this one finds that context's cancellation (Go's
// propagation reads it there) and is canceled with it, with no goroutine.
func (c *callContext) Value(key any) any {
	if m := c.made.Load(); m != nil {
		return m.ctx.Value(key)
	}
	return c.Context.Value(key)
}

// stop ends the context for a withdrawal while the handler runs, and then
// sets the frame's stop flag, so a safe point that sees the flag finds the
// context ended. Called with s.mu held.
func (c *callContext) stop() {
	c.withdrawn.Store(true)
	if m := c.made.Load(); m != nil {
		m.cancel()
	}
	c.flag.Store(true)
}

// ReplySlotNew is `Slot.new()`: a slot with no answer.
func ReplySlotNew() ReplySlot {
	return ReplySlot{s: &replySlot{}}
}

// ReplySlotAnswer is `Slot.answer?(slot, value)`: hands v to the caller,
// waking it if it waits. It answers false when no caller will read v and
// the handler that sent it keeps its state, so the value is the actor's to
// take back: the caller withdrew before the handler ran or after it ended,
// or the slot holds an answer already. A value sent by a handler its
// caller's withdrawal is stopping answers true: the run answers Canceled,
// the actor keeps its earlier state, and nothing was handed out.
func ReplySlotAnswer(slot ReplySlot, v Value) bool {
	return slot.s.fill(v, false)
}

// ReplySlotRefuse is `Slot.refuse(slot, error)`: tells the caller why no
// answer will come, the actor stopped or the handler trapped. A slot
// answered or withdrawn already keeps what it has.
func ReplySlotRefuse(slot ReplySlot, e Value) Unit {
	slot.s.fill(e, true)
	return Unit{}
}

// fill moves a waiting slot to answered, or straight to claimed when the
// caller waits, handing it v; see ReplySlotAnswer for what it answers.
func (s *replySlot) fill(v any, refused bool) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	switch s.state {
	case slotWaiting:
		s.v, s.refused = v, refused
		if e := s.q.claim(); e != nil {
			s.state = slotClaimed
			e.p.release()
			return true
		}
		s.state = slotAnswered
		return true
	case slotWithdrawn:
		return s.stopped
	}
	return false
}

// ReplySlotWait is `Slot.wait?(slot)`: the caller's wait for its answer,
// which answers true for an answer and false for a refusal, and
// ReplySlotValue then gives either. It is a wait like any other: the end of
// fr's context unwinds it, a deferred call's frame keeps it waiting
// through the stop being unwound (Unstoppable), and a wait no task can end
// is the deadlock report.
func ReplySlotWait(fr *Frame, slot ReplySlot) bool {
	s := slot.s
	s.mu.Lock()
	switch s.state {
	case slotAnswered:
		s.state = slotClaimed
		refused := s.refused
		s.mu.Unlock()
		return !refused
	case slotWaiting:
	default:
		s.mu.Unlock()
		Trap("Slot.wait?: the call has no answer to give")
	}
	w := wait{kind: waitReply}
	if fr != nil {
		w.ctx = fr.ctx
	}
	p := parkerOf(fr)
	defer p.close()
	e := &p.ents[0]
	e.reset(p, 0)
	s.q.push(e)
	p.block(w)
	s.mu.Unlock()
	won := p.sleep(w)
	if won == 0 {
		// fill wrote the slot before it claimed the parker, and the
		// parker's token orders that write before this read.
		return !s.refused
	}
	s.mu.Lock()
	s.q.remove(e)
	s.mu.Unlock()
	if won == wonDeadlock {
		p.deadlocked()
	}
	raiseCanceled(fr)
	panic("unreachable")
}

// ReplySlotValue is `Slot.value(slot)`: the answer or the refusal the slot
// holds, once ReplySlotWait has said which, or once ReplySlotWithdraw has
// answered true.
func ReplySlotValue(slot ReplySlot) Value {
	s := slot.s
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.v
}

// ReplySlotWithdraw is `Slot.withdraw?(slot)`: the caller leaves without
// returning its answer. A handler running for the call is stopped, as a
// canceled task is, and a call still queued is never run. It answers true
// when an answer had arrived, taken by the caller's wait or not, which the
// caller did not return: std::actors withdraws only when a call fails or
// is stopped, so the answer is the actor's to take back.
func ReplySlotWithdraw(slot ReplySlot) bool {
	s := slot.s
	s.mu.Lock()
	defer s.mu.Unlock()
	switch s.state {
	case slotWaiting:
		s.state = slotWithdrawn
		if s.stop != nil {
			s.stopped = true
			s.stop.stop()
		}
	case slotAnswered, slotClaimed:
		s.state = slotWithdrawn
		return !s.refused
	}
	return false
}

// ReplySlotRun is `Slot.run(slot, body)`, which std::actors runs a call's
// handler with: body runs on fr's own goroutine until it ends or the
// caller withdraws, and the answer is how it ended, as `Task.outcome`
// answers a task's.
//
// A slot already withdrawn runs nothing and answers Canceled: a call whose
// caller left while it was queued is skipped. Otherwise body runs on a
// frame of its own whose context is the slot's callContext: the actor's,
// which a withdrawal from the withdrawing goroutine (ReplySlotWithdraw)
// also ends, so no goroutine waits per call. A call makes no Go context
// and registers nothing with the actor's: the cancelable context is made
// only when a wait in the body asks for it, and released when the body
// ends.
//
// A slot runs as many times as its caller still waits: an agent tries a
// caller of `Agent.get_and_update_when_ready` once as its call arrives and again after
// each change. Each run makes its own cancelable context, since the last
// run's was canceled as it ended
// (TestReplySlotRun_ASecondRunWaitsOnAContextOfItsOwn).
//
// The frame's stop flag is the actor's frame's own, which the actor's
// cancellation sets. A withdrawal sets it too, so the body stops at its
// next safe point as a canceled task does and its deferred calls run; a
// wait in it wakes. The actor's frame runs nothing while the body runs on
// its goroutine, and when the body ends after a withdrawal the flag goes
// back to what the actor's context says. A frame nothing can stop gets a
// flag of its own.
//
// The body's end is classified by endingOf, the task wrapper's own rule: a
// value is Completed and a trap is Failed. A withdrawal while the body ran,
// before it answered, is Canceled however the body ended, decided under
// the slot's lock, so the run's answer and the withdrawal agree
// (ReplySlotAnswer). A cancellation of fr itself (the actor's own task
// stopped while the body ran) is not an answer: it unwinds fr, as any wait
// of fr's would.
//
// A spawn names its block by a Scope value and the body is handed none, so
// no task belongs to the run, and the body's frame is in no block.
func ReplySlotRun[T any](fr *Frame, slot ReplySlot, body func(*Frame) T) (out Outcome[T]) {
	s := slot.s
	flag := fr.stop
	if flag == nil {
		flag = new(atomic.Bool)
	}
	s.mu.Lock()
	if s.state == slotWithdrawn {
		s.mu.Unlock()
		return Canceled[T]()
	}
	s.call.Context, s.call.s, s.call.flag = fr.ctx, s, flag
	// The last run's context was canceled as it ended.
	s.call.made.Store(nil)
	s.stop = &s.call
	s.mu.Unlock()
	child := *fr
	child.ctx, child.stop, child.inTask, child.scope = &s.call, flag, true, nil
	defer func() {
		r := recover()
		s.mu.Lock()
		s.stop = nil
		stopped := s.stopped
		s.mu.Unlock()
		if m := s.call.made.Load(); m != nil {
			m.cancel()
		}
		if stopped && flag == fr.stop {
			// The withdrawal set the actor's flag. Cleared before the
			// actor's context is read, so a cancellation of the actor's
			// own, whose callback sets the flag after the context ends,
			// leaves it set.
			flag.Store(false)
			if fr.ctx.Err() != nil {
				flag.Store(true)
			}
		}
		if r != nil {
			if _, isStop := r.(canceled); isStop && fr.ctx.Err() != nil {
				raiseCanceled(fr)
			}
		}
		switch {
		case stopped:
			out = Canceled[T]()
		case r != nil:
			if tag, fail := endingOf(r); tag == TagCanceled {
				out = Canceled[T]()
			} else {
				out = Failed[T](fail)
			}
		}
	}()
	return Completed(body(&child))
}
