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

// supervisorSpawnHost is `Supervisor.spawn(sup, body)`, and with a third
// operand std's internal `Supervisor.spawn_with_end(sup, body, ended)`,
// whose ended function rt runs in the task once it has ended for good
// (rt.SupervisorSpawnWithEnd).
func supervisorSpawnHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	if len(args) != 2 && len(args) != 3 {
		return nil, fmt.Errorf("vm: Supervisor.spawn: expected two or three operands, got %d", len(args))
	}
	sup, ok := args[0].(rt.Supervisor)
	if !ok {
		return nil, fmt.Errorf("vm: Supervisor.spawn: the supervisor is %T", args[0])
	}
	f, err := nullary("Supervisor.spawn", args[1:2])
	if err != nil {
		return nil, err
	}
	body := func(fr *rt.Frame) rt.Unit {
		m.runTask(f.supervisedOn(fr), fr, pos)
		return rt.Unit{}
	}
	var ended func(*rt.Frame) rt.Unit
	if len(args) == 3 {
		end, err := nullary("Supervisor.spawn_with_end", args[2:])
		if err != nil {
			return nil, err
		}
		ended = func(fr *rt.Frame) rt.Unit {
			m.runTask(end.supervisedOn(fr), fr, pos)
			return rt.Unit{}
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
// exercising retained functions offers it as an argument, as it offers
// ClosedChannel's halves.
func IdleSupervisor() any {
	fr := rt.EnterBoot(rt.NewFrame(context.Background()))
	s := rt.SupervisorNewExact(fr, rt.SmallInt(1), rt.DefaultShutdownTimeout, rt.Restart{Tag: 1},
		rt.Backoff{Tag: 1, MaxRestarts: rt.SmallInt(rt.BackoffDefaultMaxRestarts), MaxElapsed: rt.BackoffDefaultMaxElapsed}, rt.GiveUp{Tag: 1})
	return s
}

// supervisorSpawnAllHost is `Supervisor.spawn_all(sup, source, f)`: one
// supervised task per item of the source, through rt, which enrolls each under
// the supervisor's own limit.
func supervisorSpawnAllHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	const name = "Supervisor.spawn_all"
	if len(args) != 3 {
		return nil, fmt.Errorf("vm: %s: expected three operands, got %d", name, len(args))
	}
	sup, ok := args[0].(rt.Supervisor)
	if !ok {
		return nil, fmt.Errorf("vm: %s: the supervisor is %T", name, args[0])
	}
	source, ok := args[1].(rt.Seq[any])
	if !ok {
		return nil, fmt.Errorf("vm: %s: the source is %T, not a sequence", name, args[1])
	}
	f, ok := args[2].(*functionValue)
	if !ok || f.arity != 1 {
		return nil, fmt.Errorf("vm: %s: the body must be a unary function", name)
	}
	var handles *rt.List[rt.Task[rt.Unit]]
	if err := rtFault(func() {
		rt.SeqMustEnd(m.hostFrame, source, name)
		handles = rt.SupervisorSpawnAll(rt.WithKeptFields(m.hostFrame, f.kept), siteOf(nil, pos), sup, source, func(fr *rt.Frame, item any) rt.Unit {
			m.runTask(f.supervisedOn(fr), fr, pos, item)
			return rt.Unit{}
		})
	}); err != nil {
		return nil, err
	}
	var out []any
	for c := handles; c != nil; c = c.Tail {
		out = append(out, &unitTaskValue{t: c.Head})
	}
	return listOf(out), nil
}
