package irbuild

// `concurrent { body }` and the `std/tasks` calls inside it.
//
// The block's body is lowered in place, as a block statement's is, so a
// `try`, `return`, `break` or `continue` in it leaves what it leaves
// anywhere else in the function. Around the body the builder opens the
// block's scope and registers its end as a deferred call, so the machinery
// that runs a `defer` at every exit ends the block there too (openConcurrent).
//
// `Task.spawn(scope, body)` takes the block's Owner and a zero-parameter
// function value, and lowers as a scope's spawns do (scopeSpawn).
// `Task.await`, `Task.outcome`, `Task.cancel` and std's own
// `Task.ended_within?` take one task handle. Each is a host crossing named
// `Task.<method>`, and the VM calls the `rt` task runtime.

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// irOpenBlock is a `concurrent` block whose body is being lowered: the scope
// that holds its end as a deferred call, and the running scope its normal
// end restores.
type irOpenBlock struct {
	end  *irDeferScope
	with *irWithScope
}

// openConcurrent opens the block t: it saves the running scope, enters the
// block's own, registers the block's end as a deferred call and binds the
// block's name. The body's own `defer`s register after the end does, so
// they run before it, whichever way control leaves: the body's last
// statement (closeConcurrent), a jump of a loop around the block (loopJump),
// or any exit of the activation, where the VM runs what is pending.
// restore puts the builder's state back; the caller defers it.
func (bl *irScalarBuilder) openConcurrent(t *ast.ConcurrentBlock) (open *irOpenBlock, restore func(), ok bool) {
	if t.Body == nil {
		panic("irbuild: openConcurrent: the parser gives every concurrent block a body")
	}
	keepDefers, deferOK, recording := bl.keepOpenDefers(), bl.deferOK, bl.recording
	restore = func() {
		keepDefers()
		bl.deferOK, bl.recording = deferOK, recording
	}
	// A `defer` in the body has the body's end to run at, whatever holds the
	// block, and an assertion subject reads the block's value alone.
	bl.deferOK, bl.recording = true, 0

	at := bl.g.irNodePos(t)
	open = &irOpenBlock{end: &irDeferScope{block: t.Body, outer: bl.openDefers}, with: &irWithScope{}}
	bl.saveScope(open.with, t)
	scope := ir.NewHostCall(at, bl.f.NewTemp(), ir.OrdinaryCall, bl.g.irCalleeSym("concurrent", "concurrent"))
	bl.f.SetType(scope.Dst(), bl.g.scopeHandleType())
	bl.b.Append(scope)
	end := ir.NewHostCall(at, bl.f.NewTemp(), ir.OrdinaryCall, bl.g.irCalleeSym("concurrent.end", "concurrent.end"), scope.Dst())
	bl.b.Append(end)
	bl.side(end.Dst(), irScalarSide{k: kindUnit, deferrable: true})
	bl.registerDefer(open.end, t)
	bl.openDefers = open.end
	bl.b.Append(ir.NewStoreScope(at, bl.g.irTypes().Symbol(irScopeHandle{}, "$scope"), scope.Dst()))

	id := t.Scope
	if id == nil || ast.IsDiscardName(id.Name) {
		return open, restore, true
	}
	k, recorded := bl.valueKind("a `concurrent` block's scope", id)
	if !recorded {
		return open, restore, false
	}
	named := ir.NewHostCall(at, bl.f.NewTemp(), ir.OrdinaryCall, bl.g.irCalleeSym("concurrent.scope", "concurrent.scope"), scope.Dst())
	bl.b.Append(named)
	bl.side(named.Dst(), irScalarSide{k: k})
	bind := ir.NewBind(bl.g.irPos(id.Line, id.Col), bl.f.NewTemp(), named.Dst(), ir.NewSymbol(id.Name))
	bl.b.Append(bind)
	bl.side(bind.Dst(), irScalarSide{k: k})
	bl.declareLocal(id.Line, id.Col, bind.Dst(), k)
	bl.declareBind(bind, k)
	return open, restore, true
}

// closeConcurrent ends the block at its body's normal end.
func (bl *irScalarBuilder) closeConcurrent(open *irOpenBlock, t *ast.ConcurrentBlock) {
	bl.closeDefers(open.end, t)
	bl.closeWithScope(open.with, t)
}

// concurrent lowers a `concurrent` block for its value, its body's last
// expression. A block whose body leaves instead is lowered by leavingBlocks,
// and one that is a statement of a test body by testStmt.
func (bl *irScalarBuilder) concurrent(t *ast.ConcurrentBlock) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	result, recorded := bl.valueKind("concurrent", t)
	if !recorded {
		bl.g.dc.note("a `concurrent` block with no type in the checker's records")
		return no()
	}
	open, restore, ok := bl.openConcurrent(t)
	defer restore()
	if !ok {
		return no()
	}
	val, k, ok := bl.typedRegionValue(t.Body, result)
	if !ok {
		return no()
	}
	bl.closeConcurrent(open, t)
	return val, k, true, true
}

// taskCall lowers the `std/tasks` calls this producer retains, and
// std/actors/host's `Slot.run`: its record names std's function (id,
// intrinsicArm), so a user `Task` never reaches here.
func (bl *irScalarBuilder) taskCall(t *ast.Call, id analysis.StdFunc) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	if id.Owner == "Slot" {
		return bl.slotRun(t)
	}
	method := id.Name
	fn, known := taskFuncs[method]
	if !known || fn.callback {
		panic("irbuild: taskCall: taskFuncs lists every std/tasks function, and the spawns take the scope arm (scopeSpawn)")
	}
	if namedArgNode(t.Args) != nil || len(t.Args) != fn.args {
		// call sends a call with a named argument to namedIntrinsicCall,
		// which comes back with the positional form, and the checker holds
		// a call to its function's arity.
		panic("irbuild: taskCall reached with a named argument or another arity: Task." + method)
	}
	args := bl.irQualLowerArgs(t)
	if !args.ok {
		return no()
	}
	payload, isTask := taskElem(args.kinds[0])
	if !isTask {
		return no()
	}
	var result kind
	switch method {
	case "await":
		result = payload
	case "cancel":
		result = kindUnit
	case "outcome":
		result = bl.g.preludeInstanceOf(preludeSpecNamed("Outcome"), []kind{payload})
		if !irRetainedValueKind(result) {
			// payload is a task handle's, in irConcHandleKind's domain, and
			// Outcome's payloads take every such value (irRetainedPreludePayload).
			panic("taskCall: Task.outcome over " + payload.nomi() + " answers " + result.nomi() + ", outside the retained domain")
		}
	case "ended_within?":
		// A Bool, which names no task's payload: the type the checker
		// recorded for the call.
		var recorded bool
		if result, recorded = bl.valueKind("Task."+method, t); !recorded {
			return no()
		}
	}
	return bl.concHostEmit(t, "Task."+method, result, args.temps...)
}

// slotRun lowers std/actors/host's `Slot.run(slot, body)`: a slot and a
// zero-parameter function value, answering an `Outcome` of the function's
// result, as `Task.outcome` answers one of a task's.
func (bl *irScalarBuilder) slotRun(t *ast.Call) (ir.Temp, kind, bool, bool) {
	if namedArgNode(t.Args) != nil || len(t.Args) != 2 {
		panic("irbuild: Slot.run is std's own, called with its two operands in order")
	}
	args := bl.irQualLowerArgs(t)
	if !args.ok {
		return ir.NoTemp, kindInvalid, false, false
	}
	fk := args.kinds[1]
	if fk.tag != tagFunc || fk.comp == nil || len(funcParams(fk)) != 0 {
		panic("irbuild: Slot.run's body lowered as " + fk.nomi() + ", and std declares it `() -> T`")
	}
	result := bl.g.preludeInstanceOf(preludeSpecNamed("Outcome"), []kind{funcResult(fk)})
	if !irRetainedValueKind(result) {
		panic("irbuild: Slot.run over " + funcResult(fk).nomi() + " answers " + result.nomi() + ", outside the retained domain")
	}
	return bl.concHostEmit(t, "Slot.run", result, args.temps...)
}

// concHostEmit appends one task crossing and records its Go target.
func (bl *irScalarBuilder) concHostEmit(t *ast.Call, name string, result kind, args ...ir.Temp) (ir.Temp, kind, bool, bool) {
	c := ir.NewHostCall(bl.g.irPos(t.Line, t.Col), bl.f.NewTemp(), irCallSite(t), bl.g.irCalleeSym(name, name), args...)
	bl.b.Append(c)
	bl.side(c.Dst(), irScalarSide{k: result, deferrable: true})
	return c.Dst(), result, false, true
}
