package vm

import (
	"context"
	"errors"
	"fmt"

	"github.com/nomi-language/nomi/internal/ir"

	"github.com/nomi-language/nomi/rt"
)

// Main runs the program as `nomi run` does: boot (when the program records
// one), then `main`, on one rt frame. Shutdown is two steps in order,
// whether `main` returned or faulted: the program's scope drains, then
// boot's cleanup runs. A boot that returns `Err` fails
// the run as main returning it does, without running main, and any other
// boot failure is wrapped as `boot() failed`.
//
// handleSignals installs rt's SIGINT/SIGTERM handler after boot; only a caller
// that owns the process passes true.
//
// The error is either the program's own failure or this machine's limit;
// ProgramFailure tells them apart.
func (m *Machine) Main(ctx context.Context, args []string, handleSignals bool) error {
	_, err := m.entry(ctx, "main", args, handleSignals, func(run *Machine) (any, error) {
		result, err := run.Run("main")
		if err != nil {
			return nil, err
		}
		// Rendered here, before shutdown, so a Display impl that reads an
		// application field still finds the app boot published.
		return nil, run.mainResultError(result)
	})
	return err
}

// MainError is a `fn main` that returned `Err`: the program's failure, which
// `nomi run` prints to stderr before exiting 1. Text is the payload's Display
// rendering when its type implements Display (a String is itself), and its
// Debug rendering otherwise.
type MainError struct {
	Text string
}

// Error is the line `nomi run` prints: `error: ` and the payload's text.
func (e *MainError) Error() string { return "error: " + e.Text }

// mainResultError is the failure `main`'s own result reports, or nil. A
// failed `assert` whose boundary is `main` makes main return
// `Err(AssertionFailure)`, reported as the assertion. Any other `Err` is a
// *MainError carrying the payload's text.
func (m *Machine) mainResultError(result any) error {
	e, isRec := enumRecord(result)
	if !isRec || !isEnum(e, "results.Result") || variantName(e) != "Err" {
		return nil
	}
	payload, has := payloadOf(e)
	if !has {
		return nil
	}
	if f, isFailure := nomiFailureOf(payload); isFailure {
		return &assertFailure{failure: f.Report()}
	}
	if m.mod.MainExits() {
		return exitOf(payload)
	}
	text, err := m.failureText(m.mod.MainFailure(), payload)
	if err != nil {
		return err
	}
	return &MainError{Text: text}
}

// failureText renders an `Err` payload main or a boot returned through sym,
// the entry module's `main failure` function (ir.Module.SetMainFailure) or
// the boot's `boot failure` function (ir.BootDecl.Render). A nil sym,
// because the builder could not render the error type, gets the payload's
// structural text.
func (m *Machine) failureText(sym *ir.Symbol, payload any) (string, error) {
	if sym == nil {
		return rt.RowText(payload), nil
	}
	fn, err := m.resolveFunc(sym, "main")
	if err != nil {
		return rt.RowText(payload), nil
	}
	out, err := m.call(fn, []any{payload})
	if err != nil {
		return "", err
	}
	text, ok := out.(string)
	if !ok {
		return "", fmt.Errorf("vm: %s returned %T, not a String", sym.Name(), out)
	}
	return text, nil
}

// Call runs f with args as an embedding host calls a Nomi function: boot,
// then f, on one rt frame of ctx, with Main's shutdown. It answers f's result.
func (m *Machine) Call(ctx context.Context, f *ir.Func, args []any) (any, error) {
	return m.entry(ctx, f.Name(), nil, false, func(run *Machine) (any, error) {
		return run.callWithFrame(f, args, run.hostFrame)
	})
}

// entry is Main and Call: boot, body, shutdown. The activation runs on a
// host's frame of ctx (rt.NewHostFrame), so ctx's end unwinds its main line
// as a cancellation unwinds a task, and the activation answers ctx's error.
// It is a main line of rt's task registry, named name in a deadlock's
// report: a deadlock among its tasks is its fault (rt.MainLine), taken out
// once everything below, the drain and boot's cleanup too, has run.
func (m *Machine) entry(ctx context.Context, name string, args []string, handleSignals bool, body func(*Machine) (any, error)) (result any, err error) {
	fr := rt.NewHostFrame(m.withDiagnostics(ctx))
	defer rt.MainLine(fr, name)()
	if m.dbg != nil {
		m.dbg.adopt(fr)
	}
	defer func() {
		if r := recover(); r != nil {
			e, isFault := r.(*rt.Error)
			switch {
			case isFault:
				err = &Fault{err: e}
			case rt.Unwound(r):
				result, err = nil, stoppedBy(ctx)
			default:
				panic(r)
			}
		}
		rt.DrainProgram()
		func() {
			defer func() {
				if r := recover(); r != nil {
					if err == nil {
						err = &Fault{err: fmt.Errorf("%v", r)}
					} else {
						err = fmt.Errorf("%w; cleanup error: %v", err, r)
					}
				}
			}()
			rt.RunBootCleanup(fr)
		}()
		// What a writer the program never closed buffered reaches its file,
		// as a process exit flushes buffered output.
		rt.FlushOpenWriters()
		// A SIGINT or SIGTERM started the drain (rt.InstallShutdownSignals):
		// the program ends with that signal's status whatever main answered,
		// as the signal's own goroutine ends it when main is still running.
		// A failure main reported is kept as the exit's message.
		if status := rt.ShutdownStatus(); status != 0 {
			exit := &Exit{Code: status}
			if err != nil {
				exit.Message = err.Error()
			}
			err = exit
		}
		// The program's scope is process-wide and a drained one takes no new
		// work, so it is dropped for the next program this process runs: the
		// REPL's next input, the tour's next block.
		rt.ResetProgram()
	}()
	run, err := m.bootOn(fr, args)
	if err != nil {
		return nil, err
	}
	if handleSignals {
		stop := rt.InstallShutdownSignals(fr)
		defer stop()
	}
	return body(run)
}

// bootOn answers the machine whose calls run on fr: this one when the
// program records no boot, and otherwise the view boot published its app
// in, booted with the program arguments args. A boot that returns `Err` is a
// *MainError, as main returning it is; any other boot failure is wrapped as
// `boot() failed`.
func (m *Machine) bootOn(fr *rt.Frame, args []string) (*Machine, error) {
	run := *m
	run.hostFrame = fr
	if m.boot == nil {
		return &run, nil
	}
	booted, bootErr := m.bootWith(m.boot, startupValue(args, m.hostEnv), fr)
	if bootErr != nil {
		if failed, isFailed := bootErr.(*BootError); isFailed {
			// main does not run, and the run fails as one whose main
			// returned the same `Err` does.
			if failed.exit != nil {
				return nil, failed.exit
			}
			return nil, &MainError{Text: failed.Text}
		}
		if _, internal := AsCompilePanic(bootErr); internal {
			return nil, bootErr
		}
		if _, isLimit := ProgramFailure(bootErr); isLimit {
			return nil, bootErr
		}
		return nil, &Fault{err: fmt.Errorf("boot() failed: %w", bootErr)}
	}
	return booted, nil
}

// ProgramFailure sorts an error this machine answered. A Nomi fault or a
// failed assertion is the PROGRAM's failure, answered as the error `nomi run`
// reports (an assertion as its `*rt.AssertionFailure`, which the shared
// renderer draws). Anything else is this machine's limit — an instruction it
// has no arm for, a callee it cannot resolve — and limit is true: the program
// did not fail, it could not run here.
func ProgramFailure(err error) (failure error, limit bool) {
	if err == nil {
		return nil, false
	}
	if cp, internal := AsCompilePanic(err); internal {
		// A compiler bug: neither the program's failure nor a limit.
		return cp, false
	}
	if a, isAssertion := asAssertFailure(err); isAssertion {
		return a, false
	}
	if _, isFault := asFault(err); isFault {
		return err, false
	}
	var mainErr *MainError
	if errors.As(err, &mainErr) {
		return err, false
	}
	var exit *Exit
	if errors.As(err, &exit) {
		return err, false
	}
	return err, true
}

// TestRoots are what a run of entry's tests starts from: the body of each,
// and the boot of its group with the function that makes the boot's Startup.
func TestRoots(entry *ir.Module) (roots []*ir.Func, boots []*ir.Symbol) {
	for _, c := range entry.Tests() {
		roots = append(roots, c.Fn())
		if b := c.Group().Boot; b != nil {
			boots = append(boots, b, c.Group().Startup)
		}
	}
	return roots, boots
}

// MainRoots are the functions a run of main can call first, which is what a
// reachability check over a run starts from: main, and the entry module's
// `main failure` renderer when it has one (ir.Module.SetMainFailure).
func MainRoots(entry *ir.Module, main *ir.Func) []*ir.Func {
	roots := []*ir.Func{main}
	if sym := entry.MainFailure(); sym != nil {
		if f := entry.FuncFor(sym); f != nil {
			roots = append(roots, f)
		}
	}
	return roots
}
