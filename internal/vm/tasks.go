package vm

import (
	"fmt"
	"strings"
	"sync"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// A `concurrent` block and its tasks run on rt's structured-concurrency
// runtime, over rt values. A task body is a retained function value run on the
// frame rt gives the task, so cancellation reaches its blocking operations. A
// task handle is this package's value; it renders as rt.TaskInspectText.

// taskValue is a `Task<T>` handle.
type taskValue struct{ t rt.Task[any] }

func (*taskValue) OpaqueText() string { return rt.TaskInspectText() }

// rtFault turns an rt trap raised by f into the VM's fault, and a failing VM
// callback driven by rt into its own error. Other panics, including rt's
// cancellation unwind, continue to the task wrapper that recovers them.
func rtFault(f func()) (err error) {
	defer func() {
		if p := recover(); p != nil {
			if failure, ok := p.(iterationFailure); ok {
				err = failure.err
				return
			}
			if fault, ok := p.(*rt.Error); ok {
				err = &Fault{err: fault}
				return
			}
			panic(p)
		}
	}()
	f()
	return nil
}

// safePoint stops the computation on runtime at a call, a backward branch or
// an iteration element when its task was canceled or its deadline passed
// (rt.SafePoint), as a wait there would: a main line's deadline fault comes
// back as this machine's fault, and a task's cancellation unwind continues
// to the task wrapper. The callers read runtime.Stopping() first, so a run
// nothing stops never gets here.
//
//go:noinline
func safePoint(runtime *rt.Frame) error {
	return rtFault(func() { rt.SafePoint(runtime) })
}

// stoppable is seq with a safe point before each element it passes along,
// so an iteration driven in Go with no Nomi callback per element (a long
// `Iter.to_list` or `Iter.count` over a filtered range) stops too. iterInstr
// wraps a source only on a frame something can stop.
func stoppable(seq rt.Seq[any]) rt.Seq[any] {
	run := seq.Run
	seq.Run = func(fr *rt.Frame, yield func(*rt.Frame, any) bool) bool {
		return run(fr, func(efr *rt.Frame, item any) bool {
			rt.SafePoint(fr)
			return yield(efr, item)
		})
	}
	return seq
}

// taskLimit is the first machine limit any task body reached, shared by every
// view of one machine.
//
// A task's error settles the task as Failed, as a trap in a Go task body does,
// and `Task.outcome` observes that without failing. A limit of this machine,
// such as a callee the producer did not retain, is not a Nomi fault, so the
// block and the task operations report it once the tasks have settled rather
// than letting a program observe it as a failed task. The machine spells its
// own errors "vm: ...", and a Nomi fault's text is rt's. A compile panic
// (compilepanic.go) is reported the same way.
type taskLimit struct {
	mu  sync.Mutex
	err error
}

func (l *taskLimit) note(err error) {
	if _, internal := AsCompilePanic(err); !internal && !strings.HasPrefix(err.Error(), "vm: ") {
		return
	}
	l.mu.Lock()
	defer l.mu.Unlock()
	if l.err == nil {
		l.err = err
	}
}

func (l *taskLimit) reached() error {
	l.mu.Lock()
	defer l.mu.Unlock()
	return l.err
}

// runTask runs a task body's function value on the task's frame. A VM error
// becomes the rt fault the task wrapper classifies. spawn is where the task
// was spawned, which names its thread on a debug machine.
func (m *Machine) runTask(f *functionValue, fr *rt.Frame, spawn ir.Pos, args ...any) any {
	if m.dbg != nil {
		m.dbg.nameTask(fr, spawn)
	}
	if m.prof != nil {
		// A task runs on another goroutine: a thread of its own, so the
		// profiler never walks into the spawner's stacks.
		fr.SetDebugThread(&profThread{})
	}
	// A task body runs on a goroutine of its own, whose stack starts empty,
	// so its call depth starts at zero rather than at the spawner's.
	root := *m
	root.depth = 0
	return root.runTaskBody(f, fr, args...)
}

// runTaskBody runs a body's function value on fr, for rt to classify how it
// ended: a VM error becomes the rt fault rt's classifier reads (rt's
// endingOf), and a machine limit is noted for settled.
func (m *Machine) runTaskBody(f *functionValue, fr *rt.Frame, args ...any) any {
	v, err := m.apply(f, args, fr)
	if err != nil {
		m.tasks.note(err)
		panic(&rt.Error{Msg: err.Error()})
	}
	return v
}

// slotRunHost is std/actors/host's `Slot.run(slot, body)`: the body runs
// on this goroutine, on the frame rt gives it, until the slot's caller
// withdraws (rt.ReplySlotRun).
func slotRunHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	if len(args) != 2 {
		return nil, fmt.Errorf("vm: Slot.run: expected two operands, got %d", len(args))
	}
	slot, ok := args[0].(rt.ReplySlot)
	if !ok {
		return nil, fmt.Errorf("vm: Slot.run: the first operand is %T, not a Slot", args[0])
	}
	f, err := nullary("Slot.run", args[1:])
	if err != nil {
		return nil, err
	}
	var out any
	err = rtFault(func() {
		out = outcomeValue(rt.ReplySlotRun(m.hostFrame, slot, func(fr *rt.Frame) any {
			return m.runTaskBody(f, fr)
		}))
	})
	return m.settled(out, err)
}

// settled answers a task operation's result, or the machine limit a task
// reached.
func (m *Machine) settled(v any, err error) (any, error) {
	if limit := m.tasks.reached(); limit != nil {
		return nil, limit
	}
	return v, err
}

func nullary(name string, args []any) (*functionValue, error) {
	if len(args) != 1 {
		return nil, fmt.Errorf("vm: %s: expected one operand, got %d", name, len(args))
	}
	f, ok := args[0].(*functionValue)
	if !ok || f.arity != 0 {
		return nil, fmt.Errorf("vm: %s: the operand must be a zero-parameter function", name)
	}
	return f, nil
}

// openBlockHost opens a `concurrent` block's scope and answers it as the
// scope the builder stores for the block's extent (storeScope), so the body
// runs on the block's frame. closeBlockHost, registered as a deferred call
// right after, ends it on every path out of the block.
func openBlockHost(m *Machine, _ ir.Pos, args []any) (any, error) {
	if len(args) != 0 {
		return nil, fmt.Errorf("vm: concurrent: expected no operand, got %d", len(args))
	}
	return &scopeValue{runtime: rt.EnterScope(m.hostFrame)}, nil
}

// blockOperand is the open block a crossing named name takes.
func blockOperand(name string, args []any) (*scopeValue, error) {
	if len(args) != 1 {
		return nil, fmt.Errorf("vm: %s: expected one operand, got %d", name, len(args))
	}
	block, ok := args[0].(*scopeValue)
	if !ok {
		return nil, fmt.Errorf("vm: %s: the operand is %T, not an open block", name, args[0])
	}
	return block, nil
}

// blockScopeHost answers the rt.TaskScope of an open block, the value the
// name in `concurrent scope` holds.
func blockScopeHost(_ *Machine, _ ir.Pos, args []any) (any, error) {
	block, err := blockOperand("concurrent.scope", args)
	if err != nil {
		return nil, err
	}
	return rt.TaskScopeOfBlock(block.runtime), nil
}

// closeBlockHost ends a block: it cancels what is still running and waits
// for it. Unless a failure is leaving the block (scopeValue.failed), the
// scope first lets the tasks `_ = Task.spawn` and `ConcurrentScope.start_serving?`
// started finish (rt.ScopeFinish).
func closeBlockHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	block, err := blockOperand("concurrent.end", args)
	if err != nil {
		return nil, err
	}
	site := siteOf(nil, pos)
	err = rtFault(func() {
		defer rt.ScopeExit(block.runtime, site)
		if !block.failed {
			rt.ScopeFinish(block.runtime, site)
		}
	})
	return m.settled(rt.Unit{}, err)
}

// taskHost adapts the task operations that take one handle.
func taskHost(name string) hostFn {
	return func(m *Machine, pos ir.Pos, args []any) (any, error) {
		if len(args) != 1 {
			return nil, fmt.Errorf("vm: %s: expected one operand, got %d", name, len(args))
		}
		h, ok := args[0].(*taskValue)
		if !ok {
			return nil, fmt.Errorf("vm: %s: the operand is %T, not a task", name, args[0])
		}
		var out any
		err := rtFault(func() {
			switch name {
			case "Task.await":
				out = rt.TaskAwait(m.hostFrame, siteOf(nil, pos), h.t)
			case "Task.cancel":
				rt.TaskCancel(h.t)
				out = rt.Unit{}
			case "Task.outcome":
				out = outcomeValue(rt.TaskOutcomeOf(m.hostFrame, siteOf(nil, pos), h.t))
			}
		})
		if err == nil && out == nil {
			err = fmt.Errorf("vm: %s is not a task operation", name)
		}
		return m.settled(out, err)
	}
}

// taskEnding is the end of a task handle, a block's task or one on the
// program's scope, for a wait over how tasks ended.
func taskEnding(name string, v any) (rt.TaskEnding, error) {
	switch h := v.(type) {
	case *taskValue:
		return rt.EndingOf(h.t), nil
	}
	return rt.TaskEnding{}, fmt.Errorf("vm: %s: the operand is %T, not a task", name, v)
}

// taskEndedWithinHost is std's internal `Task.ended_within?(task, wait)`:
// whether the task ended within the wait (rt.TaskEndedWithin).
func taskEndedWithinHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	const name = "Task.ended_within?"
	if len(args) != 2 {
		return nil, fmt.Errorf("vm: %s: expected two operands, got %d", name, len(args))
	}
	e, err := taskEnding(name, args[0])
	if err != nil {
		return nil, err
	}
	wait, isDuration := durationOperand(args[1])
	if !isDuration {
		return nil, fmt.Errorf("vm: %s: the wait is %T, not a Duration", name, args[1])
	}
	var ended bool
	err = rtFault(func() { ended = rt.TaskEndedWithin(m.hostFrame, siteOf(nil, pos), e, wait) })
	return m.settled(ended, err)
}

// outcomeValue builds std/tasks' `Outcome<T>` from an rt outcome.
func outcomeValue(o rt.Outcome[any]) any {
	switch o.Tag {
	case rt.TagCompleted:
		return outcomeDesc.MakeVariant(0, o.Completed)
	case rt.TagCanceled:
		return outcomeDesc.NewVariant(1)
	}
	kind := "Trapped"
	if o.Failed.Tag == rt.TagPanicked {
		kind = "Panicked"
	}
	tag := 1 // Trapped
	if kind == "Panicked" {
		tag = 0
	}
	return outcomeDesc.MakeVariant(2, failureDesc.MakeVariant(tag, o.Failed.Msg))
}

// durationOperand reads a `Duration`, std/duration's record over its
// nanoseconds, saturating one past int64's range.
func durationOperand(v any) (rt.Duration, bool) {
	r, ok := v.(*rt.Record)
	if !ok || r.NumFields() != 1 {
		return 0, false
	}
	n := r.Field(0)
	if !rt.IsInt(n) {
		return 0, false
	}
	return rt.Duration(rt.IntSaturated(n)), true
}
