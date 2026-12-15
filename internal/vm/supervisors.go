package vm

import (
	"context"
	"fmt"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// Supervisors run on rt's supervisor runtime. A Supervisor is rt.Supervisor
// itself: std's `new_exact` and `flush_bounded` are generated adapters
// (internal/stdlibadapters) that build and read it, so a supervisor made in
// boot has rt's registry, semaphore, restart policy and drain. A supervised task body is a retained function
// value run on the frame rt gives the task; its handle is a `Task<Unit>`.

// unitTaskValue is the `Task<Unit>` handle a supervisor spawn answers. rt
// types a supervised task's result as rt.Unit, so it is a handle of its own
// beside taskValue.
type unitTaskValue struct{ t rt.Task[rt.Unit] }

func (*unitTaskValue) OpaqueText() string { return rt.TaskInspectText() }

// supervisorSpawnHost is std's internal `Supervisor.start(sup, body)`,
// `Owner.spawn` for a supervisor, and with a third operand
// `Supervisor.spawn_with_end(sup, body, ended)`,
// whose ended function rt runs in the task once it has ended for good
// (rt.SupervisorSpawnWithEnd).
func supervisorSpawnHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	if len(args) != 2 && len(args) != 3 {
		return nil, fmt.Errorf("vm: Supervisor.start: expected two or three operands, got %d", len(args))
	}
	sup, ok := args[0].(rt.Supervisor)
	if !ok {
		return nil, fmt.Errorf("vm: Supervisor.start: the supervisor is %T", args[0])
	}
	f, body, err := m.supervisedBody("Supervisor.start", pos, args[1])
	if err != nil {
		return nil, err
	}
	var ended func(*rt.Frame) rt.Unit
	if len(args) == 3 {
		if _, ended, err = m.supervisedBody("Supervisor.spawn_with_end", pos, args[2]); err != nil {
			return nil, err
		}
	}
	var h rt.Task[rt.Unit]
	if err := rtFault(func() {
		fr := rt.WithKeptFields(m.hostFrame, f.kept)
		if ended == nil {
			h = rt.SupervisorSpawn(fr, siteOf(nil, pos), sup, body)
		} else {
			h = rt.SupervisorSpawnWithEnd(fr, siteOf(nil, pos), sup, body, ended)
		}
	}); err != nil {
		return nil, err
	}
	return &unitTaskValue{t: h}, nil
}

// supervisorStartServingHost is std's internal
// `Supervisor.start_serving?(sup, inbox, body, ended)`, under `Owner.serve`
// for a supervisor: body runs as a task of the supervisor that serves inbox,
// which the drain closes, and ended once the task has ended for good
// (rt.SupervisorServe). It answers False, starting nothing, once the drain
// has begun to close the actors.
func supervisorStartServingHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	const name = "Supervisor.start_serving?"
	if len(args) != 4 {
		return nil, fmt.Errorf("vm: %s: expected four operands, got %d", name, len(args))
	}
	sup, ok := args[0].(rt.Supervisor)
	if !ok {
		return nil, fmt.Errorf("vm: %s: the supervisor is %T", name, args[0])
	}
	inbox, ok := args[1].(rt.Closer)
	if !ok {
		return nil, fmt.Errorf("vm: %s: the second operand is %T, not a Closer", name, args[1])
	}
	return m.serveUnderSupervisor(name, pos, sup, rt.Closer{}, inbox, args[2], args[3])
}

// serveUnderSupervisor starts the function value body as a task of sup
// that serves inbox (rt.SupervisorServe), as a helper of the actor of
// names, or of the supervisor's own for a zero Closer, with ended run once
// the task has ended for good, and answers whether it started.
func (m *Machine) serveUnderSupervisor(name string, pos ir.Pos, sup rt.Supervisor, of, inbox rt.Closer, body, ended any) (any, error) {
	f, run, err := m.supervisedBody(name, pos, body)
	if err != nil {
		return nil, err
	}
	_, end, err := m.supervisedBody(name, pos, ended)
	if err != nil {
		return nil, err
	}
	var started bool
	if err := rtFault(func() {
		started = rt.SupervisorServe(rt.WithKeptFields(m.hostFrame, f.kept), siteOf(nil, pos), sup, of, inbox, run, end)
	}); err != nil {
		return nil, err
	}
	return started, nil
}

// supervisedBody is the function value arg, of no parameter, and the body
// that runs it in a supervised task.
func (m *Machine) supervisedBody(name string, pos ir.Pos, arg any) (*functionValue, func(*rt.Frame) rt.Unit, error) {
	f, err := nullary(name, []any{arg})
	if err != nil {
		return nil, nil, err
	}
	return f, func(fr *rt.Frame) rt.Unit {
		m.runTask(f.supervisedOn(fr), fr, pos)
		return rt.Unit{}
	}, nil
}

// supervisedOn is f as the body of a supervised task running on fr. The
// task starts from the fields f kept (rt.WithKeptFields at the spawn) with
// their context's deadline dropped, since a supervised task outlives the
// work that spawned it (rt's supervisorEnroll), so f runs under fr's fields
// as they are rather than entering its own again, which would bring the
// deadline back.
func (f *functionValue) supervisedOn(fr *rt.Frame) *functionValue {
	if f.kept == nil {
		return f
	}
	body := *f
	body.kept = rt.KeptFields(fr)
	return &body
}

// unitTaskHost answers the one-handle task operations on a supervised task.
func (m *Machine) unitTaskHost(name string, pos ir.Pos, h *unitTaskValue) (any, error) {
	var out any
	err := rtFault(func() {
		switch name {
		case "Task.await":
			rt.TaskAwait(m.hostFrame, siteOf(nil, pos), h.t)
			out = rt.Unit{}
		case "Task.cancel":
			rt.TaskCancel(h.t)
			out = rt.Unit{}
		case "Task.outcome":
			o := rt.TaskOutcomeOf(m.hostFrame, siteOf(nil, pos), h.t)
			out = outcomeValue(rt.Outcome[any]{Tag: o.Tag, Completed: rt.Unit{}, Failed: o.Failed})
		}
	})
	if err == nil && out == nil {
		err = fmt.Errorf("vm: %s is not a task operation", name)
	}
	return m.settled(out, err)
}

// unitAwaitAll is `Task.await_all` over supervised handles, whose rt type is
// Task[rt.Unit]; a list's handles share their static type, so every element
// is one.
func (m *Machine) unitAwaitAll(pos ir.Pos, items []any) (any, error) {
	var tasks *rt.List[rt.Task[rt.Unit]]
	for i := len(items) - 1; i >= 0; i-- {
		h, ok := items[i].(*unitTaskValue)
		if !ok {
			return nil, fmt.Errorf("vm: Task.await_all: element %d is %T, not a supervised task", i, items[i])
		}
		tasks = rt.Cons(h.t, tasks)
	}
	var results *rt.List[rt.Unit]
	if err := rtFault(func() { results = rt.TaskAwaitAll(m.hostFrame, siteOf(nil, pos), tasks) }); err != nil {
		return m.settled(nil, err)
	}
	var out []any
	for c := results; c != nil; c = c.Tail {
		out = append(out, rt.Unit{})
	}
	return m.settled(listOf(out), nil)
}

// withDefaultHost is `Option.with_default` and `Result.with_default`: the
// payload of a Some or an Ok, else the default.
func withDefaultHost(present string) hostFn {
	return func(_ *Machine, _ ir.Pos, args []any) (any, error) {
		if len(args) != 2 {
			return nil, fmt.Errorf("vm: with_default: expected two operands, got %d", len(args))
		}
		v, ok := enumRecord(args[0])
		if !ok {
			return nil, fmt.Errorf("vm: with_default: the receiver is %T", args[0])
		}
		if variantName(v) == present {
			if p, has := payloadOf(v); has {
				return p, nil
			}
		}
		return args[1], nil
	}
}

// IdleSupervisor is a `Supervisor` with no work, made on a boot frame as
// boot's own call makes one: a flush answers Flushed without blocking. A host
// exercising retained functions offers it as an argument.
func IdleSupervisor() any {
	fr := rt.EnterBoot(rt.NewFrame(context.Background()))
	s := rt.SupervisorNewExact(fr, rt.SmallInt(1), rt.DefaultShutdownTimeout, rt.Restart{Tag: 1},
		rt.Backoff{Tag: 1, MaxRestarts: rt.SmallInt(rt.BackoffDefaultMaxRestarts), MaxElapsed: rt.BackoffDefaultMaxElapsed}, rt.GiveUp{Tag: 1})
	return s
}
