package irbuild

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// irLocal is the value a body holds for one local: a binding, a pattern's
// name, a lambda's parameter, a capture, a nested fn, or a parameter of
// the function being lowered.
type irLocal struct {
	// temp is the temporary the value lives in, or ir.NoTemp for a
	// parameter of the function, which a read names by sym (ir.RefLocal).
	temp ir.Temp
	k    kind
	// sym is a function parameter's declaration identity.
	sym *ir.Symbol
}

// declareLocal records that the local whose name is written at (line, col)
// holds t at kind k in this body: the declaration the checker resolves a
// read of it to (identRef) stands there. A later declaration at the same
// position, the same source lowered again, replaces it.
func (bl *irScalarBuilder) declareLocal(line, col int, t ir.Temp, k kind) {
	if bl.locals == nil {
		bl.locals = map[analysis.Pos]irLocal{}
	}
	bl.locals[analysis.Pos{Line: line, Col: col}] = irLocal{temp: t, k: k}
}

// localAt is the local declared at pos that this body holds: its own, or,
// for the function's root body, a parameter of the function. A callee's
// default lowered at a call site sees its own parameters only.
func (bl *irScalarBuilder) localAt(pos analysis.Pos) (irLocal, bool) {
	if l, held := bl.locals[pos]; held {
		return l, true
	}
	if bl.defaultScope || bl.parent != nil {
		return irLocal{}, false
	}
	l, param := bl.sh.declared[pos]
	return l, param
}

// verifyLocalKey fails, under substVerify, when the value identRead found
// for t by its name (route, v at kind k) is not the local the body holds at
// the declaration the checker resolved t to (identRef, localAt): the same
// temporary, or for a parameter the same declaration identity, at the same
// kind, and no local at all for a read of a `once` or a function.
func (bl *irScalarBuilder) verifyLocalKey(t *ast.Ident, v ir.Temp, k kind, route readRoute) {
	g := bl.g
	if !substVerify || g.unchecked[t] || g.srcFA() == nil {
		return
	}
	sym := g.identRef(t)
	if sym == nil || route == readRecorded {
		return
	}
	if bl.defaultScope || t.Name == analysis.RefinementLiteralName || bl.readsOwnClosure(t.Name) {
		// A callee's default and a recursive nested fn's read of itself
		// bind no declaration of their own yet, and a refinement rule's
		// literal has none.
		return
	}
	l, found := bl.localAt(sym.Pos)
	var agree bool
	switch route {
	case readCaptured:
		if c, held := bl.captured[t.Name]; !held || c.temp != v {
			// A Unit the closure makes afresh: the enclosing body's read
			// was held.
			return
		}
		agree = found && l.temp == v && l.k == k
	case readBound:
		agree = found && l.temp == v && l.k == k
	case readParam:
		agree = found && l.temp == ir.NoTemp && l.k == k && l.sym == bl.sh.syms[t.Name]
	default:
		agree = !found
	}
	if agree {
		return
	}
	held := "no local"
	if found {
		held = fmt.Sprintf("the local %d at %s", l.temp, l.k.nomi())
	}
	g.calleeMismatch(t.Line, t.Col, fmt.Sprintf("the builder reads `%s` by its name (route %d) as %d at %s, and the body holds %s at the declaration %d:%d",
		t.Name, route, v, k.nomi(), held, sym.Pos.Line, sym.Pos.Col))
}
