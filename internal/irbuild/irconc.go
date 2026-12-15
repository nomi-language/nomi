package irbuild

// `concurrent { body }` and the `std/tasks` calls inside it.
//
// The block lowers as a function value whose body is the block's statements,
// passed to the `concurrent` host crossing. The body is a separate `ir.Func`,
// so a `try` or `return` in it ends the block, as the checker's boundary says.
// A block that binds a name (`concurrent scope`) gives the function one
// parameter, the name's local at the kind of the `Scope` the checker
// recorded for it; a bare block's function has none. The VM's adapter opens
// an `rt` scope on the caller's runtime frame, runs the body on it, handing a
// parameter the scope's rt.Scope, and exits the scope on every path.
//
// `Task.spawn(scope, body)` takes the block's Scope and a zero-parameter
// function value, and `Task.spawn_all` the Scope, a sequence, a
// one-parameter function and its bound; both lower as a supervisor's spawns
// do (ownerSpawn, ownerSpawnAll). `Task.await`, `Task.outcome`,
// `Task.cancel` and std's own `Task.ended_within?` take one task handle, and
// `Task.await_all` and std's own `Task.first_ended` a list of them. Each is
// a host crossing named `Task.<method>`, and the VM calls the `rt` task
// runtime.

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// concurrent lowers `concurrent { body }` in expression position.
func (bl *irScalarBuilder) concurrent(t *ast.ConcurrentBlock) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	if t.Body == nil {
		panic("irbuild: concurrent: the parser gives every concurrent block a body")
	}
	defer bl.g.enterBlockTypes(t.Body)()
	lead, body := bl.g.irScalarBlock(t.Body)
	at := bl.g.irNodePos(t)
	f := ir.NewFunc(at, "concurrent")
	sh := &irFuncShell{fn: f, params: map[string]ir.Temp{}}
	sh.entry = f.NewBlock(at, "entry")
	// The body's result is the checker's type for the block (valueKind),
	// which every `return` in it answers too.
	result, recorded := bl.valueKind("concurrent", t)
	if !recorded {
		bl.g.dc.note("a `concurrent` block with no type in the checker's records")
		return no()
	}
	var tries []irPendingTry
	child := &irScalarBuilder{g: bl.g, sh: sh, f: f, b: sh.entry, parent: bl,
		returnKind: result, concTries: &tries, tryBoundary: "concurrent"}
	child.root = t
	var params []kind
	if id := t.Scope; id != nil {
		sk, recorded := bl.valueKind("a `concurrent` block's scope", id)
		if !recorded {
			return no()
		}
		param := bl.g.irAddParam(f, ir.NewSymbol(id.Name), sk)
		if !ast.IsDiscardName(id.Name) {
			child.declareLocal(id.Line, id.Col, param, sk)
			child.declareVar(id.Name, param, sk, id.Line, id.Col)
		}
		params = append(params, sk)
	}
	// A `defer` in the body runs when the body's activation ends, at each of
	// its exits, as one in a lambda's body does. The checker holds every task
	// the body spawns to an await in the body, so the body ends after them.
	child.deferOK = true
	child.openDeferScope(t.Body)
	child.openWithScope(true)
	if !child.leading(lead) {
		return no()
	}
	sig := irFuncSig{result: result}
	var k kind
	var ok bool
	// A body ending in a block whose tail leaves: its statements, then its
	// tail here.
	body, restore, unwrapped := child.leavingBlocks(body)
	defer restore()
	if !unwrapped {
		return no()
	}
	child.markStmt(body, ir.StmtStatement)
	switch t := body.(type) {
	case *ast.Return:
		k, ok = child.explicitReturn(t)
	case *ast.If:
		sh.result = f.NewTemp()
		k, ok = child.tailIf(t, sig)
	case *ast.Case:
		sh.result = f.NewTemp()
		k, ok = child.tailCase(t, sig)
	default:
		if bl.g.neverFinishes(body) {
			// An `Iter.loop` with no `break` never answers: the body's
			// result is the block's, which its returns answer.
			_, ok = child.endlessLoop(body)
			k = result
			break
		}
		var answer ir.Temp
		answer, k, _, ok = child.lowerWant(body, result)
		if ok {
			child.b.SetTerm(ir.NewReturn(bl.g.irNodePos(body), answer))
		}
	}
	if ok && k == kindDiverged {
		// A body that is a `return todo` traps and returns nothing.
		k = result
	}
	if !ok {
		return no()
	}
	irHeldOperand(k, "a `concurrent` body's result")
	if !child.settleConcurrentTries(tries, k) {
		return no()
	}
	bl.g.irRequireLint(f, "a `concurrent` body graph")
	fv := ir.NewFuncValue(at, bl.f.NewTemp(), f, child.captures...)
	bl.b.Append(fv)
	bl.side(fv.Dst(), irScalarSide{k: funcKindIn(bl.g, params, k)})
	call := ir.NewHostCall(at, bl.f.NewTemp(), ir.OrdinaryCall, bl.g.irCalleeSym("concurrent", "concurrent"), fv.Dst())
	bl.b.Append(call)
	bl.side(call.Dst(), irScalarSide{k: k, deferrable: true})
	return call.Dst(), k, true, true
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
		panic("irbuild: taskCall: taskFuncs lists every std/tasks function, and the spawns take the owner arm (ownerSpawn)")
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
	handle := args.kinds[0]
	if method == "await_all" || method == "first_ended" {
		if handle.tag != tagList || handle.comp == nil {
			return no()
		}
		handle = handle.comp.parts[0]
	}
	payload, isTask := taskElem(handle)
	if !isTask {
		return no()
	}
	var result kind
	switch method {
	case "await_all":
		result = bl.g.listKind(payload)
		// kindInvalid: lookup — a List over a payload with no interned kind declines.
		if result == kindInvalid {
			panic("irbuild: taskCall: listKind of a payload that already has a task handle is always interned")
		}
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
	case "first_ended", "ended_within?":
		// An index and a Bool, which name no task's payload: the type the
		// checker recorded for the call.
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

// concHostEmit appends one task or channel crossing and records its Go target.
func (bl *irScalarBuilder) concHostEmit(t *ast.Call, name string, result kind, args ...ir.Temp) (ir.Temp, kind, bool, bool) {
	c := ir.NewHostCall(bl.g.irPos(t.Line, t.Col), bl.f.NewTemp(), irCallSite(t), bl.g.irCalleeSym(name, name), args...)
	bl.b.Append(c)
	bl.side(c.Dst(), irScalarSide{k: result, deferrable: true})
	return c.Dst(), result, false, true
}
