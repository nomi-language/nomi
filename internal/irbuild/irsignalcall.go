package irbuild

import (
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// A call to an iter-sensitive function from inside an iteration callback.
//
// The checker admits such a call anywhere in a callback's own scope (its
// tail, a binding followed by more code, an `if` or `case` arm, an
// argument) and in an iter-sensitive function's own body, which is itself
// called from one. The callee's body is lowered in the adapter's signalling
// form (namedCtlForm), so its answer is a value or a control outcome; the
// call writes it whole into a temporary of type Any and the caller reads it
// (ir.CtlRead, internal/ir/ctl.go):
//
//	continue   the caller leaves as its own `continue` would: the rest of
//	           the callback does not run
//	break      the caller leaves as its own bare `break` would
//	break v    v is the call's value and the caller runs on; the iteration
//	           stops once the callback answers (`break v` is `return v`
//	           then stop). In a callback or a named function that is
//	           ir.ArmStop; in an inline Iter.loop body it is the loop's
//	           pending flag, which loopJump reads at the end of the
//	           iteration.
//	otherwise  the value
//
// A caller that is itself an iter-sensitive function passes the signal on
// to its own caller the same way, so a chain of calls ends at the iteration
// the outermost callback belongs to. A `defer` in the caller runs as it
// leaves, as for its own `break` or `continue`.

// signallingCall emits the call to sig with args and the reading of its
// answer, and answers the call's value.
func (bl *irScalarBuilder) signallingCall(t *ast.Call, sig *fnSig, args []ir.Temp) (ir.Temp, kind, bool, bool) {
	pos := bl.g.irPos(t.Line, t.Col)
	c := ir.NewCall(pos, bl.f.NewTemp(), ir.OrdinaryCall, bl.g.irFunctionCallee(sig), args...)
	bl.b.Append(c)
	bl.f.SetType(c.Dst(), ir.AnyType)
	code := ir.NewCtlRead(pos, bl.f.NewTemp(), c.Dst(), ir.CtlPartCode)
	bl.b.Append(code)
	bl.side(code.Dst(), irScalarSide{k: kindInt})

	join := bl.f.NewBlock(pos, "call answered")
	signalled := bl.f.NewBlock(pos, "call signalled")
	bl.b.SetTerm(ir.NewBranch(pos, bl.ctlIs(pos, code.Dst(), ir.CtlNone), join.ID(), signalled.ID()))

	bl.b = signalled
	skip := bl.f.NewBlock(pos, "call continued")
	other := bl.f.NewBlock(pos, "call broke")
	bl.b.SetTerm(ir.NewBranch(pos, bl.ctlIs(pos, code.Dst(), ir.CtlSkip), skip.ID(), other.ID()))
	bl.b = skip
	bl.signalLeave(t, pos, false)

	bl.b = other
	stop := bl.f.NewBlock(pos, "call stopped")
	arm := bl.f.NewBlock(pos, "call broke with a value")
	bl.b.SetTerm(ir.NewBranch(pos, bl.ctlIs(pos, code.Dst(), ir.CtlStop), stop.ID(), arm.ID()))
	bl.b = stop
	bl.signalLeave(t, pos, true)

	bl.b = arm
	if lp := bl.loop; lp != nil && lp.pending == ir.NoTemp {
		// A callee that cannot `break` (analysis.CallsIterBreak) never
		// answers here.
	} else if lp != nil {
		on := ir.NewBool(pos, bl.f.NewTemp(), true)
		bl.b.Append(on)
		bl.side(on.Dst(), irScalarSide{k: kindBool})
		bl.loopCopy(t, lp.pending, on.Dst())
	} else {
		bl.b.Append(ir.NewArmStop(pos))
	}
	bl.b.SetTerm(ir.NewJump(pos, join.ID()))

	bl.b = join
	if sig.result == kindUnit {
		u := ir.NewUnit(pos, bl.f.NewTemp())
		bl.b.Append(u)
		bl.side(u.Dst(), irScalarSide{k: kindUnit})
		return u.Dst(), kindUnit, false, true
	}
	v := ir.NewCtlRead(pos, bl.f.NewTemp(), c.Dst(), ir.CtlPartValue)
	bl.b.Append(v)
	bl.side(v.Dst(), irScalarSide{k: sig.result})
	return v.Dst(), sig.result, false, true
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

// signalLeave ends the current block as the caller's own `continue` (brk
// false) or bare `break` (brk true) would: the loop's, inside an inline
// Iter.loop body, and otherwise the callback's or iter-sensitive
// function's return with that outcome.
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
