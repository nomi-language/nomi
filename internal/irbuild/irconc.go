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
// `Task.spawn(body)` takes a zero-parameter function value;
// `Task.spawn_all` takes a sequence, a one-parameter function and its bound;
// `Task.await`, `Task.outcome` and `Task.cancel` take one task handle and
// `Task.await_all` a list of them. Each is a host crossing named
// `Task.<method>`, spelled with an `rt` target, and the VM calls the
// `rt` task runtime.

import (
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

// taskCall lowers the `std/tasks` calls this producer retains: its record
// names std's function Task.method (intrinsicArm), so a user `Task` never
// reaches here.
func (bl *irScalarBuilder) taskCall(t *ast.Call, method string) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	if method == "spawn_all" {
		return bl.taskSpawnAll(t)
	}
	if method == "run_while_open" {
		return bl.taskRunWhileOpen(t)
	}
	if namedArgNode(t.Args) != nil || len(t.Args) != 1 {
		// call sends a call with a named argument to namedIntrinsicCall,
		// which comes back with the positional form, and every std/tasks
		// function but spawn_all takes one parameter, which the checker
		// holds a call to.
		panic("irbuild: taskCall reached with a named argument or another arity: Task." + method)
	}
	if method == "spawn" {
		// A lambda literal or any other zero-parameter function value.
		args := bl.irQualLowerArgs(t)
		fk := args.kinds[0]
		if !args.ok || fk.tag != tagFunc || fk.comp == nil || len(funcParams(fk)) != 0 {
			return no()
		}
		fn := args.temps[0]
		payload := funcResult(fk)
		handle := bl.g.taskHandleKind(payload)
		return bl.concHostEmit(t, "Task.spawn", handle, fn)
	}
	fn, known := taskFuncs[method]
	if !known || fn.callback {
		panic("irbuild: taskCall: taskFuncs lists every std/tasks function, and spawn, spawn_all and run_while_open are dispatched before this point")
	}
	args := bl.irQualLowerArgs(t)
	if !args.ok {
		return no()
	}
	handle := args.kinds[0]
	if method == "await_all" {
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
	}
	return bl.concHostEmit(t, "Task."+method, result, args.temps[0])
}

// taskSpawnAll lowers `Task.spawn_all(source, f, max_running: n)` over a
// sequence source. Arguments are placed by the call's record and evaluated in
// its order, forcing every one but the last evaluated.
func (bl *irScalarBuilder) taskSpawnAll(t *ast.Call) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	plan, planned := bl.g.callPlan(t, taskFuncs["spawn_all"].args)
	if !planned || len(t.Args) != 3 {
		return no()
	}
	if _, contiguous := contiguousSlots(plan); !contiguous {
		panic("irbuild: taskSpawnAll: all three spawn_all parameters are required, so the slots are always contiguous (reordered named args lowered)")
	}
	temps := make([]ir.Temp, len(t.Args))
	kinds := make([]kind, len(t.Args))
	for _, i := range plan.order {
		a := argExpr(t.Args[i])
		v, k, _, ok := bl.lower(a)
		if !ok {
			return no()
		}
		if want, wider := bl.qualCheckedFuncWant(t, plan.slots[i], k); wider {
			// `count(xs: List<Display>)` over a source of `List<Int>`: the
			// function enters through an adapter of the type the checker
			// instantiated `f` at, as a qualified call's argument does
			// (irQualLowerArgs).
			if adapted, widened := bl.funcWiden(a, v, k, want); widened {
				v, k = adapted, want
			}
		}
		temps[plan.slots[i]], kinds[plan.slots[i]] = v, k
	}
	src, fn := kinds[0], kinds[1]
	if src.tag != tagSeq {
		// A List, Vector, Set, Map, Range or user source is viewed as the
		// sequence rt takes, as Iter's adapters view one.
		view, elem, ok := bl.iterPlainView(argExpr(t.Args[0]), temps[0], src)
		if !ok {
			return no()
		}
		temps[0], src = view, seqKindIn(bl.g, elem)
	}
	if src.tag != tagSeq || src.comp == nil || kinds[2] != kindInt {
		// The source is a lowered Iter or the view just built, and the
		// checker types max_running a PositiveInt, an Int.
		panic("irbuild: Task.spawn_all over " + src.nomi() + " with max_running of kind " + kinds[2].nomi())
	}
	elem := seqElem(src)
	if fn.tag != tagFunc || fn.comp == nil || len(funcParams(fn)) != 1 {
		return no()
	}
	// `Task.spawn_all([1, 2], show)` for `fn show(x: Display)`: an
	// element entering the parameter's existential is the value itself.
	if p := funcParams(fn)[0]; p != elem && !(irHeldKind(p) && bl.g.irErases(p, elem, nil)) {
		return no()
	}
	payload := funcResult(fn)
	handle := bl.g.taskHandleKind(payload)
	result := bl.g.listKind(handle)
	// kindInvalid: lookup — a List over a handle with no interned kind declines.
	if result == kindInvalid {
		panic("irbuild: taskSpawnAll: listKind of a built task handle is always interned")
	}
	return bl.concHostEmit(t, "Task.spawn_all", result, temps...)
}

// taskRunWhileOpen lowers std's internal `Task.run_while_open(closed,
// body)`: a receiver and a zero-parameter function value, answering an
// `Outcome` of the function's result, as `Task.outcome` answers one of a
// task's.
func (bl *irScalarBuilder) taskRunWhileOpen(t *ast.Call) (ir.Temp, kind, bool, bool) {
	if namedArgNode(t.Args) != nil || len(t.Args) != 2 {
		panic("irbuild: Task.run_while_open is std's own, called with its two operands in order")
	}
	args := bl.irQualLowerArgs(t)
	if !args.ok {
		return ir.NoTemp, kindInvalid, false, false
	}
	fk := args.kinds[1]
	if fk.tag != tagFunc || fk.comp == nil || len(funcParams(fk)) != 0 {
		panic("irbuild: Task.run_while_open's body lowered as " + fk.nomi() + ", and std declares it `() -> T`")
	}
	result := bl.g.preludeInstanceOf(preludeSpecNamed("Outcome"), []kind{funcResult(fk)})
	if !irRetainedValueKind(result) {
		panic("irbuild: Task.run_while_open over " + funcResult(fk).nomi() + " answers " + result.nomi() + ", outside the retained domain")
	}
	return bl.concHostEmit(t, "Task.run_while_open", result, args.temps...)
}

// concHostEmit appends one task or channel crossing and records its Go target.
func (bl *irScalarBuilder) concHostEmit(t *ast.Call, name string, result kind, args ...ir.Temp) (ir.Temp, kind, bool, bool) {
	c := ir.NewHostCall(bl.g.irPos(t.Line, t.Col), bl.f.NewTemp(), irCallSite(t), bl.g.irCalleeSym(name, name), args...)
	bl.b.Append(c)
	bl.side(c.Dst(), irScalarSide{k: result, deferrable: true})
	return c.Dst(), result, false, true
}
