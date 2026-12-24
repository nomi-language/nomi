package analysis

import (
	"fmt"
	"maps"
	"slices"

	"github.com/nomi-language/nomi/internal/ast"
)

// TaskNotSettledCode tags Rule 2's error: a handle, a name bound from a
// call whose result is a `Task<T>` or a `List<Task<T>>`, that nothing in
// the block or function that binds it awaits, cancels or returns on every
// path to its end. Args holds the binding's name.
const TaskNotSettledCode = "task-not-settled"

// UnreadBatchCode tags the error at a `Task.map` whose result nothing
// reads (unreadBatch), since a `_ =` binding discards it or it ends a
// lambda whose result is Unit: the walk starts its tasks as its results are
// read, so nothing would run.
const UnreadBatchCode = "unread-batch"

// EscapesBlockCode tags Rule 3's error: a `Task<T>` a
// `concurrent` block owns, or the block's own `ConcurrentScope`, leaves it, or a
// function that captures one does.
// Args holds what leaves, `Task<T>` or `ConcurrentScope`, and for a function then the
// name of the handle or the scope it captures.
const EscapesBlockCode = "escapes-block"

// CheckTaskLifetime enforces Rules 2 and 3 of the task lifetime rules
// (spec §16 *Static guarantees*):
//
//	Rule 2: a handle, a name bound from a call whose result is a
//	`Task<T>` or a `List<Task<T>>`, or a name a tuple pattern binds to one
//	from such a call's result (collectTaskBindings), is settled in the
//	region that binds it, a `concurrent` block's body, a function's or a
//	lambda's, or a test's: awaited or canceled on every path that reaches
//	the region's end, or, in a function or a lambda, returned as its
//	result. A reference settles it only in a settling position
//	(settleWalk); any other use, `Task.inspect(t)`, `u = [t]`, `_ = t`, a
//	call of a function the program declares, does not, and neither does a
//	settle in one branch only or inside a lambda that captures the
//	handle. An unsettled binding is the TaskNotSettledCode error at the
//	binding. `_ = Task.spawn(scope, body)` of a body that returns `Unit`
//	binds no handle (ResolvedCall.Unawaited); one of a body that returns a
//	value is the error, whose message says to await the task or have its
//	body handle its result and return `Unit`. A name bound from a
//	`Task.spawn` of such a body on the program's scope, an app field read
//	(`Config.scope`) or, inside `boot`, `Startup.scope` of its own
//	parameter, written there or bound to a name (`scope =
//	Startup.scope(startup)`), is
//	no handle the region settles either: the scope runs the task to its
//	end, and the task has no result to lose. A scope in any other name or
//	parameter may be a block's, so there the handle is settled as any
//	other.
//
//	Rule 3: a value the block owns, a `Task<T>` it spawned or the `ConcurrentScope`
//	it binds (`concurrent scope`), a function that captures one, or any
//	composite containing one, cannot escape the block. It escapes as the
//	block's tail, as the value of a `return` or a `break` in it, and as
//	a value a call anywhere in the block hands to another task
//	(blockEscapes, handOffs): a value a stream emits, a change or an
//	attempt an actor runs and an attempt's `on_undelivered`, and the value an
//	actor starts with and its `on_stop` and `on_start`, unless the actor
//	is on the block's own scope. Each of
//	these whose syntactic shape produces such a value
//	(a direct `Task.spawn(...)` call, a reference to a Task binding
//	declared inside the block or to the block's scope, a lambda whose body
//	names one of those, a name the block binds to such a function or to a
//	value written with the block's scope in it, or a
//	nested `fn` that names one (bindCarriers), or a tuple, list
//	or struct literal or a variant's construction containing any of the
//	above, eachPart), and each whose recorded type holds a `Task`
//	in a tuple, a list, a struct's field or a variant's payload
//	(heldIn), is the EscapesBlockCode error `"Task<T> cannot escape
//	its enclosing concurrent block"`, or `ConcurrentScope`'s, and for a function
//	``"this function captures `scope`, which cannot escape its enclosing
//	concurrent block"``, or the task's. A capturing function used inside
//	the block, passed to `Iter.each` or to `Task.spawn`, does not leave it.
//	The type of a `ConcurrentScope` says nothing of whose it is, so one leaves only
//	by the names and literals above, never by a value's type.
//	A function that lends its block's scope (`fn group<T>(body: (ConcurrentScope) -> T) -> T`)
//	cannot judge its own block's value, a `T`, so each use of it is judged
//	instead, by the lambda passed and by what `T` is there (checkLent).
//
// Both rules are local to one region: a handle bound in a function is
// settled there, or returned, and a caller that binds the returned handle
// settles it in turn. A handle `_ =` discards from `Task.spawn` of a Unit
// body is not tracked, by the call's record (FileAnalysis.Unawaited):
// nobody need await it. Nor is a name bound from one on the
// program's scope (handleCall).
func CheckTaskLifetime(fa *FileAnalysis, nodes []ast.Node) []TypeError {
	tl := &taskLifetime{fa: fa, lent: map[*Symbol]map[string]bool{}, judged: map[Pos]bool{}, escaped: map[Pos]bool{}}
	for _, node := range nodes {
		tl.walkSubtree(node)
	}
	return tl.errors
}

type taskLifetime struct {
	fa     *FileAnalysis
	errors []TypeError
	// lent memoizes lentBy by the function's own symbol.
	lent map[*Symbol]map[string]bool
	// judged holds each reference checkLent has judged, by its position: a
	// call's callee, judged with the call, is also a name the walk reaches.
	judged map[Pos]bool
	// escaped holds the position of each value reported as leaving a block:
	// a `return` in a nested block leaves the blocks around it too, and is
	// one error.
	escaped map[Pos]bool
}

// walkSubtree checks each region under the top-level node n: n itself
// (a test's body, a `once`'s value), and each function, lambda and
// `concurrent` block body in it, in any position. A region inside another
// is checked on its own, and each block's Rule 3 with it.
func (tl *taskLifetime) walkSubtree(n ast.Node) {
	if _, isFunc := n.(*ast.FuncDef); !isFunc {
		tl.checkRegion(n, false)
	}
	ast.Inspect(n, func(m ast.Node) bool {
		switch x := m.(type) {
		case *ast.FuncDef:
			if x.Body != nil {
				tl.checkRegion(x.Body, true)
			}
		case *ast.Lambda:
			if x.Body != nil {
				tl.checkRegion(x.Body, true)
			}
		case *ast.ConcurrentBlock:
			if x.Body != nil && len(x.Body.Stmts) > 0 {
				tl.checkBlock(x, tl.checkRegion(x.Body, false))
			}
		case *ast.Call:
			tl.checkLent(x.Func, x)
		case *ast.FieldAccess, *ast.Ident:
			tl.checkLent(x, nil)
		}
		return true
	})
}

// checkRegion applies Rule 2 to the bindings region declares outside the
// regions inside it, reporting each one the settle walk does not settle,
// and answers them. result says region is a function's or a lambda's
// body, whose value is the result.
func (tl *taskLifetime) checkRegion(region ast.Node, result bool) []taskBinding {
	taskBindings := tl.collectTaskBindings(region)
	if len(taskBindings) == 0 {
		return nil
	}
	w := tl.settle(region, taskBindings, result)
	for _, tb := range taskBindings {
		if w.settled[tb.at] {
			continue
		}
		tl.errors = append(tl.errors, TypeError{
			Line:    tb.line,
			Col:     tb.col,
			Message: tb.notSettled(w.gaps[tb.sym], w.uses[tb.sym]),
			Code:    TaskNotSettledCode,
			Args:    []string{tb.name},
		})
	}
	return taskBindings
}

// escape is what a value leaving a block carries out of it of what the
// block owns: what, `Task<T>` or `ConcurrentScope`, or "" for nothing. When the value
// carries it in a function that captures it, fn is set, name is the
// handle's or the scope's name, and at is the function value, or the name
// bound to it, that leaves.
type escape struct {
	what string
	name string
	fn   bool
	at   ast.Node
}

// checkBlock applies Rule 3 to one ConcurrentBlock, whose body binds
// taskBindings: each value that leaves it is checked for a shape, or a
// type, that carries a value the block owns.
func (tl *taskLifetime) checkBlock(cb *ast.ConcurrentBlock, taskBindings []taskBinding) {
	var scope *Symbol
	name := ""
	if id := cb.Scope; id != nil {
		scope = tl.fa.Definitions[Pos{Line: id.Line, Col: id.Col}]
		name = id.Name
	}
	tl.checkLeaving(cb.Body, scope, name, taskBindings, "cannot escape its enclosing concurrent block")
}

// checkLeaving applies Rule 3 to body, which owns taskBindings and scope,
// the scope called name (nil for none): a block's body, or the body of a
// lambda that is lent a scope (checkLent). refusal ends the message. It
// reports whether it found an escape.
func (tl *taskLifetime) checkLeaving(body *ast.Block, scope *Symbol, name string, taskBindings []taskBinding, refusal string) bool {
	owned := map[*Symbol]escape{}
	for _, tb := range taskBindings {
		if tb.sym != nil {
			owned[tb.sym] = escape{what: "Task<T>", name: tb.name}
		}
	}
	if scope != nil {
		owned[scope] = escape{what: "ConcurrentScope", name: name}
	}
	found := false
	tl.bindCarriers(body, owned)
	tl.blockEscapes(body, scope, func(leaving ast.Node) {
		esc := tl.escapee(leaving, owned)
		if esc.what == "" {
			esc.what = heldIn(tl.fa.ExprTypes[leaving], false)
		}
		if esc.what == "" {
			return
		}
		found = true
		at := leaving
		if esc.fn {
			at = esc.at
		}
		line, col := ast.Position(at)
		if tl.escaped[Pos{Line: line, Col: col}] {
			return
		}
		tl.escaped[Pos{Line: line, Col: col}] = true
		e := TypeError{
			Line:    line,
			Col:     col,
			Message: esc.what + " " + refusal,
			Code:    EscapesBlockCode,
			Args:    []string{esc.what},
		}
		if esc.fn {
			e.Args = append(e.Args, esc.name)
			if esc.what == "ConcurrentScope" {
				e.Message = fmt.Sprintf("this function captures `%s`, which %s", esc.name, refusal)
				e.Hints = []string{fmt.Sprintf("a task started on `%s` after the block has ended is canceled; start the work inside the block, or take a `ConcurrentScope` that outlives it", esc.name)}
			} else {
				e.Message = fmt.Sprintf("this function captures the task `%s`, which %s", esc.name, refusal)
				e.Hints = []string{fmt.Sprintf("await `%s` inside the block and capture its result", esc.name)}
			}
		}
		tl.errors = append(tl.errors, e)
	})
	return found
}

// checkLent applies Rule 3 where a function lends a scope: one that takes a
// function of a `ConcurrentScope` and answers what it answers, as `fn group<T>(body:
// (ConcurrentScope) -> T) -> T` does, whose block's value is a `T` that its own body
// cannot judge. fn names such a function, called by call or, for a nil
// call, used as a value, and the type arguments the checker
// instantiated it at (CallTypeArgs) say what `T` is here: one that holds a
// `Task<T>` carries it out of the block. A lambda written as
// the argument is checked as a block's body is, so that the error names
// what leaves, and a function that captures the scope is found too, as is the scope
// itself.
func (tl *taskLifetime) checkLent(fn ast.Node, call *ast.Call) {
	pos, named := calleeKey(fn)
	if !named || tl.judged[pos] {
		return
	}
	ref := tl.fa.References[pos]
	if ref == nil || ref.CallType == nil {
		return
	}
	tl.judged[pos] = true
	lent := tl.lentBy(fn, ref)
	if len(lent) == 0 {
		return
	}
	refusal := fmt.Sprintf("cannot leave the function that `%s` gives its scope to", calleeText(fn))
	found := false
	if call != nil {
		for _, arg := range call.Args {
			if named, ok := arg.(*ast.NamedArg); ok {
				arg = named.Value
			}
			if lambda, ok := arg.(*ast.Lambda); ok && lambda.Body != nil && len(lambda.Body.Stmts) > 0 {
				found = tl.checkLentLambda(lambda, refusal) || found
			}
		}
	}
	if found {
		return
	}
	args := CallTypeArgs(ref)
	for _, param := range slices.Sorted(maps.Keys(lent)) {
		if what := heldIn(args[param], true); what != "" {
			tl.errors = append(tl.errors, TypeError{
				Line:    pos.Line,
				Col:     pos.Col,
				Message: fmt.Sprintf("%s %s: `%s` is `%s` here", what, refusal, param, args[param]),
				Hints:   []string{"await the task inside that function and return its result"},
				Code:    EscapesBlockCode,
				Args:    []string{what},
			})
			return
		}
	}
}

// lentBy is lentTypeParams of the declared signature of the function fn
// names, whose reference is ref.
func (tl *taskLifetime) lentBy(fn ast.Node, ref *Symbol) map[string]bool {
	base := resolvedSymbol(ref)
	if lent, ok := tl.lent[base]; ok {
		return lent
	}
	decl := calleeDeclFuncType(ref)
	if method := interfaceMethodBase(ref); method != nil {
		decl = interfaceMethodFuncType(tl.fa.calledInterface(fn, method), method.Name)
	}
	var lent map[string]bool
	if decl != nil {
		lent = lentTypeParams(decl)
	}
	tl.lent[base] = lent
	return lent
}

// checkLentLambda checks the body of lambda, an argument of a call that
// lends a scope, when one of its parameters is a `ConcurrentScope`, and reports
// whether something leaves it.
func (tl *taskLifetime) checkLentLambda(lambda *ast.Lambda, refusal string) bool {
	ft, ok := resolveTypeVar(tl.fa.ExprTypes[lambda]).(*FuncType)
	if !ok {
		return false
	}
	for i, p := range lambda.Params {
		if i < len(ft.Params) && isStdType(resolveTypeVar(ft.Params[i]), stdTaskScopeType) {
			scope := tl.fa.Definitions[Pos{Line: p.Line, Col: p.Col}]
			return tl.checkLeaving(lambda.Body, scope, p.Name, tl.collectTaskBindings(lambda.Body), refusal)
		}
	}
	return false
}

// lentTypeParams is the type parameters of the signature ft that carry what
// a function given a `ConcurrentScope` answers: `T` of `body: (ConcurrentScope) -> T`, wherever
// that function type stands in a parameter, a struct's field and a
// variant's payload included.
func lentTypeParams(ft *FuncType) map[string]bool {
	out := map[string]bool{}
	seen := map[[2]string]bool{}
	var visit func(t Type) bool
	fields := func(origin, name string, defs []*TypeParam_, args []Type, parts []Type) {
		key := [2]string{origin, name}
		if seen[key] {
			return
		}
		seen[key] = true
		subs := map[*TypeParam_]Type{}
		for i, p := range defs {
			if i < len(args) {
				subs[p] = args[i]
			}
		}
		for _, part := range parts {
			walkType(Substitute(part, subs), visit)
		}
		delete(seen, key)
	}
	visit = func(t Type) bool {
		switch tt := t.(type) {
		case *FuncType:
			if slices.ContainsFunc(tt.Params, func(p Type) bool { return isStdType(resolveTypeVar(p), stdTaskScopeType) }) {
				walkType(tt.Return, func(r Type) bool {
					if p, ok := r.(*TypeParam_); ok {
						out[p.Name_] = true
					}
					return true
				})
			}
		case *StructType:
			fields(tt.Origin, tt.Name, tt.TypeParamDefs, tt.TypeArgs, structParts(tt))
		case *EnumType:
			fields(tt.Origin, tt.Name, tt.TypeParamDefs, tt.TypeArgs, enumParts(tt))
		case *DistinctType:
			fields(tt.Origin, tt.Name, tt.TypeParamDefs, tt.TypeArgs, []Type{tt.Inner})
		}
		return true
	}
	for _, p := range ft.Params {
		walkType(p, visit)
	}
	return out
}

// structParts is the types of st's fields, as declared.
func structParts(st *StructType) []Type {
	var parts []Type
	for _, f := range st.Fields {
		parts = append(parts, f.Type)
	}
	return parts
}

// enumParts is the types et's variants carry, as declared.
func enumParts(et *EnumType) []Type {
	var parts []Type
	for _, v := range et.Variants {
		parts = append(parts, v.DataType)
		for _, f := range v.Fields {
			parts = append(parts, f.Type)
		}
	}
	return parts
}

// bindCarriers adds to owned each name the block whose body is
// body binds to a value that carries what owned holds: a binding
// whose value is a function (by its recorded type) that escapee finds a
// capture in, a nested `fn` whose body names what owned holds, and a
// binding whose value is the block's scope or is written with it in it
// (`kept = Some(scope)`). Such a
// name carries what its value does. Bindings are immutable and the
// walk is in source order, so a function that names an earlier one
// captures what that one does. A nested ConcurrentBlock, Lambda or FuncDef
// binds its own names (collectTaskBindings' region). A handle in a
// tuple, a list or a struct is not followed, since heldIn finds it by the
// value's type.
func (tl *taskLifetime) bindCarriers(body *ast.Block, owned map[*Symbol]escape) {
	ast.Inspect(body, func(n ast.Node) bool {
		switch node := n.(type) {
		case *ast.ConcurrentBlock, *ast.Lambda:
			return false
		case *ast.FuncDef:
			if node.Body != nil {
				if esc := tl.captures(node.Body, owned); esc.fn {
					if sym := tl.fa.Definitions[Pos{Line: node.Line, Col: node.Col}]; sym != nil {
						owned[sym] = esc
					}
				}
			}
			return false
		case *ast.Binding:
			_, isFunc := resolveTypeVar(tl.fa.ExprTypes[node.Value]).(*FuncType)
			if esc := tl.escapee(node.Value, owned); isFunc && esc.fn || !esc.fn && esc.what == "ConcurrentScope" {
				if sym := tl.fa.Definitions[Pos{Line: node.Line, Col: node.Col}]; sym != nil {
					owned[sym] = esc
				}
			}
		}
		return true
	})
}

// captures is the first thing owned holds that a function's body names,
// in it or in a function written inside it, by the symbol the checker
// resolved each name to, as an escape of a function (fn set); the zero
// escape when it names none.
func (tl *taskLifetime) captures(body ast.Node, owned map[*Symbol]escape) escape {
	var esc escape
	ast.Inspect(body, func(n ast.Node) bool {
		if esc.fn {
			return false
		}
		if id, ok := n.(*ast.Ident); ok {
			if o, ok := owned[resolvedSymbol(tl.fa.References[Pos{Line: id.Line, Col: id.Col}])]; ok {
				esc = escape{what: o.what, name: o.name, fn: true}
			}
		}
		return true
	})
	return esc
}

// blockEscapes calls leave with each value that leaves the block whose body
// is body: its tail, the value of each `return` and `break` in it that
// leaves it (one in a lambda leaves that one, and one in a nested block
// leaves both), and each argument of each call in it that hands a value to another task (handedOff), nested blocks
// and lambdas included, since what they hand over leaves too. scope is the
// symbol of the block's scope, or nil. Nested FuncDefs are scopes of their own
// and are skipped.
func (tl *taskLifetime) blockEscapes(body *ast.Block, scope *Symbol, leave func(ast.Node)) {
	leave(unwrapExprStmt(body.Stmts[len(body.Stmts)-1]))
	var walk func(n ast.Node, own bool)
	walk = func(n ast.Node, own bool) {
		switch v := n.(type) {
		case *ast.FuncDef:
			return
		case *ast.Lambda:
			own = false
		case *ast.Return:
			if own && v.Value != nil {
				leave(v.Value)
			}
		case *ast.Break:
			if own && v.Value != nil {
				leave(v.Value)
			}
		case *ast.Call:
			for _, arg := range tl.handedOff(v, scope) {
				leave(arg)
			}
		}
		ast.Children(n, func(c ast.Node) { walk(c, own) })
	}
	walk(body, true)
}

// handOff is a std function that hands values to another task, which may
// outlive the block that calls it. leaves names the parameters whose
// arguments leave. scope, when set, names the parameter that takes the
// scope the call starts a task on: when that argument is the block's own, the task ends with the block and nothing leaves it.
type handOff struct {
	fn     StdFunc
	leaves []string
	scope  string
}

// handOffs are the arguments that run on another task or outlive the
// caller there: a value a stream's producer emits to its reader; the
// function of a call or a change, which an actor runs on its task, and
// again after later changes while it answers `Wait`; the `on_undelivered` of
// `Actor.get_and_update` and `Actor.wait`, which turns an answer nobody read into a change
// the actor runs; and the state an actor starts with, which lives as long
// as its scope, and the functions it runs as it starts and ends.
var handOffs = []handOff{
	{fn: StdFunc{Module: "std/actors", Owner: "Actor", Name: "new"}, leaves: []string{"initial_state", "on_stop", "on_start"}, scope: "scope"},
	{fn: StdFunc{Module: "std/actors", Owner: "Actor", Name: "send"}, leaves: []string{"change"}},
	{fn: StdFunc{Module: "std/actors", Owner: "Actor", Name: "send_or_drop"}, leaves: []string{"change"}},
	{fn: StdFunc{Module: "std/actors", Owner: "Actor", Name: "send_after"}, leaves: []string{"change"}},
	{fn: StdFunc{Module: "std/actors", Owner: "Actor", Name: "get"}, leaves: []string{"read"}},
	{fn: StdFunc{Module: "std/actors", Owner: "Actor", Name: "update"}, leaves: []string{"change"}},
	{fn: StdFunc{Module: "std/actors", Owner: "Actor", Name: "get_and_update"}, leaves: []string{"change", "on_undelivered"}},
	{fn: StdFunc{Module: "std/actors", Owner: "Actor", Name: "wait"}, leaves: []string{"change", "on_undelivered"}},
	{fn: StdFunc{Module: "std/streams", Owner: "Emitter", Name: "emit"}, leaves: []string{"value"}},
}

// handedOff is the arguments call hands to another task, when it is a call
// of a hand-off, by the declaration the checker resolved its callee to and
// the parameters the checker placed its arguments in (FileAnalysis.Calls).
// It is none when the hand-off's scope argument is scope, the block's own.
func (tl *taskLifetime) handedOff(call *ast.Call, scope *Symbol) []ast.Node {
	sym := tl.calleeSymbol(call.Func)
	if sym == nil || sym.Kind != SymbolFunction {
		return nil
	}
	id := tl.fa.StdFuncOf(sym.Node)
	i := slices.IndexFunc(handOffs, func(h handOff) bool { return h.fn == id })
	decl, ok := sym.Node.(*ast.FuncDef)
	rc := tl.fa.Calls[call]
	if i < 0 || !ok || rc == nil {
		return nil
	}
	h := handOffs[i]
	argOf := func(param string) ast.Node {
		slot := slices.IndexFunc(decl.Params, func(p ast.Param) bool { return p.Name == param })
		if slot < 0 || slot >= len(rc.Slots) || rc.Slots[slot].Fill != SlotArg || rc.Slots[slot].Arg >= len(call.Args) {
			return nil
		}
		arg := call.Args[rc.Slots[slot].Arg]
		if named, ok := arg.(*ast.NamedArg); ok {
			return named.Value
		}
		return arg
	}
	if h.scope != "" && scope != nil {
		if ref, ok := argOf(h.scope).(*ast.Ident); ok && resolvedSymbol(tl.fa.References[Pos{Line: ref.Line, Col: ref.Col}]) == scope {
			return nil
		}
	}
	var out []ast.Node
	for _, param := range h.leaves {
		if arg := argOf(param); arg != nil {
			out = append(out, arg)
		}
	}
	return out
}

// taskBinding records one handle a region binds: the statement that binds
// it (a Binding, or a PatternBinding of a tuple), the node that names it
// (the Binding, or the IdentPattern or WildcardPattern in the tuple), its
// name, the symbol the checker defined for it, whether it holds a list of
// handles, the callee of the call it is bound from, for the message, and
// whether that callee is std's `Task.spawn`.
type taskBinding struct {
	stmt  ast.Node
	at    ast.Node
	name  string
	sym   *Symbol
	many  bool
	from  string
	spawn bool
	line  int
	col   int
}

// notSettled is Rule 2's message for tb. It names a path that leaves the
// handle unsettled when the walk found one (gap), and otherwise the first
// use the region makes of it when there is one. A handle discarded where
// it is spawned (`_ = Task.spawn(scope, body)` of a body that returns a
// value) is pointed to awaiting it or to a body that returns `Unit`.
func (tb taskBinding) notSettled(gap settleGap, use handleUse) string {
	if tb.name == "_" && tb.spawn && !tb.many {
		return "`_ =` discards a task whose body returns a value nobody reads; await the task, or have its body handle its result and return `Unit`"
	}
	if tb.name == "_" {
		discard := "`_ =`"
		if _, inTuple := tb.at.(*ast.WildcardPattern); inTuple {
			discard = "`_`"
		}
		what, it := fmt.Sprintf("a task from `%s` is awaited or canceled, and %s discards its handle", tb.from, discard), "it"
		if tb.many {
			what, it = fmt.Sprintf("tasks from `%s` are awaited or canceled, and %s discards their handles", tb.from, discard), "them"
		}
		return what + "; await " + it + ", or start a task nobody awaits with `_ = Task.spawn(scope, body)`, whose body returns `Unit`"
	}
	noun, verb, it := "Task", "is", "it"
	if tb.many {
		noun, verb, it = "Tasks", "are", "them"
	}
	fix := fmt.Sprintf("; pass %s to `Task.await`, `Task.outcome` or `Task.cancel`", it)
	if tb.many {
		fix = "; pass them to `Iter.map(Task.await)`, or each to `Task.await`, `Task.outcome` or `Task.cancel`"
	}
	switch {
	case gap.path != "":
		return fmt.Sprintf("%s bound to '%s' %s not awaited or canceled on every path: %s leaves %s neither awaited nor canceled%s on that path too",
			noun, tb.name, verb, gap.path, it, fix)
	case gap.line > 0:
		return fmt.Sprintf("%s bound to '%s' %s never awaited or canceled: line %d awaits or cancels %s only %s%s",
			noun, tb.name, verb, gap.line, it, gap.inside, fix)
	}
	msg := fmt.Sprintf("%s bound to '%s' %s never awaited or canceled", noun, tb.name, verb)
	if use.line > 0 {
		var did string
		switch {
		case use.callee != "":
			did = fmt.Sprintf("passes %s to `%s`", it, use.callee)
		case use.binding == "_":
			did = fmt.Sprintf("discards %s with `_ =`", it)
		case use.binding != "":
			did = fmt.Sprintf("copies %s to `%s`", it, use.binding)
		default:
			did = "reads " + it
		}
		msg += fmt.Sprintf(": line %d %s, which neither awaits nor cancels %s", use.line, did, it)
	}
	return msg + fix
}

// collectTaskBindings collects the handles a region binds, anywhere in it:
// in nested blocks, if and case branches, and a block on a binding's
// right-hand side. A handle is a name bound from a call, written plain, as
// a pipe's last stage or under `try` (handleCall), whose recorded result is
// a `Task<T>` or a `List<Task<T>>` (handleType), and each name or `_` a
// tuple pattern binds to one of those in such a call's result. Another
// pattern (`Id(n) = ...`, `{task:} = ...`) is not tracked. `_ =
// Task.spawn(scope, body)` of a Unit body binds no handle
// (FileAnalysis.Unawaited), and neither does a name bound from one on
// the program's scope (handleCall).
//
// A nested ConcurrentBlock's, Lambda's or FuncDef's bindings are their own
// region's (walkSubtree), so the walk does not enter them.
func (tl *taskLifetime) collectTaskBindings(region ast.Node) []taskBinding {
	var bindings []taskBinding
	// bind adds the handles pattern binds from a value of type t, which
	// stmt binds from call.
	var bind func(stmt, pattern ast.Node, t Type, call *ast.Call)
	bind = func(stmt, pattern ast.Node, t Type, call *ast.Call) {
		tb := taskBinding{stmt: stmt, at: pattern, from: calleeText(call.Func)}
		if rc := tl.fa.Calls[call]; rc != nil {
			tb.spawn = rc.Callee.Std == StdTaskSpawn
		}
		switch p := pattern.(type) {
		case *ast.Binding:
			tb.name, tb.line, tb.col = p.Name, p.Line, p.Col
		case *ast.IdentPattern:
			tb.name, tb.line, tb.col = p.Name, p.Line, p.Col
		case *ast.WildcardPattern:
			tb.name, tb.line, tb.col = "_", p.Line, p.Col
		case *ast.TuplePattern:
			if tuple, ok := resolveTypeVar(t).(*TupleType); ok && len(tuple.Elems) == len(p.Patterns) {
				for i, elem := range p.Patterns {
					bind(stmt, elem, tuple.Elems[i], call)
				}
			}
			return
		default:
			return
		}
		handle, many := handleType(t)
		if !handle {
			return
		}
		tb.many = many
		tb.sym = tl.fa.Definitions[Pos{Line: tb.line, Col: tb.col}]
		bindings = append(bindings, tb)
	}
	ast.Inspect(region, func(n ast.Node) bool {
		if n == region {
			return true
		}
		switch node := n.(type) {
		case *ast.ConcurrentBlock, *ast.Lambda, *ast.FuncDef:
			return false
		case *ast.Binding:
			if call := tl.handleCall(node.Value); call != nil {
				bind(node, node, tl.fa.ExprTypes[node.Value], call)
			}
		case *ast.PatternBinding:
			if call := tl.handleCall(node.Value); call != nil {
				bind(node, node.Pattern, tl.fa.ExprTypes[node.Value], call)
			}
		}
		return true
	})
	return bindings
}

// handleCall is the call a binding's value is (writtenCall) when it may
// give a handle its caller settles: any but a `Task.spawn` whose handle
// `_ =` discards (FileAnalysis.Unawaited), and any but a `Task.spawn` of a
// Unit body on the program's scope (programScope), which runs the task to
// its end, and the task has no result to lose. It is nil for any other
// value.
func (tl *taskLifetime) handleCall(value ast.Node) *ast.Call {
	call, head := writtenCall(value)
	if call == nil || tl.fa.Unawaited(call) {
		return nil
	}
	if rc := tl.fa.Calls[call]; spawnsUnitBody(tl.fa, call, rc) {
		scope := head
		if slot := rc.Slots[0]; slot.Fill == SlotArg && slot.Arg < len(call.Args) {
			scope = call.Args[slot.Arg]
		}
		if scope != nil && tl.programScope(ungroupExpr(argValue(scope))) {
			return nil
		}
	}
	return call
}

// programScope reports whether scope, an expression of type `ConcurrentScope`, is
// the program's own by where it is read from: an app field
// (FileAnalysis.AppReads), since `boot` has no other scope to store there,
// or `Startup.scope` of an entry boot's parameter (bootScope), or a name
// that boot binds to it.
func (tl *taskLifetime) programScope(scope ast.Node) bool {
	if _, field := tl.fa.AppReads[scope]; field {
		return true
	}
	if b, ok := tl.namedSymbol(scope).Node.(*ast.Binding); ok {
		scope = b.Value
	}
	return tl.bootScope(scope)
}

// StdStartupScope is std/startup's `Startup.scope`, the program's scope.
var StdStartupScope = StdFunc{Module: "std/startup", Owner: "Startup", Name: "scope"}

// bootScope reports whether value is `Startup.scope(startup)`, or a pipe
// that ends in it, over an entry boot's own parameter.
func (tl *taskLifetime) bootScope(value ast.Node) bool {
	call, head := writtenCall(value)
	if call == nil {
		return false
	}
	rc := tl.fa.Calls[call]
	if rc == nil || rc.Callee.Std != StdStartupScope || len(rc.Slots) != 1 {
		return false
	}
	startup := head
	if slot := rc.Slots[0]; slot.Fill == SlotArg && slot.Arg < len(call.Args) {
		startup = argValue(call.Args[slot.Arg])
	}
	if startup == nil {
		return false
	}
	fd, ok := paramOwner(tl.namedSymbol(ungroupExpr(startup))).(*ast.FuncDef)
	return ok && tl.fa.Program().BootFunctions[fd]
}

// namedSymbol is the symbol n names when it is a name, and otherwise the
// zero Symbol.
func (tl *taskLifetime) namedSymbol(n ast.Node) *Symbol {
	if id, ok := n.(*ast.Ident); ok {
		if sym := resolvedSymbol(tl.fa.References[Pos{Line: id.Line, Col: id.Col}]); sym != nil {
			return sym
		}
	}
	return &Symbol{}
}

// writtenCall is the call a binding's value is, written plain, in
// parentheses, as a pipe's last stage, or under a `try` in any of those
// forms, and for a pipe's last stage the pipe's head. Both are nil for any
// other value.
func writtenCall(value ast.Node) (call *ast.Call, head ast.Node) {
	for {
		switch v := ungroupExpr(value).(type) {
		case *ast.TryOp:
			if v.Expr == nil {
				return nil, nil
			}
			value = v.Expr
			continue
		case *ast.Binary:
			if v.Op != "|>" {
				return nil, nil
			}
			if try, ok := v.Right.(*ast.TryOp); ok && try.Expr == nil {
				value = v.Left
			} else {
				value, head = v.Right, v.Left
			}
			continue
		case *ast.Call:
			return v, head
		}
		return nil, nil
	}
}

// handleType reports whether t, a binding's recorded type, is a handle,
// `Task<T>`, and whether it is a list of them, `List<Task<T>>`.
func handleType(t Type) (handle, many bool) {
	t = resolveTypeVar(t)
	if list, ok := t.(*ListType); ok {
		return isStdType(resolveTypeVar(list.Elem), stdTaskType), true
	}
	return isStdType(t, stdTaskType), false
}

// StdTaskSpawn is std's `Task.spawn`, whose handle a `_ =` binding may
// discard when its body returns `Unit` (ResolvedCall.Unawaited).
var StdTaskSpawn = StdFunc{Module: "std/tasks", Owner: "Task", Name: "spawn"}

// StdTaskMap is std's `Task.map`, whose result a `_ =` binding
// may not discard (unreadBatch).
var StdTaskMap = StdFunc{Module: "std/tasks", Owner: "Task", Name: "map"}

// discardedBy is what drops a call's value (checker.discarded).
type discardedBy int

const (
	notDiscarded discardedBy = iota
	// discardedByBinding is a `_ =` binding whose value the call is.
	discardedByBinding
	// discardedByCallback is a lambda checked as a callback whose result is
	// Unit, whose body ends in the call.
	discardedByCallback
)

// noteDiscarded records the call value is (writtenCall), if it is one, as
// dropped by by.
func (c *checker) noteDiscarded(value ast.Node, by discardedBy) {
	call, _ := writtenCall(value)
	if call == nil {
		return
	}
	if c.discarded == nil {
		c.discarded = map[*ast.Call]discardedBy{}
	}
	c.discarded[call] = by
}

// unreadBatch is the UnreadBatchCode error at call, a `Task.map`
// whose result by drops, or nil for any other call.
func unreadBatch(call *ast.Call, rc *ResolvedCall, by discardedBy) *TypeError {
	if rc == nil || rc.Callee.Std != StdTaskMap {
		return nil
	}
	reader := "`_ =` reads none"
	if by == discardedByCallback {
		reader = "a function whose result is Unit reads none"
	}
	e := errAt(call.Func, "`Task.map` starts its tasks as its results are read, and "+reader+"; end the pipe with `Iter.run()`")
	e.Code = UnreadBatchCode
	return &e
}

// spawnsUnitBody reports whether call, whose record is rc, is std's
// `Task.spawn` of a body whose recorded type returns `Unit`. The body is
// the call's second parameter, a written argument whether the call is
// plain or a pipe's stage.
func spawnsUnitBody(fa *FileAnalysis, call *ast.Call, rc *ResolvedCall) bool {
	if rc == nil || rc.Callee.Std != StdTaskSpawn || len(rc.Slots) != 2 {
		return false
	}
	slot := rc.Slots[1]
	if slot.Fill != SlotArg || slot.Arg >= len(call.Args) {
		return false
	}
	body, ok := resolveTypeVar(fa.ExprTypes[argValue(call.Args[slot.Arg])]).(*FuncType)
	return ok && TypesEqual(resolveTypeVar(body.Return), TypeUnit)
}

// settleWalk is Rule 2's one pass over a region. Each
// part of the region answers what it settles on every path through it
// that reaches its end (settledSet), and a handle is settled when the
// block that declares it settles it on every such path.
//
// A reference settles what it names in a settling position, which is any
// part of:
//
//   - an argument of a call of a settling function (isTaskSettleSymbol):
//     `Task.await(t)`, `Task.outcome(t)`;
//   - an argument of a call where another argument is a settling function,
//     or a lambda that settles its own parameter:
//     `Iter.each(handles, Task.cancel)`,
//     `Iter.each(handles, fn t -> _ = Task.outcome(t))`;
//   - the left of a `|>` whose stage is either of those calls, names a
//     settling function, or is a lambda that settles its own parameter:
//     `handles |> Iter.map(Task.outcome)`;
//   - in a function's or a lambda's body, the body's value, or a part of it
//     (eachPart, through no struct): `t`, `(a, b)`, `[a, b]`, each branch of
//     an `if` at the tail. It hands the handle to the caller, which settles
//     what it binds from the call in turn. A `return` needs no such
//     position, since every path through one leaves the body.
//
// Paths are the ones the operand table gives (ast.EvaluatedOperands): what
// a node always evaluates settles what it settles, in order; an `if`
// settles what both branches settle, and a missing `else` settles
// nothing; a `case` settles what every arm settles; anything evaluated
// only sometimes or later (a lambda's body, the right of `and`, a
// `subtests` body) settles nothing outside it. A branch that always
// leaves its block (FileAnalysis.leaves: a `return`, `break` or
// `continue`, an `unreachable`, a call that never returns) asks nothing,
// and neither does the path a `try` takes out: every exit from a
// `concurrent` block but its end cancels the tasks still running in it
// (spec §16 *Errors and cancellation*), and a function that returns early
// returns into the block that owns its tasks, which awaits or cancels them
// at its end. A lambda settles its parameter when
// its body settles it on every path, by the same rules. A nested
// concurrent block runs once in place, so it settles what its body
// settles. Nested FuncDefs are scopes of their own and are skipped.
type settleWalk struct {
	fa *FileAnalysis
	// handles holds the tracked handles' symbols, and declared maps each
	// statement that binds tracked handles to them, for the block that
	// declares them.
	handles  map[*Symbol]bool
	declared map[ast.Node][]taskBinding
	// settled holds each tracked handle, by its taskBinding's at, that the
	// block that declares it settles on every path.
	settled map[ast.Node]bool
	// result holds each reference that is a part of a function's or a
	// lambda's result, which settles what it names.
	result map[*ast.Ident]bool
	// settlesParam holds each Lambda that settles its own parameter.
	settlesParam map[ast.Node]bool
	// uses holds, per symbol, its earliest reference outside a settling
	// position, for the message.
	uses map[*Symbol]handleUse
	// gaps holds, per handle, the first part of the block the walk found
	// that settles it on some paths but not on all, for the message.
	gaps map[*Symbol]settleGap
}

// settledSet is what a part of a block settles on every path through it
// that reaches its end: the symbols of the handles, and each Lambda whose
// own parameter it settles.
type settledSet map[any]bool

// with adds what t settles to s and answers the result, which may be s.
func (s settledSet) with(t settledSet) settledSet {
	if len(t) == 0 {
		return s
	}
	if s == nil {
		s = settledSet{}
	}
	for k := range t {
		s[k] = true
	}
	return s
}

// settleGap is a part of the block that settles a handle on some paths and
// not on others: path names the branch that does not, or line and inside
// say where a settle stands that may not run.
type settleGap struct {
	path   string
	line   int
	inside string
}

// handleUse is one reference that does not settle what it names: where it
// is and what holds it, the call it is an argument of or the binding it is
// the value of.
type handleUse struct {
	line, col int
	callee    string
	binding   string
}

// settle runs the settle walk over a region, whose value is a function's
// or a lambda's result when result is set.
func (tl *taskLifetime) settle(region ast.Node, bindings []taskBinding, result bool) *settleWalk {
	w := &settleWalk{
		fa:           tl.fa,
		handles:      make(map[*Symbol]bool),
		declared:     make(map[ast.Node][]taskBinding),
		settled:      make(map[ast.Node]bool),
		result:       make(map[*ast.Ident]bool),
		settlesParam: make(map[ast.Node]bool),
		uses:         make(map[*Symbol]handleUse),
		gaps:         make(map[*Symbol]settleGap),
	}
	for _, tb := range bindings {
		w.declared[tb.stmt] = append(w.declared[tb.stmt], tb)
		if tb.sym != nil {
			w.handles[tb.sym] = true
		}
	}
	if result {
		tl.eachPart(region, false, func(part ast.Node) bool {
			if id, ok := part.(*ast.Ident); ok {
				w.result[id] = true
			}
			return true
		})
	}
	w.walk(region, false, handleUse{})
	return w
}

// walk visits n once and answers what it settles on every path through
// it. settling says n is in a settling position, use is what holds n for
// a use's message.
func (w *settleWalk) walk(n ast.Node, settling bool, use handleUse) settledSet {
	if ast.IsNilNode(n) {
		return nil
	}
	switch node := n.(type) {
	case *ast.FuncDef:
		return nil
	case *ast.Ident:
		sym := w.fa.References[Pos{Line: node.Line, Col: node.Col}]
		if sym == nil {
			return nil
		}
		if settling || w.result[node] {
			s := settledSet{sym: true}
			if lam, ok := paramOwner(sym).(*ast.Lambda); ok {
				s[lam] = true
			}
			return s
		}
		if prev, ok := w.uses[sym]; !ok || node.Line < prev.line || node.Line == prev.line && node.Col < prev.col {
			use.line, use.col = node.Line, node.Col
			w.uses[sym] = use
		}
		return nil
	case *ast.FieldAccess:
		// A field's name is not a reference to a binding.
		return w.walk(node.Object, settling, use)
	case *ast.Binding:
		return w.walk(node.Value, settling, handleUse{binding: node.Name})
	case *ast.Lambda:
		body := w.walk(node.Body, settling, handleUse{})
		w.settlesParam[node] = body[node]
		w.onlySometimes(body, node.Line, "inside a lambda, which may never run")
		return nil
	case *ast.Call:
		_, s := w.walkCall(node, settling, use)
		return s
	case *ast.ConcurrentBlock:
		return w.walk(node.Body, settling, use)
	case *ast.Block:
		var s settledSet
		for _, stmt := range node.Stmts {
			s = s.with(w.walk(stmt, settling, use))
		}
		w.closeScope(node, s)
		return s
	case *ast.If:
		s := w.walk(node.Cond, settling, use)
		w.walk(node.CondPattern, settling, use)
		then := w.walk(node.Then, settling, use)
		els := w.walk(node.Else, settling, use)
		elsePath := fmt.Sprintf("the `else` of the `if` at line %d", node.Line)
		if node.Else == nil {
			elsePath = fmt.Sprintf("the missing `else` of the `if` at line %d", node.Line)
		}
		return s.with(w.join([]settleBranch{
			{then, fmt.Sprintf("the `then` branch of the `if` at line %d", node.Line), w.leaves(node.Then)},
			{els, elsePath, node.Else != nil && w.leaves(node.Else)},
		}))
	case *ast.Case:
		s := w.walk(node.Value, settling, use)
		arms := make([]settleBranch, len(node.Branches))
		for i, br := range node.Branches {
			w.onlySometimes(w.walk(br.Pattern, settling, use), br.Line, "in a `case` arm's condition")
			w.onlySometimes(w.walk(br.Guard, settling, use), br.Line, "in a `case` arm's guard")
			arms[i] = settleBranch{
				set:    w.walk(br.Body, settling, use),
				path:   fmt.Sprintf("the arm at line %d of the `case` at line %d", br.Line, node.Line),
				leaves: w.leaves(br.Body),
			}
		}
		return s.with(w.join(arms))
	case *ast.Binary:
		if node.Op == "|>" {
			stageSettles := w.isSettler(node.Right)
			stage := handleUse{callee: calleeText(node.Right)}
			var s settledSet
			if call, ok := node.Right.(*ast.Call); ok {
				stageSettles, s = w.walkCall(call, settling, use)
				stage.callee = calleeText(call.Func)
			} else {
				s = w.walk(node.Right, settling, use)
				stageSettles = stageSettles || w.settlesParam[node.Right]
			}
			return s.with(w.walk(node.Left, settling || stageSettles, stage))
		}
	}
	now := ast.EvaluatedOperands(n)
	var s settledSet
	ast.Children(n, func(c ast.Node) {
		cs := w.walk(c, settling, use)
		if evaluatedNow(now, c) {
			s = s.with(cs)
		} else {
			line, _ := ast.Position(c)
			w.onlySometimes(cs, line, "where it may not run")
		}
	})
	return s
}

// evaluatedNow reports whether c, a child of a node whose always-evaluated
// operands are now, is one of them; a named argument is its value.
func evaluatedNow(now []ast.Node, c ast.Node) bool {
	if named, ok := c.(*ast.NamedArg); ok {
		c = named.Value
	}
	return slices.Contains(now, c)
}

// walkCall visits a call and reports whether it settles its arguments:
// its callee is a settling function, or another argument is one or is a
// lambda that settles its parameter. Function arguments are
// walked first, since what their bodies settle decides the rest. It also
// answers what the call settles on every path.
func (w *settleWalk) walkCall(call *ast.Call, settling bool, use handleUse) (bool, settledSet) {
	settles := w.isSettler(call.Func)
	isFn := make([]bool, len(call.Args))
	for i, arg := range call.Args {
		v := arg
		if named, ok := v.(*ast.NamedArg); ok {
			v = named.Value
		}
		switch v.(type) {
		case *ast.Lambda:
			isFn[i] = true
			w.walk(v, settling, use)
			settles = settles || w.settlesParam[v]
		default:
			settles = settles || w.isSettler(v)
		}
	}
	s := w.walk(call.Func, settling, use)
	argUse := handleUse{callee: calleeText(call.Func)}
	for i, arg := range call.Args {
		if !isFn[i] {
			s = s.with(w.walk(arg, settling || settles, argUse))
		}
	}
	return settles, s
}

// settleBranch is one branch of an `if` or a `case`: what it settles, the
// path it is for a message, and whether it always leaves its block.
type settleBranch struct {
	set    settledSet
	path   string
	leaves bool
}

// join answers what a branching construct settles on every path through
// it: what each branch that can reach its end settles. A handle some of
// those branches settle and others do not has a gap, at the first that
// does not.
func (w *settleWalk) join(branches []settleBranch) settledSet {
	var live []settleBranch
	for _, b := range branches {
		if !b.leaves {
			live = append(live, b)
		}
	}
	if len(live) == 0 {
		return nil
	}
	var out settledSet
	for k := range live[0].set {
		every := true
		for _, b := range live[1:] {
			every = every && b.set[k]
		}
		if every {
			out = out.with(settledSet{k: true})
		}
	}
	for _, b := range live {
		for k := range b.set {
			sym, ok := k.(*Symbol)
			if !ok || out[k] || !w.handles[sym] {
				continue
			}
			for _, other := range live {
				if !other.set[k] {
					w.gap(sym, settleGap{path: other.path})
					break
				}
			}
		}
	}
	return out
}

// onlySometimes records a gap for each handle s settles, where s is what
// a part settles that runs only sometimes, or later: line is where the
// part is and inside says what it is.
func (w *settleWalk) onlySometimes(s settledSet, line int, inside string) {
	for k := range s {
		if sym, ok := k.(*Symbol); ok && w.handles[sym] {
			w.gap(sym, settleGap{line: line, inside: inside})
		}
	}
}

// gap keeps the first gap the walk finds for sym.
func (w *settleWalk) gap(sym *Symbol, g settleGap) {
	if _, ok := w.gaps[sym]; !ok {
		w.gaps[sym] = g
	}
}

// leaves reports whether n always leaves its block, so that a path
// through it asks nothing (FileAnalysis.leaves).
func (w *settleWalk) leaves(n ast.Node) bool {
	return !ast.IsNilNode(n) && w.fa.leaves(n, true) != 0
}

// closeScope decides the handles block declares: each is settled when s,
// what block settles on every path to its end, holds it, or when no path
// reaches that end.
func (w *settleWalk) closeScope(block *ast.Block, s settledSet) {
	leaves := -1
	for _, stmt := range block.Stmts {
		for _, tb := range w.declared[stmt] {
			if tb.sym != nil && s[tb.sym] {
				w.settled[tb.at] = true
				continue
			}
			if leaves < 0 {
				leaves = 0
				if w.leaves(block) {
					leaves = 1
				}
			}
			w.settled[tb.at] = leaves == 1
		}
	}
}

// isSettler reports whether n names one of the functions that settle a
// task (isTaskSettleSymbol), as a callee or as a value.
func (w *settleWalk) isSettler(n ast.Node) bool {
	pos, ok := calleeKey(n)
	if !ok {
		return false
	}
	return isTaskSettleSymbol(w.fa, resolvedSymbol(w.fa.References[pos]))
}

// isTaskSettleSymbol reports whether sym is one of std's functions that
// settle the task they are given: they await it or cancel it. The other
// functions std/tasks declares over a task do neither: `Debug.inspect`
// renders a handle, and `timer.with_timeout` takes a body, not tasks.
func isTaskSettleSymbol(fa *FileAnalysis, sym *Symbol) bool {
	for _, name := range [...]string{"await", "outcome", "cancel"} {
		if isTaskFunctionSymbol(fa, sym, name) {
			return true
		}
	}
	return false
}

// paramOwner is the function or lambda sym is a parameter of, a name a
// destructured parameter binds included, and nil for any other symbol.
func paramOwner(sym *Symbol) ast.Node {
	switch {
	case sym.Kind == SymbolParam:
		return sym.Node
	case sym.ParamOf != nil:
		return sym.ParamOf
	}
	return nil
}

// isSpawnCall reports whether `n` is a Call to `Task.spawn`, or std's
// internal `Task.spawn_with_timeout` under `timer.with_timeout`: a call
// that starts a task a block owns. The callee is decided by the symbol the
// checker resolved it to.
func (tl *taskLifetime) isSpawnCall(n ast.Node) bool {
	call, ok := n.(*ast.Call)
	if !ok {
		return false
	}
	sym := tl.calleeSymbol(call.Func)
	return isTaskFunctionSymbol(tl.fa, sym, "spawn") || isTaskFunctionSymbol(tl.fa, sym, "spawn_with_timeout")
}

// calleeSymbol is the symbol the checker resolved a callee to, through
// any selective import or alias, or nil.
func (tl *taskLifetime) calleeSymbol(fn ast.Node) *Symbol {
	pos, ok := calleeKey(fn)
	if !ok {
		return nil
	}
	return resolvedSymbol(tl.fa.References[pos])
}

// escapee is what a value leaving the block carries out of it of what the
// block owns, or the zero escape for nothing. owned maps the block's task
// bindings, its scope and the names bound to what carries one
// (bindCarriers) to theirs. Four escape shapes are detected:
//
//  1. A Call to `Task.spawn(...)` directly.
//  2. An Ident referencing a binding `t = Task.spawn(...)` declared inside
//     the block, the block's scope, or a name the block binds to what
//     carries one of those.
//  3. A lambda whose body, or the body of a function written inside it,
//     names one of those (captures).
//  4. A tuple, list or struct literal or a variant's construction whose
//     items include any of the above (recursively), and an `if`, `case` or
//     block whose value does (eachPart).
//
// Cases NOT detected:
//
//   - A Call to a function whose declared return type contains Task
//     (requires the function's declared type, beyond this local check).
//   - A FieldAccess on a struct whose field type is Task.
//   - A name bound in the block to a tuple, list, struct literal or
//     variant of the shapes above (`u = [t]`, `u = Some(t)`), which
//     heldIn finds by its type when it holds a handle, and
//     does not when it holds a function that captures one.
//   - The block's scope in a value a call answers (`keep(scope)`): the
//     type `ConcurrentScope` does not say whose it is. A task started on it once
//     the block has ended is canceled.
//   - A `|>` pipe expression whose post-pipe value is a Task — e.g.
//     `concurrent { Task.spawn(fn -> 42) |> some_transform }`. The pipe is a
//     Binary node at the AST level; structurally it desugars to
//     `some_transform(Task.spawn(fn -> 42))`, but reasoning about whether
//     `some_transform`'s result is a Task requires the function's
//     declared return type. Same principled gap as the Call case
//     above.
//
// Rule 3's "no interprocedural analysis" principle keeps these out of
// scope; the dominant escape shape (the task_escape_return demo) is
// shape 1.
func (tl *taskLifetime) escapee(expr ast.Node, owned map[*Symbol]escape) escape {
	var esc escape
	tl.eachPart(expr, true, func(part ast.Node) bool {
		switch node := part.(type) {
		case *ast.Call:
			if tl.isSpawnCall(node) {
				esc = escape{what: "Task<T>"}
			}
		case *ast.Ident:
			esc = owned[resolvedSymbol(tl.fa.References[Pos{Line: node.Line, Col: node.Col}])]
		case *ast.Lambda:
			if node.Body != nil {
				esc = tl.captures(node.Body, owned)
			}
		}
		if esc.fn {
			esc.at = part
		}
		return esc.what == ""
	})
	return esc
}

// eachPart calls f with each part a value expr is made of, in order, until
// f answers false, and reports whether f never did. A grouping's part is
// its expression's; a tuple's or a list literal's, each item's; with
// holders, a struct literal's, its spread's and each field's, and a variant
// constructor's, each item of its payload, a call the checker resolved to a
// variant (`Some(t)`, `Ok(t)`, `Job.Holding(t)`, `.Holding(t)`; a
// named-field variant is a struct literal); an `if`'s and a `case`'s, each
// branch's; a block's, its tail's. Any other expression is a part of its
// own.
func (tl *taskLifetime) eachPart(expr ast.Node, holders bool, f func(ast.Node) bool) bool {
	if ast.IsNilNode(expr) {
		return true
	}
	all := func(nodes ...ast.Node) bool {
		for _, n := range nodes {
			if named, ok := n.(*ast.NamedArg); ok {
				n = named.Value
			}
			if !tl.eachPart(n, holders, f) {
				return false
			}
		}
		return true
	}
	switch node := expr.(type) {
	case *ast.ExprStmt:
		return all(node.Expr)
	case *ast.GroupedExpr:
		return all(node.Expr)
	case *ast.TupleLit:
		return all(node.Items...)
	case *ast.ListLit:
		return all(node.Operands()...)
	case *ast.StructLit:
		if !holders {
			return f(node)
		}
		parts := []ast.Node{node.Spread}
		for _, fields := range [][]ast.StructFieldVal{node.Fields, node.Positional} {
			for _, field := range fields {
				parts = append(parts, field.Value)
			}
		}
		return all(parts...)
	case *ast.Call:
		if rc := tl.fa.Calls[node]; holders && rc != nil && rc.Callee.Kind == CalleeVariant {
			return all(node.Args...)
		}
	case *ast.If:
		return all(node.Then, node.Else)
	case *ast.Block:
		if len(node.Stmts) == 0 {
			return true
		}
		return all(node.Stmts[len(node.Stmts)-1])
	case *ast.Case:
		for _, br := range node.Branches {
			if !all(br.Body) {
				return false
			}
		}
		return true
	}
	return f(expr)
}

// heldIn is what a value of type t that leaves a block holds of what a
// block owns inside it: a `Task<T>` in a tuple, a
// list, a struct's field or a variant's payload, at any depth, or "". A
// generic struct's or enum's type arguments are its parts too, so
// `Option<Task<Int>>` holds a task as `enum Job` with a variant `Running
// Task<Int>` does. A bare Task is escapee's to judge by its symbol,
// since one of an outer block may leave an inner block; bare counts it.
func heldIn(t Type, bare bool) string {
	seen := map[Type]bool{}
	var held func(t Type, depth int, inside bool) string
	held = func(t Type, depth int, inside bool) string {
		if t == nil || depth > maxTypeWalkDepth {
			return ""
		}
		if isStdType(t, stdTaskType) {
			if inside {
				return "Task<T>"
			}
			return ""
		}
		var parts []Type
		switch tt := t.(type) {
		case *TypeVar:
			return held(tt.Resolved, depth+1, inside)
		case *TupleType:
			parts = tt.Elems
		case *ListType:
			parts = []Type{tt.Elem}
		case *AnonStructType:
			for _, f := range tt.Fields {
				parts = append(parts, f.Type)
			}
		case *StructType:
			if tt == nil || seen[tt] {
				return ""
			}
			seen[tt] = true
			parts = append(structParts(tt), tt.TypeArgs...)
		case *EnumType:
			if tt == nil || seen[tt] {
				return ""
			}
			seen[tt] = true
			parts = append(enumParts(tt), tt.TypeArgs...)
		}
		for _, p := range parts {
			if what := held(p, depth+1, true); what != "" {
				return what
			}
		}
		return ""
	}
	return held(t, 0, bare)
}

// unwrapExprStmt returns the underlying expression if `n` is an
// *ast.ExprStmt, else `n` itself.
func unwrapExprStmt(n ast.Node) ast.Node {
	if es, ok := n.(*ast.ExprStmt); ok {
		return es.Expr
	}
	return n
}

// positionOf returns a best-effort (line, col) for a node, falling
// back to (0, 0) when the node lacks position fields.
func positionOf(n ast.Node) (int, int) {
	switch node := n.(type) {
	case *ast.Call:
		return node.Line, node.Col
	case *ast.Ident:
		return node.Line, node.Col
	case *ast.Lambda:
		return node.Line, node.Col
	case *ast.TupleLit:
		return node.Line, node.Col
	case *ast.ListLit:
		return node.Line, node.Col
	case *ast.StructLit:
		return node.Line, node.Col
	case *ast.If:
		return node.Line, node.Col
	case *ast.With:
		return node.Line, node.Col
	case *ast.Subtests:
		return node.Line, node.Col
	case *ast.Case:
		return node.Line, node.Col
	case *ast.Block:
		return node.Line, node.Col
	case *ast.Binding:
		return node.Line, node.Col
	}
	return 0, 0
}
