package vm

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// A std/concurrency `ConcurrentScope` is an rt.TaskScope, whatever it is the scope of: a
// block's, bound to the name on its opening line (blockScopeHost), the
// program's, in the Startup its boot receives (startupValue), or an actor's. std's `flush` and `of_actor` are
// generated adapters (internal/stdlibadapters) over it. The hosts here start
// a task on one, whose body is a retained function value run on the frame rt
// gives the task.

// spawnKind is which spawn spawnHost answers.
type spawnKind uint8

const (
	// spawnTask is `t = Task.spawn(scope, body)`, a bound handle
	// (rt.TaskScopeSpawn).
	spawnTask spawnKind = iota
	// spawnStarted is `_ = Task.spawn(scope, body)`, a handle the checker
	// recorded as discarded (analysis.ResolvedCall.Unawaited): a task a
	// block waits for at its end, also when it is left early
	// (rt.TaskScopeStart).
	spawnStarted
	// spawnWithTimeout is std's internal `Task.spawn_with_timeout(scope, wait, body)`,
	// under `timer.with_timeout`: a task whose Go context answers a deadline the
	// wait away (rt.TaskScopeSpawnWithTimeout).
	spawnWithTimeout
)

// spawnHost is a spawn of a task, as kind says: body runs as a task of the
// scope, the first operand. On a scope that has ended the task is already
// canceled.
func spawnHost(name string, kind spawnKind) hostFn {
	operands := 2
	if kind == spawnWithTimeout {
		operands = 3
	}
	return func(m *Machine, pos ir.Pos, args []any) (any, error) {
		if len(args) != operands {
			return nil, fmt.Errorf("vm: %s: expected %d operands, got %d", name, operands, len(args))
		}
		scope, ok := args[0].(rt.TaskScope)
		if !ok {
			return nil, fmt.Errorf("vm: %s: the first operand is %T, not a ConcurrentScope", name, args[0])
		}
		var wait rt.Duration
		bodyArg := args[1]
		if kind == spawnWithTimeout {
			if wait, ok = durationOperand(args[1]); !ok {
				return nil, fmt.Errorf("vm: %s: the wait is %T, not a Duration", name, args[1])
			}
			bodyArg = args[2]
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
				h = rt.TaskScopeStart(fr, site, scope, body)
			case spawnWithTimeout:
				h = rt.TaskScopeSpawnWithTimeout(fr, site, scope, wait, body)
			default:
				h = rt.TaskScopeSpawn(fr, site, scope, body)
			}
		}); err != nil {
			return nil, err
		}
		return &taskValue{t: h}, nil
	}
}

// startServingHost is std's internal `ConcurrentScope.start_serving?(scope, inbox,
// body, ended)`, under `ConcurrentScope.serve`: body runs as a task of the scope
// that reads inbox, which the scope closes, and ended once it has ended
// (rt.TaskScopeServe). It answers False, starting nothing, on a scope that has ended or has begun to close its actors.
func startServingHost(m *Machine, pos ir.Pos, args []any) (any, error) {
	const name = "ConcurrentScope.start_serving?"
	if len(args) != 4 {
		return nil, fmt.Errorf("vm: %s: expected four operands, got %d", name, len(args))
	}
	scope, ok := args[0].(rt.TaskScope)
	if !ok {
		return nil, fmt.Errorf("vm: %s: the first operand is %T, not a ConcurrentScope", name, args[0])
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
		started = rt.TaskScopeServe(rt.WithKeptFields(m.hostFrame, f.kept), siteOf(nil, pos), scope, inbox, unitBody(body), unitBody(ended))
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

// IdleScope is a `ConcurrentScope` with no work, the program's: a flush returns
// without blocking. A host exercising retained functions offers it as an
// argument.
func IdleScope() any { return rt.TaskScopeOfProgram() }
