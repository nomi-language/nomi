package vm

import (
	"context"
	"fmt"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// Task pools and supervisors run on rt's supervisor runtime. A TaskPool is
// rt.TaskPool and a Supervisor rt.Supervisor, two handles over one rt
// supervisor: std's `new_exact`, `flush` and `unfinished` are generated
// adapters (internal/stdlibadapters) that build and read them, so an owner
// made in boot has rt's registry, restart policy and drain, and a pool its
// semaphore. A pool's task body is a retained function value run on the
// frame rt gives the task.

// poolSpawnHost is `Task.spawn(pool, body)`, bound or discarded, and with a
// third operand std's internal `TaskPool.spawn_with_end(pool, body,
// ended)`, whose ended function rt runs in the task once it has ended for
// good (rt.TaskPoolSpawnWithEnd), which answers Unit.
func poolSpawnHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	const name = "Task.spawn"
	if len(args) != 2 && len(args) != 3 {
		return nil, fmt.Errorf("vm: %s: expected two or three operands, got %d", name, len(args))
	}
	pool, ok := rt.Unbox(args[0]).(rt.TaskPool)
	if !ok {
		return nil, fmt.Errorf("vm: %s: the pool is %T", name, args[0])
	}
	f, err := nullary(name, args[1:2])
	if err != nil {
		return nil, err
	}
	body := func(fr *rt.Frame) any { return m.runTask(f.supervisedOn(fr), fr, pos) }
	var ended func(*rt.Frame) rt.Unit
	if len(args) == 3 {
		if _, ended, err = m.supervisedBody("TaskPool.spawn_with_end", pos, args[2]); err != nil {
			return nil, err
		}
	}
	var h rt.Task[any]
	if err := rtFault(func() {
		fr := rt.WithKeptFields(m.hostFrame, f.kept)
		if ended == nil {
			h = rt.TaskPoolSpawn(fr, siteOf(nil, pos), pool, body)
		} else {
			h = rt.TaskPoolSpawnWithEnd(fr, siteOf(nil, pos), pool, body, ended)
		}
	}); err != nil {
		return nil, err
	}
	if ended != nil {
		return rt.Unit{}, nil
	}
	return &taskValue{t: h}, nil
}

// supervisorStartServingHost is std's internal
// `Supervisor.start_serving?(sup, inbox, body, ended)`, under
// `ActorOwner.serve` for a supervisor: body runs as a task of the supervisor that serves inbox,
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

// supervisedOn is f as a function a supervised task running on fr calls:
// its body, or the end run once it has ended. The task starts from the
// fields its body kept (rt.WithKeptFields at the spawn), and f runs under
// fr's fields as they are rather than entering its own.
func (f *functionValue) supervisedOn(fr *rt.Frame) *functionValue {
	if f.kept == nil {
		return f
	}
	body := *f
	body.kept = rt.KeptFields(fr)
	return &body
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
// boot's own call makes one. A host exercising retained functions offers it
// as an argument.
func IdleSupervisor() any {
	fr := rt.EnterBoot(rt.NewFrame(context.Background()))
	return rt.SupervisorNewExact(fr, rt.DefaultShutdownTimeout, rt.Restart{Tag: 1},
		rt.Backoff{Tag: 1, MaxRestarts: rt.SmallInt(rt.BackoffDefaultMaxRestarts), MaxElapsed: rt.BackoffDefaultMaxElapsed}, rt.GiveUp{Tag: 1})
}

// IdleTaskPool is a `TaskPool` of one slot with no work, made on a boot
// frame as boot's own call makes one: a flush returns without blocking. A
// host exercising retained functions offers it as an argument.
func IdleTaskPool() any {
	fr := rt.EnterBoot(rt.NewFrame(context.Background()))
	return rt.TaskPoolNewExact(fr, rt.SmallInt(1), rt.DefaultShutdownTimeout, rt.Restart{Tag: 1},
		rt.Backoff{Tag: 1, MaxRestarts: rt.SmallInt(rt.BackoffDefaultMaxRestarts), MaxElapsed: rt.BackoffDefaultMaxElapsed}, rt.GiveUp{Tag: 1})
}
