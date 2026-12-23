package vm

import (
	"errors"
	"fmt"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// pendingDefer is one registered deferred call with the operands read at its
// registration, and the runtime frame in effect then, so an app field replaced
// after the `defer` statement is not what the deferred call reads.
//
// onError marks an error-only registration, `defer on error`, which runs
// only on an error exit (dropErrorDefers).
type pendingDefer struct {
	id      int
	call    *ir.Call
	args    []any
	fn      any
	runtime *rt.Frame
	onError bool
}

// block is the `concurrent` block the registration ends, or nil for a
// `defer` of the program's.
func (d pendingDefer) block() *scopeValue {
	if len(d.args) != 1 {
		return nil
	}
	block, _ := d.args[0].(*scopeValue)
	return block
}

// deferInstr registers a deferred call. Its operands are read now, at the
// `defer` statement.
func deferInstr(fr *frame, n *ir.Defer) error {
	args, fn, err := callOperands(fr, n.Call())
	if err != nil {
		return err
	}
	fr.deferred = append(fr.deferred, pendingDefer{id: n.ID(), call: n.Call(), args: args, fn: fn, runtime: fr.runtime, onError: n.OnError()})
	return nil
}

// dropErrorDefers removes the error-only registrations of an activation
// returning normally with result, unless result is a failure: an `Err`, or
// a `None`. A callback's `break` or `continue` is no error exit. A fault, or a panic unwinding the activation, is an error exit
// and keeps them.
func dropErrorDefers(fr *frame, result func() any) {
	n := 0
	for _, d := range fr.deferred {
		if d.onError {
			n++
		}
	}
	if n == 0 {
		return
	}
	if carries, isShape := shapeCarries(result()); isShape && !carries {
		return
	}
	kept := fr.deferred[:0]
	for _, d := range fr.deferred {
		if !d.onError {
			kept = append(kept, d)
		}
	}
	clear(fr.deferred[len(kept):])
	fr.deferred = kept
}

// runDeferInstr runs the most recent registration at its scope's normal exit,
// or drops it, unrun, when it is error-only.
// A scope's RunDefers are in reverse registration order, so that registration
// is the one the instruction names. A failing cleanup reports through
// rt.DeferredCleanupError, and the activation's exit runs the rest. A failing
// block end is the block's own failure, a task's, and reports as it is.
func (m *Machine) runDeferInstr(fr *frame, n *ir.RunDefer) error {
	last := len(fr.deferred) - 1
	if last < 0 || fr.deferred[last].id != n.ID() {
		return fmt.Errorf("vm: %s: %s does not name the most recent registered deferred call",
			fr.fn.Name(), n)
	}
	d := fr.deferred[last]
	fr.deferred = fr.deferred[:last]
	if d.onError {
		return nil
	}
	_, err := m.invokeDeferred(fr, d)
	if err != nil && d.block() == nil {
		return rt.DeferredCleanupError(d.call.Pos().Line(), err)
	}
	return err
}

// unwindDefers runs every deferred call an exit left behind, most recent
// first, as each enclosing scope's cleanup does. However a deferred call
// ends, by returning, failing or unwinding by a cancellation, the ones
// registered before it still run. The exit in progress stays the
// activation's outcome: unwinding, the panic an activation unwinds with
// (execGuarded), which is raised again once every call has run; else err,
// the failure it was leaving with, which a cleanup's failure is joined
// after. Only a normal exit (both nil) takes a cleanup's outcome: its
// failure, the cleanup failures joined into one error, or its unwind,
// raised once every call has run.
//
// The end of a `concurrent` block (pendingDefer.block) runs here in its
// place among them. It is told whether a trap or an unwind is leaving the
// block, which a failed assertion or `try` in a test body (endsCase) is
// not, and its own failure, a task's or a machine limit, is no
// cleanup's: it becomes the outcome.
func (m *Machine) unwindDefers(fr *frame, v any, err error, unwinding any) (any, error) {
	normal := err == nil && unwinding == nil
	var stopped any
	for len(fr.deferred) != 0 {
		last := len(fr.deferred) - 1
		d := fr.deferred[last]
		fr.deferred = fr.deferred[:last]
		block := d.block()
		if block != nil {
			block.failed = err != nil && !endsCase(err) || unwinding != nil || stopped != nil
		}
		cleanupErr, unwound := m.cleanUp(fr, d)
		if unwound != nil {
			if stopped == nil {
				stopped = unwound
			}
			continue
		}
		if cleanupErr != nil && block != nil {
			v, err = nil, cleanupErr
			continue
		}
		if cleanupErr != nil {
			wrapped := rt.DeferredCleanupError(d.call.Pos().Line(), cleanupErr)
			if err != nil {
				// Both wrapped: the first failure keeps its kind (a fault, an
				// assertion), and the cleanup's is reported after it.
				err = fmt.Errorf("%w; cleanup error: %w", err, wrapped)
			} else {
				v, err = nil, wrapped
			}
		}
	}
	if unwinding != nil {
		panic(unwinding)
	}
	if stopped != nil && normal {
		panic(stopped)
	}
	return v, err
}

// endsCase reports whether err is a test body's failed assertion or `try`.
// Each is an exit the program wrote, as a `return` is, which leaves as an
// error only for the runner to report it.
func endsCase(err error) bool {
	var early *tryReturn
	_, assertion := asAssertFailure(err)
	return assertion || errors.As(err, &early)
}

// cleanUp runs one deferred call for unwindDefers, and answers its failure,
// or the cancellation it unwound by (rt.Unwound), which unwindDefers holds
// while the calls registered before it run. Any other panic goes on.
func (m *Machine) cleanUp(fr *frame, d pendingDefer) (err error, unwound any) {
	defer func() {
		if r := recover(); r != nil {
			if !rt.Unwound(r) {
				panic(r)
			}
			unwound = r
		}
	}()
	_, err = m.invokeDeferred(fr, d)
	return err, nil
}

// invokeDeferred runs a registration under the runtime frame it was
// registered in, and restores the activation's own afterward. Once the
// task or deadline that frame answers to has ended (rt.Frame.Ended), the
// call runs on a frame shielded from that stop (rt.Unstoppable): with no
// safe point, and with waits that only its final stop ends, so a cleanup the
// stop unwinds through runs to its end instead of stopping at its own first
// call or wait. The context is read rather than the stop flag, which a task
// woken from a wait by its cancel can reach its cleanup before.
func (m *Machine) invokeDeferred(fr *frame, d pendingDefer) (any, error) {
	current := fr.runtime
	fr.runtime = d.runtime
	if fr.runtime.Ended() {
		fr.runtime = rt.Unstoppable(fr.runtime)
	}
	defer func() { fr.runtime = current }()
	return m.invoke(fr, d.call, d.args, d.fn)
}
