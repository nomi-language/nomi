package irbuild

import (
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// irDeferScope is one lexical block's deferred calls, in registration order.
// Its runs are appended at that block's exit.
type irDeferScope struct {
	block *ast.Block
	ids   []int
	// outer is the scope that was innermost when this one opened, so an
	// `Iter.loop` iteration can run every scope it opened (loopJump).
	outer *irDeferScope
}

// openDeferScope makes block the scope the next `leading` run registers
// deferred calls in, or answers nil where this builder admits none.
func (bl *irScalarBuilder) openDeferScope(block *ast.Block) *irDeferScope {
	if !bl.deferOK {
		return nil
	}
	scope := &irDeferScope{block: block, outer: bl.openDefers}
	bl.deferScope = scope
	bl.openDefers = scope
	return scope
}

// keepOpenDefers answers a func that makes the open scopes what they are now.
// A lowering that opens a block's scope defers it, so the scope leaves the
// chain however the block's lowering ends, its exit lowered or not.
func (bl *irScalarBuilder) keepOpenDefers() func() {
	saved := bl.openDefers
	return func() { bl.openDefers = saved }
}

// closeDefers appends the scope's runs, most recent first, after the last
// statement's value is routed.
func (bl *irScalarBuilder) closeDefers(scope *irDeferScope, at ast.Node) {
	if scope == nil {
		return
	}
	for i := len(scope.ids) - 1; i >= 0; i-- {
		bl.b.Append(ir.NewRunDefer(bl.g.irNodePos(at), scope.ids[i]))
	}
}

// deferCall lowers `defer call(...)` and `defer on error call(...)`: the
// call is lowered at the defer site and only the call itself is deferred.
// The error-only form is an ir.Defer marked OnError, which the VM drops at
// the scope's normal exit and at a return that is no error.
//
// The spec evaluates a deferred call's operands where the `defer` stands, so
// whatever computes them (another call, a `case` or `if`, a widening, a
// default) stays where it was lowered, and the ir.Defer that replaces the
// call reads their temporaries there. A void Go target is declined.
func (bl *irScalarBuilder) deferCall(t *ast.Defer, scope *irDeferScope) bool {
	call, isCall := t.Call.(*ast.Call)
	switch {
	case scope == nil:
		bl.g.dc.note("a defer outside the own statements of a body, a block or a loop callback")
		return false
	case !isCall:
		bl.g.dc.note("a defer of something other than a call")
		return false
	}
	entry := bl.b
	start := len(entry.Instrs())
	val, _, _, ok := bl.lower(call)
	if !ok {
		return false
	}
	instrs := bl.b.Instrs()
	if (bl.b == entry && len(instrs) == start) || len(instrs) == 0 || instrs[len(instrs)-1].Dst() != val {
		bl.g.dc.note("a deferred call that does not lower to one call")
		return false
	}
	c, isIRCall := instrs[len(instrs)-1].(*ir.Call)
	if !isIRCall || int(c.Dst()) >= len(bl.sides) || !bl.sides[c.Dst()].deferrable {
		bl.g.dc.note("a deferred call to a function that answers no value")
		return false
	}
	if d := bl.registerDefer(scope, t); t.OnError {
		d.SetOnError()
	}
	bl.irDiscardStmtUnit(t)
	return true
}

// registerDefer makes the call the current block appended last a deferred
// one, registered in scope at the node at.
func (bl *irScalarBuilder) registerDefer(scope *irDeferScope, at ast.Node) *ir.Defer {
	bl.defers++
	scope.ids = append(scope.ids, bl.defers)
	return bl.b.DeferLastCall(bl.g.irNodePos(at), bl.defers)
}

// scopedBlock lowers a block statement, `{ ... }`, with no destination: a Go
// name scope around its statements, each lowered as a
// leading statement, then its deferred calls. Its names do not escape, and a
// `with` among its statements holds to its end. Outside a named function's
// body (a lambda's, say) the block admits no `defer`: openDeferScope answers
// no scope there, and deferCall declines.
//
// Its statements may branch. A `return` in a nested arm leaves the
// activation, which runs the block's registered deferred calls and drops its
// overrides on the way out; the block's normal exit is the block its last
// statement ends in, where its deferred calls run and its overrides are
// restored.
func (bl *irScalarBuilder) scopedBlock(block *ast.Block) bool {
	defer bl.keepOpenDefers()()
	defer bl.g.enterBlockTypes(block)()
	lead, tail := bl.g.irScalarBlock(block)
	scope := bl.openDeferScope(block)
	ws := bl.openWithScope(false)
	if !bl.leading(append(lead, tail)) {
		return false
	}
	bl.closeDefers(scope, block)
	bl.closeWithScope(ws, block)
	return true
}

// irScopeHandle is the identity token of a block's saved scope: its handle
// type and the declaration a RefScope reads and a StoreScope restores.
type irScopeHandle struct{}

// irWithScope is one lexical block's `with` statements: an override holds
// from its statement to the end of the block that contains it.
//
// A root scope is an activation's own body (a function's, a lambda's, a test
// case's, or a block every one of whose paths leaves the activation): the
// activation's end restores what it replaced, so nothing is saved. Any other
// block reads the scope in force before its first `with` and restores it at
// its normal exit, after its deferred calls; an exit that leaves the
// activation (a `return`, a `try`, a failure) restores it by leaving.
type irWithScope struct {
	root   bool
	opened bool
	saved  ir.Temp
}

// openWithScope makes a fresh scope the one the next `leading` run lowers its
// `with` statements in, as openDeferScope does for `defer`, and answers it for
// the block's exit. A `with` in a run no site opened a scope for declines,
// since nothing would restore it.
func (bl *irScalarBuilder) openWithScope(root bool) *irWithScope {
	ws := &irWithScope{root: root, saved: ir.NoTemp}
	bl.withScope = ws
	return ws
}

// closeWithScope restores, at a block's normal exit, the scope its first
// `with` saved. A block that every path leaves early has no normal exit (the
// builder stands in a block no edge reaches), and nothing to restore.
func (bl *irScalarBuilder) closeWithScope(ws *irWithScope, at ast.Node) {
	if ws == nil || !ws.opened || !ir.Reachable(bl.f)[bl.b.ID()] {
		return
	}
	bl.b.Append(ir.NewStoreScope(bl.g.irNodePos(at), bl.g.irTypes().Symbol(irScopeHandle{}, "$scope"), ws.saved))
}

// withStmt lowers the statement `with MyApp.field = value` in scope ws: the
// scope in force is saved before a non-root block's first `with`, then the
// value is evaluated and stored for the rest of the block.
func (bl *irScalarBuilder) withStmt(w *ast.With, ws *irWithScope) bool {
	switch {
	case ws == nil:
		bl.g.dc.note("a `with` in a block whose exit the builder does not restore")
		return false
	case bl.inTest && !bl.testApp:
		bl.g.dc.note("an app-field write in a test case with no boot")
		return false
	}
	if !ws.root && !ws.opened {
		bl.saveScope(ws, w)
	}
	return bl.appFieldStore(w)
}

// saveScope reads the running scope at the node at into ws, which
// closeWithScope restores it from.
func (bl *irScalarBuilder) saveScope(ws *irWithScope, at ast.Node) {
	ws.saved = bl.f.NewTemp()
	bl.f.SetType(ws.saved, bl.g.scopeHandleType())
	bl.b.Append(ir.NewRefScope(bl.g.irNodePos(at), ws.saved, bl.g.irTypes().Symbol(irScopeHandle{}, "$scope")))
	ws.opened = true
}

// scopeHandleType is the type of a saved scope's temporary.
func (g *gen) scopeHandleType() *ir.ValType {
	return ir.NewHandleType(g.irTypes().Symbol(irScopeHandle{}, "Scope"))
}
