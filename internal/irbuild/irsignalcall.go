package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// A forwarding callback's call to an iter-sensitive function.
//
// The checker admits a call to an iter-sensitive function in one place:
// as the whole body of an iteration callback that forwards its parameters
// to it (analysis.ForwardedCall), `fn acc = 0, x -> keep(acc, x)` or
// `Iter.loop(fn n = 0 -> step(n))`. The callee's body is lowered in the
// adapter's signalling form (namedCtlForm), so its answer is a value or a
// control outcome; the call writes it whole into a temporary of type Any
// and the callback reads it (ir.CtlRead, internal/ir/ctl.go):
//
//	continue   the callback leaves as its own `continue` would
//	break      the callback leaves as its own bare `break` would
//	break v    the callback leaves as its own `break v` would
//	otherwise  the value is the callback's answer
//
// The call is the callback's whole body, so nothing of the callback's runs
// after it, and its signal is the callback's own.

// forwardsSignal reports whether cb, an iteration callback, forwards to an
// iter-sensitive function: the callee's signals are then the callback's.
func (g *gen) forwardsSignal(cb ast.Node) bool {
	call := analysis.ForwardedCall(cb)
	return call != nil && g.srcFA().IterSensitiveCallee(call.Func) != nil
}

// signalForward is the call a lambda body or an inline Iter.loop body
// forwards to when its whole body is one call (the statements before the
// tail, lead, are none), or nil. A call to an iter-sensitive function
// lowers only as this call (signallingCall).
func signalForward(lead []ast.Node, tail ast.Node) *ast.Call {
	if len(lead) != 0 {
		return nil
	}
	call, _ := tail.(*ast.Call)
	return call
}

// iterSensitiveCall reports whether a call to decl must lower as
// signallingCall, and declines when it cannot: decl is iter-sensitive and
// the call is not the forwarding call of the callback being lowered, which
// the checker rejects.
func (bl *irScalarBuilder) iterSensitiveCall(t *ast.Call, decl *ast.FuncDef, name string) (signalling, ok bool) {
	if !analysis.IterSensitive(decl) {
		return false, true
	}
	if t == nil || t != bl.signalCall || (bl.ctl == irCtlNone && bl.loop == nil) {
		irDeclineNote("a call to a function that uses break or continue that is not the whole body of an iteration callback: " + name)
		return true, false
	}
	return true, true
}

// signallingCall emits the forwarding call t to callee with args, whose
// declaration is decl and result kind result, and the reading of its
// answer, and answers the call's value.
func (bl *irScalarBuilder) signallingCall(t *ast.Call, decl *ast.FuncDef, callee *ir.Symbol, args []ir.Temp, result kind) (ir.Temp, kind, bool, bool) {
	pos := bl.g.irPos(t.Line, t.Col)
	c := ir.NewCall(pos, bl.f.NewTemp(), ir.OrdinaryCall, callee, args...)
	bl.b.Append(c)
	bl.f.SetType(c.Dst(), ir.AnyType)
	code := ir.NewCtlRead(pos, bl.f.NewTemp(), c.Dst(), ir.CtlPartCode)
	bl.b.Append(code)
	bl.side(code.Dst(), irScalarSide{k: kindInt})

	join := bl.f.NewBlock(pos, "call answered")
	signalled := bl.f.NewBlock(pos, "call signalled")
	bl.b.SetTerm(ir.NewBranch(pos, bl.ctlIs(pos, code.Dst(), ir.CtlNone), join.ID(), signalled.ID()))
	bl.b = signalled
	if !analysis.FuncIterSignals(decl).Break {
		// A callee with no `break` answers a value or its `continue`.
		bl.signalLeave(t, pos, false)
	} else {
		skip := bl.f.NewBlock(pos, "call continued")
		other := bl.f.NewBlock(pos, "call broke")
		bl.b.SetTerm(ir.NewBranch(pos, bl.ctlIs(pos, code.Dst(), ir.CtlSkip), skip.ID(), other.ID()))
		bl.b = skip
		bl.signalLeave(t, pos, false)

		bl.b = other
		stop := bl.f.NewBlock(pos, "call stopped")
		valued := bl.f.NewBlock(pos, "call broke with a value")
		bl.b.SetTerm(ir.NewBranch(pos, bl.ctlIs(pos, code.Dst(), ir.CtlStop), stop.ID(), valued.ID()))
		bl.b = stop
		bl.signalLeave(t, pos, true)

		bl.b = valued
		if result == kindUnit {
			// `break` with a Unit answer is a bare `break`.
			bl.signalLeave(t, pos, true)
		} else {
			v := ir.NewCtlRead(pos, bl.f.NewTemp(), c.Dst(), ir.CtlPartValue)
			bl.b.Append(v)
			bl.side(v.Dst(), irScalarSide{k: result})
			if lp := bl.loop; lp != nil {
				bl.loopCopy(t, lp.answer, v.Dst())
				bl.loopJump(bl.b, t, lp, lp.exit)
				lp.broke = true
			} else {
				bl.b.SetTerm(ir.NewReturnCtl(pos, v.Dst(), ir.CtlEmitStop))
			}
		}
	}

	bl.b = join
	if result == kindUnit {
		u := ir.NewUnit(pos, bl.f.NewTemp())
		bl.b.Append(u)
		bl.side(u.Dst(), irScalarSide{k: kindUnit})
		return u.Dst(), kindUnit, false, true
	}
	v := ir.NewCtlRead(pos, bl.f.NewTemp(), c.Dst(), ir.CtlPartValue)
	bl.b.Append(v)
	bl.side(v.Dst(), irScalarSide{k: result})
	return v.Dst(), result, false, true
}

// ctlIs answers a Bool temporary: whether the control outcome code holds
// is want.
func (bl *irScalarBuilder) ctlIs(pos ir.Pos, code ir.Temp, want ir.Ctl) ir.Temp {
	k := ir.NewInt(pos, bl.f.NewTemp(), int64(want))
	bl.b.Append(k)
	bl.side(k.Dst(), irScalarSide{k: kindInt})
	eq := ir.NewCompare(pos, bl.f.NewTemp(), ir.OpEq, ir.ValInt, code, k.Dst())
	bl.b.Append(eq)
	bl.side(eq.Dst(), irScalarSide{k: kindBool})
	return eq.Dst()
}

// signalLeave ends the current block as the callback's own `continue`
// (brk false) or bare `break` (brk true) would: the loop's, inside an
// inline Iter.loop body, and otherwise the callback's return with that
// outcome.
func (bl *irScalarBuilder) signalLeave(at ast.Node, pos ir.Pos, brk bool) {
	lp := bl.loop
	if lp == nil {
		bl.ctlLeave(pos, brk)
		return
	}
	if !brk {
		bl.loopJump(bl.b, at, lp, lp.head)
		return
	}
	bl.loopCopy(at, lp.answer, lp.state)
	bl.loopJump(bl.b, at, lp, lp.exit)
	lp.broke = true
}
