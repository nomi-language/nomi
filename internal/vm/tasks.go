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

// concurrentHost runs a block's body inside a new scope and exits the scope
// on every path: it cancels what is still running and waits for it. When
// the body returns a value, and only then, the scope first lets the tasks
// `Scope.start` and `Scope.start_serving?` started finish (rt.ScopeFinish); a
// body that failed, or a cancellation unwinding through it, skips that. A
// block that binds a name (`concurrent scope`) lowers to a body of one
// parameter, which takes the block's rt.Scope.
func concurrentHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	if len(args) != 1 {
		return nil, fmt.Errorf("vm: concurrent: expected one operand, got %d", len(args))
	}
	f, ok := args[0].(*functionValue)
	if !ok || f.arity > 1 {
		return nil, fmt.Errorf("vm: concurrent: the operand must be a function of no parameter or of the block's Scope")
	}
	scope := rt.EnterScope(m.hostFrame)
	site := siteOf(nil, pos)
	var bodyArgs []any
	if f.arity == 1 {
		bodyArgs = []any{rt.ScopeOf(scope)}
	}
	v, err := func() (any, error) {
		defer rt.ScopeExit(scope, site)
		v, err := m.apply(f, bodyArgs, scope)
		if err == nil {
			err = rtFault(func() { rt.ScopeFinish(scope, site) })
		}
		return v, err
	}()
	return m.settled(v, err)
}

// spawnKind is which spawn of a block's task taskSpawnHost answers.
type spawnKind uint8

const (
	// spawnTask is `Task.spawn(scope, body)` (rt.ScopeSpawn).
	spawnTask spawnKind = iota
	// spawnStarted is std's internal `Scope.start(scope, body)`, under
	// `Owner.spawn` for a Scope: a task the block's normal end waits for
	// (rt.ScopeStart).
	spawnStarted
	// spawnWithTimeout is std's internal `Task.spawn_with_timeout(scope, wait, body)`,
	// under `timer.with_timeout`: a task whose Go context answers a deadline the
	// wait away (rt.ScopeSpawnWithTimeout).
	spawnWithTimeout
)

// taskSpawnHost is a spawn of a block's task, as kind says: body runs as a
// task of the block the scope names. On a block that has ended the task is
// already canceled. The scope comes first, then spawn_with_timeout's wait, a
// Duration, then the body.
func taskSpawnHost(name string, kind spawnKind) hostFn {
	operands := 2
	if kind == spawnWithTimeout {
		operands = 3
	}
	return func(m *Machine, pos ir.Pos, args []any) (any, error) {
		if len(args) != operands {
			return nil, fmt.Errorf("vm: %s: expected %d operands, got %d", name, operands, len(args))
		}
		sc, ok := args[0].(rt.Scope)
		if !ok {
			return nil, fmt.Errorf("vm: %s: the first operand is %T, not a Scope", name, args[0])
		}
		var wait rt.Duration
		if kind == spawnWithTimeout {
			if wait, ok = durationOperand(args[1]); !ok {
				return nil, fmt.Errorf("vm: %s: the wait is %T, not a Duration", name, args[1])
			}
		}
		f, err := nullary(name, args[operands-1:])
		if err != nil {
			return nil, err
		}
		body := func(fr *rt.Frame) any { return m.runTask(f, fr, pos) }
		site := siteOf(nil, pos)
		var h rt.Task[any]
		if err := rtFault(func() {
			switch kind {
			case spawnStarted:
				h = rt.ScopeStart(m.hostFrame, site, sc, body)
			case spawnWithTimeout:
				h = rt.ScopeSpawnWithTimeout(m.hostFrame, site, sc, wait, body)
			default:
				h = rt.ScopeSpawn(m.hostFrame, site, sc, body)
			}
		}); err != nil {
			return nil, err
		}
		return &taskValue{t: h}, nil
	}
}

// scopeStartServingHost is std's internal `Scope.start_serving?(scope,
// inbox, body)`, under `Owner.serve` for a Scope: body runs as a task of
// the block the scope names, and the block's normal end closes inbox and
// waits for it (rt.ScopeServe). It answers False, starting nothing, on a
// block that has ended.
func scopeStartServingHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	const name = "Scope.start_serving?"
	if len(args) != 3 {
		return nil, fmt.Errorf("vm: %s: expected three operands, got %d", name, len(args))
	}
	sc, ok := args[0].(rt.Scope)
	if !ok {
		return nil, fmt.Errorf("vm: %s: the first operand is %T, not a Scope", name, args[0])
	}
	inbox, ok := args[1].(rt.Closer)
	if !ok {
		return nil, fmt.Errorf("vm: %s: the second operand is %T, not a Closer", name, args[1])
	}
	return m.serveInBlock(name, pos, sc, rt.Closer{}, inbox, args[2], nil)
}

// serveInBlock starts the function value body as a task of the block sc
// names that serves inbox (rt.ScopeServe), as a helper of the actor of
// names, or of the block's own for a zero Closer, and answers whether it
// started. ended, when not nil, runs in the task as it ends, on a trap or a
// cancel too, as Scope's `serve` runs it in a deferred call: an actor's
// helper is served by one `serve` std writes for both owners.
func (m *Machine) serveInBlock(name string, pos ir.Pos, sc rt.Scope, of, inbox rt.Closer, body, ended any) (any, error) {
	f, err := nullary(name, []any{body})
	if err != nil {
		return nil, err
	}
	var end *functionValue
	if ended != nil {
		if end, err = nullary(name, []any{ended}); err != nil {
			return nil, err
		}
	}
	var started bool
	if err := rtFault(func() {
		started = rt.ScopeServe(m.hostFrame, siteOf(nil, pos), sc, of, inbox, func(fr *rt.Frame) rt.Unit {
			if end != nil {
				defer m.runTask(end, fr, pos)
			}
			m.runTask(f, fr, pos)
			return rt.Unit{}
		})
	}); err != nil {
		return nil, err
	}
	return started, nil
}

// closerStartHost is std's internal `Closer.start(actor, body)`,
// `Owner.spawn` on `Actor.as_owner(actor)`: body runs as an ordinary task of
// the owner the actor runs under, as that owner's `Owner.spawn` runs it. On
// an actor that has closed or ended it never runs, and the handle is
// already Canceled (rt.ActorOwnerOf).
func closerStartHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	const name = "Closer.start"
	if len(args) != 2 {
		return nil, fmt.Errorf("vm: %s: expected two operands, got %d", name, len(args))
	}
	owner, open, err := actorOwner(name, args[0])
	switch o := owner.(type) {
	case nil:
		return nil, err
	case rt.Supervisor:
		if open {
			return supervisorSpawnHost(m, pos, []any{o, args[1]})
		}
	case rt.Scope:
		if open {
			return taskSpawnHost("Scope.start", spawnStarted)(m, pos, []any{o, args[1]})
		}
	}
	return &unitTaskValue{t: rt.CanceledTask[rt.Unit]()}, nil
}

// closerStartServingHost is std's internal `Closer.start_serving?(actor,
// inbox, body, ended)`, `Owner.serve` on `Actor.as_owner(actor)`: body runs as
// a task of the owner the actor runs under that serves inbox, as that
// owner's `Owner.serve` runs it, and belongs to the actor, which it closes
// just before (rt.ScopeServe, rt.SupervisorServe). It answers False,
// starting nothing, on an actor that has closed or ended.
func closerStartServingHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	const name = "Closer.start_serving?"
	if len(args) != 4 {
		return nil, fmt.Errorf("vm: %s: expected four operands, got %d", name, len(args))
	}
	inbox, ok := args[1].(rt.Closer)
	if !ok {
		return nil, fmt.Errorf("vm: %s: the second operand is %T, not a Closer", name, args[1])
	}
	owner, open, err := actorOwner(name, args[0])
	switch o := owner.(type) {
	case nil:
		return nil, err
	case rt.Supervisor:
		if open {
			return m.serveUnderSupervisor(name, pos, o, args[0].(rt.Closer), inbox, args[2], args[3])
		}
	case rt.Scope:
		if open {
			return m.serveInBlock(name, pos, o, args[0].(rt.Closer), inbox, args[2], args[3])
		}
	}
	return false, nil
}

// actorOwner is the owner the actor whose inbox arg closes runs under, a
// Scope or a Supervisor, and whether the actor is open (rt.ActorOwnerOf).
// An actor never started has no owner, and answers a Scope that is not
// open.
func actorOwner(name string, arg any) (any, bool, error) {
	actor, ok := arg.(rt.Closer)
	if !ok {
		return nil, false, fmt.Errorf("vm: %s: the first operand is %T, not a Closer", name, arg)
	}
	var owner any
	var open bool
	if err := rtFault(func() { owner, open = rt.ActorOwnerOf(actor) }); err != nil {
		return nil, false, err
	}
	if owner == nil {
		return rt.Scope{}, false, nil
	}
	return owner, open, nil
}

// taskHost adapts the task operations that take one handle.
func taskHost(name string) hostFn {
	return func(m *Machine, pos ir.Pos, args []any) (any, error) {
		if len(args) != 1 {
			return nil, fmt.Errorf("vm: %s: expected one operand, got %d", name, len(args))
		}
		if unit, supervised := args[0].(*unitTaskValue); supervised {
			return m.unitTaskHost(name, pos, unit)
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

// taskEnding is the end of a task handle, a block's task or a supervised
// one, for a wait over how tasks ended.
func taskEnding(name string, v any) (rt.TaskEnding, error) {
	switch h := v.(type) {
	case *taskValue:
		return rt.EndingOf(h.t), nil
	case *unitTaskValue:
		return rt.EndingOf(h.t), nil
	}
	return rt.TaskEnding{}, fmt.Errorf("vm: %s: the operand is %T, not a task", name, v)
}

// taskFirstEndedHost is std's internal `Task.first_ended(tasks)`: the index
// of the first of tasks to end, waiting for one (rt.TasksFirstEnded).
func taskFirstEndedHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	const name = "Task.first_ended"
	if len(args) != 1 {
		return nil, fmt.Errorf("vm: %s: expected one operand, got %d", name, len(args))
	}
	xs, ok := args[0].(*list)
	if !ok && args[0] != nil {
		return nil, fmt.Errorf("vm: %s: the operand is %T, not a list", name, args[0])
	}
	items := listSlice(xs)
	ends := make([]rt.TaskEnding, len(items))
	for i, v := range items {
		e, err := taskEnding(name, v)
		if err != nil {
			return nil, err
		}
		ends[i] = e
	}
	var first int
	err := rtFault(func() { first = rt.TasksFirstEnded(m.hostFrame, siteOf(nil, pos), ends) })
	return m.settled(int64(first), err)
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

// taskSpawnAllHost drains the source on the caller's frame and spawns one task
// per item in the block the scope names through rt, which bounds how many
// run at once.
func taskSpawnAllHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	if len(args) != 4 {
		return nil, fmt.Errorf("vm: Task.spawn_all: expected four operands, got %d", len(args))
	}
	sc, ok := args[0].(rt.Scope)
	if !ok {
		return nil, fmt.Errorf("vm: Task.spawn_all: the first operand is %T, not a Scope", args[0])
	}
	src, ok := args[1].(rt.Seq[any])
	if !ok {
		return nil, fmt.Errorf("vm: Task.spawn_all: the source is %T, not a sequence", args[1])
	}
	f, ok := args[2].(*functionValue)
	if !ok || f.arity != 1 {
		return nil, fmt.Errorf("vm: Task.spawn_all: the body must be a unary function")
	}
	if !rt.IsInt(args[3]) {
		return nil, fmt.Errorf("vm: Task.spawn_all: max_running is %T, not an Int", args[3])
	}
	limit := rt.IntSaturated(args[3])
	var handles *rt.List[rt.Task[any]]
	if err := rtFault(func() {
		rt.SeqMustEnd(m.hostFrame, src, "Task.spawn_all")
		handles = rt.TaskSpawnAll(m.hostFrame, siteOf(nil, pos), sc, src, func(fr *rt.Frame, item any) any {
			return m.runTask(f, fr, pos, item)
		}, limit)
	}); err != nil {
		return nil, err
	}
	var out []any
	for c := handles; c != nil; c = c.Tail {
		out = append(out, &taskValue{t: c.Head})
	}
	return listOf(out), nil
}

// taskAwaitAllHost waits for a list of tasks through rt, in spawn order.
func taskAwaitAllHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	if len(args) != 1 {
		return nil, fmt.Errorf("vm: Task.await_all: expected one operand, got %d", len(args))
	}
	xs, ok := args[0].(*list)
	if !ok {
		return nil, fmt.Errorf("vm: Task.await_all: the operand is %T, not a list", args[0])
	}
	items := listSlice(xs)
	if len(items) > 0 {
		if _, supervised := items[0].(*unitTaskValue); supervised {
			return m.unitAwaitAll(pos, items)
		}
	}
	var tasks *rt.List[rt.Task[any]]
	for i := len(items) - 1; i >= 0; i-- {
		h, ok := items[i].(*taskValue)
		if !ok {
			return nil, fmt.Errorf("vm: Task.await_all: element %d is %T, not a task", i, items[i])
		}
		tasks = rt.Cons(h.t, tasks)
	}
	var results *rt.List[any]
	if err := rtFault(func() { results = rt.TaskAwaitAll(m.hostFrame, siteOf(nil, pos), tasks) }); err != nil {
		return m.settled(nil, err)
	}
	var out []any
	for c := results; c != nil; c = c.Tail {
		out = append(out, c.Head)
	}
	return listOf(out), nil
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
