package vm

import (
	"context"
	"fmt"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// A std/tasks `Owner` is an rt.Owner, whatever it is the owner of: a
// block's, handed to the block's body (concurrentHost), one boot made, or an
// actor's. std's `new_exact`, `flush`, `unfinished` and `of_actor` are
// generated adapters (internal/stdlibadapters) over it. The hosts here start
// a task on one, whose body is a retained function value run on the frame rt
// gives the task.

// spawnKind is which spawn spawnHost answers.
type spawnKind uint8

const (
	// spawnTask is `t = Task.spawn(owner, body)`, a bound handle
	// (rt.OwnerSpawn).
	spawnTask spawnKind = iota
	// spawnStarted is `_ = Task.spawn(owner, body)`, a handle the checker
	// recorded as discarded (analysis.ResolvedCall.Unawaited): a task a
	// block waits for at its end, also when it is left early (rt.OwnerStart).
	spawnStarted
	// spawnWithTimeout is std's internal `Task.spawn_with_timeout(owner, wait, body)`,
	// under `timer.with_timeout`: a task whose Go context answers a deadline the
	// wait away (rt.OwnerSpawnWithTimeout).
	spawnWithTimeout
	// spawnWithEnd is std's internal `Owner.spawn_with_end(owner, body,
	// ended)`, whose ended function rt runs in the task once it has ended
	// for good (rt.OwnerSpawnWithEnd). It answers Unit.
	spawnWithEnd
)

// spawnHost is a spawn of a task, as kind says: body runs as a task of the
// owner, the first operand. On an owner that has ended the task is already
// canceled.
func spawnHost(name string, kind spawnKind) hostFn {
	operands := 2
	if kind == spawnWithTimeout || kind == spawnWithEnd {
		operands = 3
	}
	return func(m *Machine, pos ir.Pos, args []any) (any, error) {
		if len(args) != operands {
			return nil, fmt.Errorf("vm: %s: expected %d operands, got %d", name, operands, len(args))
		}
		owner, ok := args[0].(rt.Owner)
		if !ok {
			return nil, fmt.Errorf("vm: %s: the first operand is %T, not an Owner", name, args[0])
		}
		var wait rt.Duration
		var ended func(*rt.Frame) rt.Unit
		bodyArg := args[1]
		switch kind {
		case spawnWithTimeout:
			if wait, ok = durationOperand(args[1]); !ok {
				return nil, fmt.Errorf("vm: %s: the wait is %T, not a Duration", name, args[1])
			}
			bodyArg = args[2]
		case spawnWithEnd:
			_, end, err := m.taskBody(name, pos, args[2])
			if err != nil {
				return nil, err
			}
			ended = unitBody(end)
		}
		f, body, err := m.taskBody(name, pos, bodyArg)
		if err != nil {
			return nil, err
		}
		site := siteOf(nil, pos)
		var h rt.Task[any]
		if err := rtFault(func() {
			fr := rt.WithKeptFields(m.hostFrame, f.kept)
			switch kind {
			case spawnStarted:
				h = rt.OwnerStart(fr, site, owner, body)
			case spawnWithTimeout:
				h = rt.OwnerSpawnWithTimeout(fr, site, owner, wait, body)
			case spawnWithEnd:
				h = rt.OwnerSpawnWithEnd(fr, site, owner, body, ended)
			default:
				h = rt.OwnerSpawn(fr, site, owner, body)
			}
		}); err != nil {
			return nil, err
		}
		if kind == spawnWithEnd {
			return rt.Unit{}, nil
		}
		return &taskValue{t: h}, nil
	}
}

// ownerStartServingHost is std's internal `Owner.start_serving?(owner,
// inbox, body, ended)`, under `Owner.serve`: body runs as a task of the
// owner that reads inbox, which the owner closes, and ended once the task
// will not run again (rt.OwnerServe). It answers False, starting nothing, on
// an owner that has ended or has begun to close its actors.
func ownerStartServingHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	const name = "Owner.start_serving?"
	if len(args) != 4 {
		return nil, fmt.Errorf("vm: %s: expected four operands, got %d", name, len(args))
	}
	owner, ok := args[0].(rt.Owner)
	if !ok {
		return nil, fmt.Errorf("vm: %s: the first operand is %T, not an Owner", name, args[0])
	}
	inbox, ok := args[1].(rt.Closer)
	if !ok {
		return nil, fmt.Errorf("vm: %s: the second operand is %T, not a Closer", name, args[1])
	}
	f, body, err := m.taskBody(name, pos, args[2])
	if err != nil {
		return nil, err
	}
	_, ended, err := m.taskBody(name, pos, args[3])
	if err != nil {
		return nil, err
	}
	var started bool
	if err := rtFault(func() {
		started = rt.OwnerServe(rt.WithKeptFields(m.hostFrame, f.kept), siteOf(nil, pos), owner, inbox, unitBody(body), unitBody(ended))
	}); err != nil {
		return nil, err
	}
	return started, nil
}

// taskBody is the function value arg, of no parameter, and the body that
// runs it in a task.
func (m *Machine) taskBody(name string, pos ir.Pos, arg any) (*functionValue, func(*rt.Frame) any, error) {
	f, err := nullary(name, []any{arg})
	if err != nil {
		return nil, nil, err
	}
	return f, func(fr *rt.Frame) any { return m.runTask(f.inTask(fr), fr, pos) }, nil
}

// unitBody is run as a body whose value is Unit.
func unitBody(run func(*rt.Frame) any) func(*rt.Frame) rt.Unit {
	return func(fr *rt.Frame) rt.Unit {
		run(fr)
		return rt.Unit{}
	}
}

// inTask is f as a function a task running on fr calls: its body, or the
// function run once it has ended. The task starts from the
// fields its body kept (rt.WithKeptFields at the spawn), and f runs under
// fr's fields as they are rather than entering its own.
func (f *functionValue) inTask(fr *rt.Frame) *functionValue {
	if f.kept == nil {
		return f
	}
	body := *f
	body.kept = rt.KeptFields(fr)
	return &body
}

// IdleOwner is an `Owner` with no work, made on a boot frame as boot's own
// call makes one: a flush returns without blocking. A host exercising
// retained functions offers it as an argument.
func IdleOwner() any {
	fr := rt.EnterBoot(rt.NewFrame(context.Background()))
	return rt.OwnerNewExact(fr, rt.DefaultShutdownTimeout, rt.Restart{Tag: 1},
		rt.Backoff{Tag: 1, MaxRestarts: rt.SmallInt(rt.BackoffDefaultMaxRestarts), MaxElapsed: rt.BackoffDefaultMaxElapsed}, rt.GiveUp{Tag: 1})
}
