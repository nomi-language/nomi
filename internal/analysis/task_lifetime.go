package analysis

import (
	"fmt"
	"slices"

	"github.com/nomi-language/nomi/internal/ast"
)

// TaskNotSettledCode tags Rule 2's error: a handle, a name bound from a
// call whose result is a `Task<T>` or a `List<Task<T>>`, that nothing in
// the block or function that binds it awaits, cancels or returns on every
// path to its end. Args holds the binding's name.
const TaskNotSettledCode = "task-not-settled"

// EscapesBlockCode tags Rule 3's error: a `Task<T>` or a `Scope` that a
// `concurrent` block owns leaves it. Args holds what leaves, `Task<T>` or
// `Scope`.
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
//	binding; `_ = Task.spawn(scope, body)` is one, whose message points to
//	`Owner.spawn`, the spawn of a task nobody awaits.
//
//	Rule 3: a value the block owns, a `Task<T>` it spawned or the `Scope`
//	it binds (`concurrent scope`), or any composite containing one, cannot
//	escape the block. It escapes as the block's tail, as the value of a
//	`return` that leaves the block, and as a value a call anywhere in the
//	block hands to another task (blockEscapes, handOffs): a cast to an
//	actor, a call's reply, a value a stream emits. Each of these whose syntactic shape
//	produces such a value (a direct `Task.spawn(...)` call, a reference to
//	a Task binding declared inside the block or to the block's scope, or a
//	tuple / list / struct literal containing any of the above), and each
//	whose recorded type holds a `Task` or a `Scope` in a tuple, a list or
//	a struct's field (heldByType), is the EscapesBlockCode error `"Task<T> cannot escape its
//	enclosing concurrent block"`, or `Scope`'s.
//
// Both rules are local to one region: a handle bound in a function is
// settled there, or returned, and a caller that binds the returned handle
// settles it in turn. A handle from `Owner.spawn` or `Task.spawn_each` is
// not tracked, by its callee (isUnawaitedSpawnSymbol): nobody need await
// it.
func CheckTaskLifetime(fa *FileAnalysis, nodes []ast.Node) []TypeError {
	tl := &taskLifetime{fa: fa}
	for _, node := range nodes {
		tl.walkSubtree(node)
	}
	return tl.errors
}

type taskLifetime struct {
	fa     *FileAnalysis
	errors []TypeError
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

// checkBlock applies Rule 3 to one ConcurrentBlock, whose body binds
// taskBindings: each value that leaves it is checked for a shape, or a
// type, that carries a value the block owns.
func (tl *taskLifetime) checkBlock(cb *ast.ConcurrentBlock, taskBindings []taskBinding) {
	// Rule 3: each value that leaves the block, checked for a shape that
	// carries a value the block owns.
	owned := map[*Symbol]string{}
	for _, tb := range taskBindings {
		if tb.sym != nil {
			owned[tb.sym] = "Task<T>"
		}
	}
	if id := cb.Scope; id != nil {
		if sym := tl.fa.Definitions[Pos{Line: id.Line, Col: id.Col}]; sym != nil {
			owned[sym] = "Scope"
		}
	}
	tl.blockEscapes(cb.Body, func(leaving ast.Node) {
		what := tl.escapee(leaving, owned)
		if what == "" {
			what = tl.heldByType(leaving)
		}
		if what == "" {
			return
		}
		line, col := positionOf(leaving)
		tl.errors = append(tl.errors, TypeError{
			Line:    line,
			Col:     col,
			Message: what + " cannot escape its enclosing concurrent block",
			Code:    EscapesBlockCode,
			Args:    []string{what},
		})
	})
}

// blockEscapes calls leave with each value that leaves the block whose body
// is body: its tail, the value of each `return` in it that leaves it (one
// in a nested block, lambda or capture leaves that one), and each argument
// of each call in it that hands a value to another task (handOff), nested
// blocks and lambdas included, since what they hand over leaves too. Nested FuncDefs are scopes of
// their own and are skipped.
func (tl *taskLifetime) blockEscapes(body *ast.Block, leave func(ast.Node)) {
	leave(unwrapExprStmt(body.Stmts[len(body.Stmts)-1]))
	var walk func(n ast.Node, own bool)
	walk = func(n ast.Node, own bool) {
		switch v := n.(type) {
		case *ast.FuncDef:
			return
		case *ast.Lambda, *ast.Capture, *ast.ConcurrentBlock:
			own = false
		case *ast.Return:
			if own && v.Value != nil {
				leave(v.Value)
			}
		case *ast.Call:
			if h, ok := tl.handOff(v); ok {
				for i, arg := range v.Args {
					if named, ok := arg.(*ast.NamedArg); ok {
						if named.Name == h.via {
							continue
						}
						arg = named.Value
					} else if i == 0 {
						continue
					}
					leave(arg)
				}
			}
		}
		ast.Children(n, func(c ast.Node) { walk(c, own) })
	}
	walk(body, true)
}

// handOff is a std function that hands a value to another task, which may
// outlive the block that calls it. via names its first parameter, the
// handle the value goes through, which stays; every other argument leaves.
type handOff struct {
	fn  StdFunc
	via string
}

// handOffs are a cast to an actor, a reply to an actor's caller, and a
// value a stream's producer emits to its reader.
var handOffs = []handOff{
	{StdFunc{Module: "std/actors", Owner: "Actor", Name: "cast"}, "actor"},
	{StdFunc{Module: "std/actors", Owner: "Actor", Name: "cast_now"}, "actor"},
	{StdFunc{Module: "std/actors", Owner: "Actor", Name: "cast_after"}, "actor"},
	{StdFunc{Module: "std/actors", Owner: "Reply", Name: "send"}, "reply"},
	{StdFunc{Module: "std/streams", Owner: "Emit", Name: "emit"}, "emit"},
}

// handOff is the hand-off call is, by the declaration the checker resolved
// its callee to.
func (tl *taskLifetime) handOff(call *ast.Call) (handOff, bool) {
	sym := tl.calleeSymbol(call.Func)
	if sym == nil || sym.Kind != SymbolFunction {
		return handOff{}, false
	}
	id := tl.fa.StdFuncOf(sym.Node)
	i := slices.IndexFunc(handOffs, func(h handOff) bool { return h.fn == id })
	if i < 0 {
		return handOff{}, false
	}
	return handOffs[i], true
}

// taskBinding records one handle a region binds: the statement that binds
// it (a Binding, or a PatternBinding of a tuple), the node that names it
// (the Binding, or the IdentPattern or WildcardPattern in the tuple), its
// name, the symbol the checker defined for it, whether it holds a list of
// handles, and the callee of the call it is bound from, for the message.
type taskBinding struct {
	stmt ast.Node
	at   ast.Node
	name string
	sym  *Symbol
	many bool
	from string
	line int
	col  int
}

// notSettled is Rule 2's message for tb. It names a path that leaves the
// handle unsettled when the walk found one (gap), and otherwise the first
// use the region makes of it when there is one. A handle discarded where
// it is spawned (`_ = Task.spawn(scope, body)`) is pointed to
// `Owner.spawn`.
func (tb taskBinding) notSettled(gap settleGap, use handleUse) string {
	if tb.name == "_" {
		discard := "`_ =`"
		if _, inTuple := tb.at.(*ast.WildcardPattern); inTuple {
			discard = "`_`"
		}
		what := fmt.Sprintf("a task from `%s` is awaited or canceled, and %s discards its handle", tb.from, discard)
		if tb.many {
			what = fmt.Sprintf("tasks from `%s` are awaited or canceled, and %s discards their handles", tb.from, discard)
		}
		return what + "; to start a task nobody awaits, use `Owner.spawn(scope, body)`"
	}
	noun, verb, it := "Task", "is", "it"
	if tb.many {
		noun, verb, it = "Tasks", "are", "them"
	}
	fix := fmt.Sprintf("; pass %s to `Task.await`, `Task.await_all`, `Task.outcome` or `Task.cancel`", it)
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
// pattern (`Id(n) = ...`, `{task:} = ...`) is not tracked. A call of
// `Owner.spawn` or `Task.spawn_each` binds no handle
// (isUnawaitedSpawnSymbol).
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

// handleCall is the call a binding's value is, written plain, as a pipe's
// last stage, or under a `try` in either form, when its callee may give a
// handle its caller settles: any but `Owner.spawn` and a supervisor's
// spawn (isUnawaitedSpawnSymbol). It is nil for any other value.
func (tl *taskLifetime) handleCall(value ast.Node) *ast.Call {
	for {
		switch v := value.(type) {
		case *ast.TryOp:
			if v.Expr == nil {
				return nil
			}
			value = v.Expr
			continue
		case *ast.Binary:
			if v.Op != "|>" {
				return nil
			}
			if try, ok := v.Right.(*ast.TryOp); ok && try.Expr == nil {
				value = v.Left
			} else {
				value = v.Right
			}
			continue
		case *ast.Call:
			if isUnawaitedSpawnSymbol(tl.fa, tl.calleeSymbol(v.Func)) {
				return nil
			}
			return v
		}
		return nil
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

// isUnawaitedSpawnSymbol reports whether sym is one of std's functions that
// start a task nobody need await: `Owner.spawn`, the interface's function
// or an impl's, `Task.spawn_each`, and std's internal
// `Supervisor.spawn_with_end`, which the supervisor's `Owner.serve`
// calls. A block waits for or cancels such a task at its end, and a
// supervisor drains it, so its handle may be dropped.
func isUnawaitedSpawnSymbol(fa *FileAnalysis, sym *Symbol) bool {
	if sym == nil || sym.Kind != SymbolFunction && sym.Kind != SymbolInterfaceMethod {
		return false
	}
	switch id := fa.StdFuncOf(sym.Node); {
	case id.Module != "std/tasks" && id.Module != "std/supervisors":
		return false
	case id.Name == "spawn" && (id.Owner == "Owner" || id.Impl == "Owner"):
		return true
	case id == StdFunc{Module: "std/tasks", Owner: "Task", Name: "spawn_each"}:
		return true
	default:
		return id == StdFunc{Module: "std/supervisors", Owner: "Supervisor", Name: "spawn_with_end"}
	}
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
//     `Task.await(t)`, `Task.await_all([a, b])`;
//   - an argument of a call where another argument is a settling function,
//     or a lambda or capture that settles its own parameter:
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
// its body settles it on every path, by the same rules; a capture, when
// one of its `&N` is in a settling position on every path. A nested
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
	// settlesParam holds each Lambda or Capture that settles its own
	// parameter.
	settlesParam map[ast.Node]bool
	// uses holds, per symbol, its earliest reference outside a settling
	// position, for the message.
	uses map[*Symbol]handleUse
	// gaps holds, per handle, the first part of the block the walk found
	// that settles it on some paths but not on all, for the message.
	gaps map[*Symbol]settleGap
}

// settledSet is what a part of a block settles on every path through it
// that reaches its end: the symbols of the handles, and each Lambda or
// Capture whose own parameter it settles.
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
		eachPart(region, false, func(part ast.Node) bool {
			if id, ok := part.(*ast.Ident); ok {
				w.result[id] = true
			}
			return true
		})
	}
	w.walk(region, false, handleUse{}, nil)
	return w
}

// walk visits n once and answers what it settles on every path through
// it. settling says n is in a settling position, use is what holds n for
// a use's message, and capture is the capture whose `&N` n's holes are.
func (w *settleWalk) walk(n ast.Node, settling bool, use handleUse, capture *ast.Capture) settledSet {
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
	case *ast.PlaceholderParam, *ast.Placeholder:
		if settling && capture != nil {
			return settledSet{capture: true}
		}
		return nil
	case *ast.FieldAccess:
		// A field's name is not a reference to a binding.
		return w.walk(node.Object, settling, use, capture)
	case *ast.Binding:
		return w.walk(node.Value, settling, handleUse{binding: node.Name}, capture)
	case *ast.Lambda:
		// `&N` inside a lambda is not the enclosing capture's.
		body := w.walk(node.Body, settling, handleUse{}, nil)
		w.settlesParam[node] = body[node]
		w.onlySometimes(body, node.Line, "inside a lambda, which may never run")
		return nil
	case *ast.Capture:
		body := w.walk(node.Body, settling, handleUse{}, node)
		w.settlesParam[node] = body[node]
		w.onlySometimes(body, node.Line, "inside a capture, which may never run")
		return nil
	case *ast.Call:
		_, s := w.walkCall(node, settling, use, capture)
		return s
	case *ast.ConcurrentBlock:
		return w.walk(node.Body, settling, use, capture)
	case *ast.Block:
		var s settledSet
		for _, stmt := range node.Stmts {
			s = s.with(w.walk(stmt, settling, use, capture))
		}
		w.closeScope(node, s)
		return s
	case *ast.If:
		s := w.walk(node.Cond, settling, use, capture)
		w.walk(node.CondPattern, settling, use, capture)
		then := w.walk(node.Then, settling, use, capture)
		els := w.walk(node.Else, settling, use, capture)
		elsePath := fmt.Sprintf("the `else` of the `if` at line %d", node.Line)
		if node.Else == nil {
			elsePath = fmt.Sprintf("the missing `else` of the `if` at line %d", node.Line)
		}
		return s.with(w.join([]settleBranch{
			{then, fmt.Sprintf("the `then` branch of the `if` at line %d", node.Line), w.leaves(node.Then)},
			{els, elsePath, node.Else != nil && w.leaves(node.Else)},
		}))
	case *ast.Case:
		s := w.walk(node.Value, settling, use, capture)
		arms := make([]settleBranch, len(node.Branches))
		for i, br := range node.Branches {
			w.onlySometimes(w.walk(br.Pattern, settling, use, capture), br.Line, "in a `case` arm's condition")
			w.onlySometimes(w.walk(br.Guard, settling, use, capture), br.Line, "in a `case` arm's guard")
			arms[i] = settleBranch{
				set:    w.walk(br.Body, settling, use, capture),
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
				stageSettles, s = w.walkCall(call, settling, use, capture)
				stage.callee = calleeText(call.Func)
			} else {
				s = w.walk(node.Right, settling, use, capture)
				stageSettles = stageSettles || w.settlesParam[node.Right]
			}
			return s.with(w.walk(node.Left, settling || stageSettles, stage, capture))
		}
	}
	now := ast.EvaluatedOperands(n)
	var s settledSet
	ast.Children(n, func(c ast.Node) {
		cs := w.walk(c, settling, use, capture)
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
// lambda or capture that settles its parameter. Function arguments are
// walked first, since what their bodies settle decides the rest. It also
// answers what the call settles on every path.
func (w *settleWalk) walkCall(call *ast.Call, settling bool, use handleUse, capture *ast.Capture) (bool, settledSet) {
	settles := w.isSettler(call.Func)
	isFn := make([]bool, len(call.Args))
	for i, arg := range call.Args {
		v := arg
		if named, ok := v.(*ast.NamedArg); ok {
			v = named.Value
		}
		switch v.(type) {
		case *ast.Lambda, *ast.Capture:
			isFn[i] = true
			w.walk(v, settling, use, capture)
			settles = settles || w.settlesParam[v]
		default:
			settles = settles || w.isSettler(v)
		}
	}
	s := w.walk(call.Func, settling, use, capture)
	argUse := handleUse{callee: calleeText(call.Func)}
	for i, arg := range call.Args {
		if !isFn[i] {
			s = s.with(w.walk(arg, settling || settles, argUse, capture))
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
// settle every task they are given: they await it, or cancel it, or both
// (`Task.await_all_ok` awaits each task and, at the first `Err`, cancels
// the rest and waits for them to stop). The other functions std/tasks
// declares over a task do neither: `Debug.inspect` renders a handle, and
// `Task.race` and `Task.within` take bodies, not tasks.
func isTaskSettleSymbol(fa *FileAnalysis, sym *Symbol) bool {
	for _, name := range [...]string{"await", "await_all", "await_all_ok", "outcome", "cancel"} {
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

// isSpawnCall reports whether `n` is a Call to `Task.spawn` or
// `Task.spawn_all`, the two block-owned spawns.
//
// Both bind something that must be settled before the block closes:
// `spawn` a `Task<T>`, `spawn_all` a `List<Task<T>>`. The callee is
// decided by the symbol the checker resolved it to.
func (tl *taskLifetime) isSpawnCall(n ast.Node) bool {
	call, ok := n.(*ast.Call)
	if !ok {
		return false
	}
	return isTaskSpawnSymbol(tl.fa, tl.calleeSymbol(call.Func))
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
// block owns, `Task<T>` or `Scope`, or "" for nothing. owned maps the
// block's task bindings and its scope to theirs. Three escape shapes are
// detected:
//
//  1. A Call to `Task.spawn(...)` directly.
//  2. An Ident referencing a binding `t = Task.spawn(...)` declared inside
//     the block, or the block's scope.
//  3. A Tuple/Struct/List literal whose elements include any of the above
//     (recursively), and an `if`, `case` or block whose value does.
//
// Cases NOT detected:
//
//   - A Call to a function whose declared return type contains Task
//     (requires the function's declared type, beyond this local check).
//   - A FieldAccess on a struct whose field type is Task.
//   - A name bound in the block to one of the shapes above (`u = [t]`).
//   - A `|>` pipe expression whose post-pipe value is a Task — e.g.
//     `concurrent { Task.spawn(fn -> 42) |> some_transform }`. The pipe is a
//     Binary node at the AST level; structurally it desugars to
//     `some_transform(Task.spawn(fn -> 42))`, but reasoning about whether
//     `some_transform`'s result is a Task requires the function's
//     declared return type. Same principled gap as the Call case
//     above.
//   - A lambda that captures one.
//
// Rule 3's "no interprocedural analysis" principle keeps these out of
// scope; the dominant escape shape (the task_escape_return demo) is
// shape 1.
func (tl *taskLifetime) escapee(expr ast.Node, owned map[*Symbol]string) string {
	what := ""
	eachPart(expr, true, func(part ast.Node) bool {
		switch node := part.(type) {
		case *ast.Call:
			if tl.isSpawnCall(node) {
				what = "Task<T>"
			}
		case *ast.Ident:
			what = owned[resolvedSymbol(tl.fa.References[Pos{Line: node.Line, Col: node.Col}])]
		}
		return what == ""
	})
	return what
}

// eachPart calls f with each part a value expr is made of, in order, until
// f answers false, and reports whether f never did. A grouping's part is
// its expression's; a tuple's or a list literal's, each item's, and with
// structs a struct literal's, its spread's and each field's; an `if`'s and a
// `case`'s, each branch's; a block's, its tail's. Any other expression is a
// part of its own.
func eachPart(expr ast.Node, structs bool, f func(ast.Node) bool) bool {
	if ast.IsNilNode(expr) {
		return true
	}
	all := func(nodes ...ast.Node) bool {
		for _, n := range nodes {
			if !eachPart(n, structs, f) {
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
		if !structs {
			return f(node)
		}
		parts := []ast.Node{node.Spread}
		for _, fields := range [][]ast.StructFieldVal{node.Fields, node.Positional} {
			for _, field := range fields {
				parts = append(parts, field.Value)
			}
		}
		return all(parts...)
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

// heldByType is what a value leaving a block holds of what a block owns
// inside it, by its recorded type: a `Task<T>` or a `Scope` in a tuple, a
// list, or a struct's field, at any depth, or "". A bare Task or Scope is
// escapee's to judge by its symbol, since one of an outer block may leave
// an inner block.
func (tl *taskLifetime) heldByType(expr ast.Node) string {
	seen := map[*StructType]bool{}
	var held func(t Type, depth int, inside bool) string
	held = func(t Type, depth int, inside bool) string {
		if t == nil || depth > maxTypeWalkDepth {
			return ""
		}
		switch {
		case isStdType(t, stdTaskType):
			if inside {
				return "Task<T>"
			}
			return ""
		case isStdType(t, stdScopeType):
			if inside {
				return "Scope"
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
			for _, f := range tt.Fields {
				parts = append(parts, f.Type)
			}
			parts = append(parts, tt.TypeArgs...)
		}
		for _, p := range parts {
			if what := held(p, depth+1, true); what != "" {
				return what
			}
		}
		return ""
	}
	return held(tl.fa.ExprTypes[expr], 0, false)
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
