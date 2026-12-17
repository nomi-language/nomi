package analysis

import (
	"fmt"
	"maps"
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
)

// A checked literal's type may have type arguments its handler leaves open:
// `impl CheckedLiteral<String, Route<P>> for Route<P>`. Each literal gets
// fresh ones (freshHandlerSignature), which the type the literal's position
// expects solves; the compiler then hands the literal's `check_type` each
// argument's spelling (spec §18 *Checked literals*), so the text can be held
// to them.
//
// std/http's `Route<P>` is the one checked literal whose type follows from its
// text when nothing else gives it, as a Regex literal's captures do
// (regex_literal.go): a route with no expected type has a `String` field per
// wildcard, `Route<{id: String}>`, and `Route<Unit>` with none.

// freshHandlerSignature is ft with each type parameter it mentions replaced
// by a fresh type variable, so two literals of one generic handler are typed
// apart. A signature with none is ft itself.
func (c *checker) freshHandlerSignature(ft *FuncType) *FuncType {
	params := map[*TypeParam_]bool{}
	collectTypeParamPtrs(ft, params)
	if len(params) == 0 {
		return ft
	}
	subs := make(map[*TypeParam_]Type, len(params))
	for p := range params {
		subs[p] = c.freshTypeVar()
	}
	fresh, ok := substituteWith(ft, subs, nil).(*FuncType)
	if !ok {
		return ft
	}
	return fresh
}

// checkedLiteralTypeArgs solves the type arguments of ret, a checked
// literal's type, that its handler left open: from expected, the type the
// literal's own position expects (nil for none), when it is the same type,
// and for a Route from its wildcards.
func (c *checker) checkedLiteralTypeArgs(n *ast.TaggedString, ret, expected Type) Type {
	dt, isDistinct := resolveTypeVar(ret).(*DistinctType)
	if !isDistinct || len(dt.TypeArgs) == 0 {
		return ret
	}
	if exp, ok := resolveTypeVar(expected).(*DistinctType); ok && !ContainsTypeParam(exp) && exp.Name == dt.Name && exp.Origin == dt.Origin && len(exp.TypeArgs) == len(dt.TypeArgs) {
		_ = c.unify(exp, dt, nil)
	}
	if dt.Origin == "std/http" && dt.Name == "Route" && len(dt.TypeArgs) == 1 {
		if tv, open := dt.TypeArgs[0].(*TypeVar); open && resolveTypeVar(tv) == Type(tv) {
			_ = c.unify(tv, routeParamsType(literalStatics(n)), nil)
		}
		// A route's parameters are read from the path and written into
		// links, field by field: the bound Route.to_with and
		// Route.path_with hold them to, checked at the literal that names
		// them.
		if p := resolveTypeVar(dt.TypeArgs[0]); !containsTypeVar(p) && !ContainsTypeParam(p) {
			if help, bad := c.parseFieldsHelp(p); bad {
				c.addError(n.Line, max(n.Col-len(n.Tag), 1), "a route's parameters are read from its path and written into links as text: "+help)
			}
		}
	}
	return ret
}

// literalStatics is a typed literal's static text, slots left out.
func literalStatics(n *ast.TaggedString) string {
	var b strings.Builder
	for _, p := range n.Parts {
		if t, ok := p.(ast.StringText); ok {
			b.WriteString(t.Value)
		}
	}
	return b.String()
}

// routeParamsType is the parameters type a route pattern with no expected
// type has: an anonymous struct with a String field per wildcard, `{id}` and
// `{rest...}` alike, or Unit when it has none.
func routeParamsType(pattern string) Type {
	var fields []FieldDef
	for _, name := range RouteWildcards(pattern) {
		fields = append(fields, FieldDef{Name: name, Type: TypeString})
	}
	if len(fields) == 0 {
		return TypeUnit
	}
	slices.SortFunc(fields, func(a, b FieldDef) int { return strings.Compare(a.Name, b.Name) })
	return &AnonStructType{Fields: fields}
}

// RouteWildcards is the names of a route pattern's wildcards, in order: each
// path segment `{name}` or `{name...}`; `{$}` names none.
func RouteWildcards(pattern string) []string {
	path := pattern
	if i := strings.IndexByte(path, '/'); i >= 0 {
		path = path[i:]
	} else {
		return nil
	}
	var names []string
	for _, seg := range strings.Split(path, "/") {
		if !strings.HasPrefix(seg, "{") || !strings.HasSuffix(seg, "}") {
			continue
		}
		name := strings.TrimSuffix(seg[1:len(seg)-1], "...")
		if name == "" || name == "$" {
			continue
		}
		names = append(names, name)
	}
	return names
}

// stdRouteType is std/http's Route.
var stdRouteType = StdType{Module: "std/http", Name: "Route"}

// isRouteType reports whether t is std/http's Route, and its parameters
// type.
func isRouteType(t Type) (Type, bool) {
	dt, ok := resolveTypeVar(t).(*DistinctType)
	if !ok || dt.Origin != stdRouteType.Module || dt.Name != stdRouteType.Name || len(dt.TypeArgs) != 1 {
		return nil, false
	}
	return resolveTypeVar(dt.TypeArgs[0]), true
}

// routeCallHint is the help for a route with parameters passed where a
// `Route<Unit>` is expected, to `Route.path` or `Route.to`: the function
// that takes the parameters. "" for any other mismatch.
func (c *checker) routeCallHint(call *ast.Call, want, have Type) string {
	return c.routeCalleeHint(call.Func, want, have)
}

// routeCalleeHint is routeCallHint for the callee callee, and the reverse
// pick too: a handler of one parameter given to `Route.to_with` with a
// route that has none, which `Route.to` takes. A qualified callee is
// std's Route by the type its qualifier names (qualifierOf).
func (c *checker) routeCalleeHint(callee ast.Node, want, have Type) string {
	fn := ""
	if fa, ok := callee.(*ast.FieldAccess); ok && fa.Field != nil {
		fn = fa.Field.Name
		if c.fa.qualifierOf(fa.Object).Std != stdRouteType {
			return ""
		}
	}
	if wf, ok := resolveTypeVar(want).(*FuncType); ok && fn == "to_with" {
		hf, ok := resolveTypeVar(have).(*FuncType)
		if ok && len(wf.Params) == 2 && len(hf.Params) == 1 && resolveTypeVar(wf.Params[1]) == TypeUnit {
			return "this route has no parameters; use `Route.to(route, fn request -> ...)`, whose handler takes only the request"
		}
		return ""
	}
	wantP, ok := isRouteType(want)
	if !ok || wantP != TypeUnit {
		return ""
	}
	haveP, ok := isRouteType(have)
	if !ok || haveP == TypeUnit {
		return ""
	}
	switch fn {
	case "path":
		return fmt.Sprintf("this route has parameters, `%s`; use `Route.path_with(route, params)` to fill them into the link", haveP)
	case "to":
		return fmt.Sprintf("this route has parameters, `%s`; use `Route.to_with(route, fn request, params -> ...)` to hand them to the handler", haveP)
	}
	return fmt.Sprintf("this route has parameters, `%s`; a `Route<Unit>` has none", haveP)
}

// deferUntilSolved moves to the end of order each argument whose slot holds
// a type parameter of the call that another argument solves on its own, so
// the argument is checked against the solved type, as an annotation would
// give it. Two kinds of argument wait:
//
//   - a checked literal (tagged, or untagged where its parameter's type has
//     a CheckedLiteral impl): `Route.to_with("PATCH /todos/{id}", update)`
//     takes P from update's `{id: Int}`, and the route is a
//     `Route<{id: Int}>` held to it, where checked first it would have
//     defaulted to a String field per wildcard and refused the handler. A
//     lambda that leaves a parameter's type to the call (`fn _, p -> ...`)
//     takes it from the literal, which is then checked first, as written;
//   - a lambda whose unannotated parameter's type names a type parameter
//     that no argument before it can give and an argument after it solves
//     on its own: in `drive(fn none -> emit(none, .Tick), step, .Tick)`,
//     step's `(Int, Tick) -> Int` gives `none` its `Option<Tick>`, so
//     `.Tick` in the lambda's body has its enum.
//
// An argument solves a parameter on its own when its type does not hang on
// the slot it fills: a name of a value whose type has no type parameter, a
// lambda whose parameters are all annotated, or a middleware's call on such
// arguments, `auth(update)` (typedOnItsOwn).
func (c *checker) deferUntilSolved(order []int, args []ast.Node, posSlots []int, defParams []string, params []Type) []int {
	slotOf := func(i int) int {
		if na, ok := args[i].(*ast.NamedArg); ok {
			return namedArgSlot(na.Name, defParams)
		}
		if i < len(posSlots) && posSlots[i] >= 0 {
			return posSlots[i]
		}
		return i
	}
	var deferred []int
	for k, i := range order {
		slot := slotOf(i)
		if slot < 0 || slot >= len(params) {
			continue
		}
		mentioned := map[*TypeParam_]bool{}
		collectTypeParamPtrs(params[slot], mentioned)
		// from is where the solving argument may stand in order: anywhere
		// for a literal, after it for a lambda.
		from := 0
		if !c.isCheckedLiteralArg(args[i], params[slot]) && !c.deferredNumericLiteral(args, i, slotOf, params, mentioned) {
			mentioned = lambdaWaitsFor(args[i], params[slot], order[:k], slotOf, params)
			if len(mentioned) == 0 {
				continue
			}
			from = k + 1
		}
		for _, j := range order[from:] {
			other := slotOf(j)
			if j == i || other < 0 || other >= len(params) || !c.typedOnItsOwn(args[j]) {
				continue
			}
			solves := map[*TypeParam_]bool{}
			collectTypeParamPtrs(params[other], solves)
			if anyShared(mentioned, solves) {
				deferred = append(deferred, i)
				break
			}
		}
	}
	if len(deferred) == 0 {
		return order
	}
	out := make([]int, 0, len(order))
	for _, i := range order {
		if !slices.Contains(deferred, i) {
			out = append(out, i)
		}
	}
	return append(out, deferred...)
}

// lambdaWaitsFor is the type parameters of the call that arg, a lambda,
// takes through a parameter it leaves unannotated, less those a slot of an
// argument checked before it names: what the lambda's parameters wait for.
// Nil when arg is no lambda or waits for nothing.
func lambdaWaitsFor(arg ast.Node, param Type, before []int, slotOf func(int) int, params []Type) map[*TypeParam_]bool {
	lam, ok := ungroupedArg(valueOfArg(arg)).(*ast.Lambda)
	if !ok {
		return nil
	}
	fn, ok := resolveTypeVar(param).(*FuncType)
	if !ok {
		return nil
	}
	takes := map[*TypeParam_]bool{}
	for pi, p := range lam.Params {
		if p.TypeAnnotation == nil && pi < len(fn.Params) {
			collectTypeParamPtrs(fn.Params[pi], takes)
		}
	}
	for _, j := range before {
		if slot := slotOf(j); slot >= 0 && slot < len(params) {
			given := map[*TypeParam_]bool{}
			collectTypeParamPtrs(params[slot], given)
			for p := range given {
				delete(takes, p)
			}
		}
	}
	return takes
}

// deferredNumericLiteral reports whether args[i] is a numeric literal
// (numericLiteral), or a collection or call written with them
// (holdsNumberLiteral: `Iter.map([-120, 0, 120], half)` maps Floats when
// `half` takes one, othersFixLiteralType), whose parameter names a type
// parameter of the call
// (mentioned) that no lambda argument takes a parameter of: deferred, it
// meets what the other arguments solve, so a literal that satisfies a std
// numeric subtype they solved is that subtype whichever argument comes
// first (`Comparable.max(0, count)` is a NonNegativeInt, as
// `Comparable.max(count, 0)` is). A lambda that leaves its parameter's
// type to the call would take it from the literal, so the literal keeps
// its place there, unless another argument typed on its own gives the
// lambda that type (solvedOnItsOwn): in `run(20, grow, fn r -> ...)` with
// `grow` a `(Float) -> Float`, `r` and the literal are both Floats.
func (c *checker) deferredNumericLiteral(args []ast.Node, i int, slotOf func(int) int, params []Type, mentioned map[*TypeParam_]bool) bool {
	if len(mentioned) == 0 {
		return false
	}
	if value := valueOfArg(args[i]); !numericLiteral(value) && !(holdsNumberLiteral(value) && c.othersFixLiteralType(args, i, slotOf, params)) {
		return false
	}
	for j, arg := range args {
		if j == i || !isLambdaArg(valueOfArg(arg)) {
			continue
		}
		slot := slotOf(j)
		if slot < 0 || slot >= len(params) {
			return false
		}
		fn, ok := resolveTypeVar(params[slot]).(*FuncType)
		if !ok {
			return false
		}
		for _, p := range fn.Params {
			takes := map[*TypeParam_]bool{}
			collectTypeParamPtrs(p, takes)
			if anyShared(mentioned, takes) && !c.solvedOnItsOwn(args, i, slotOf, params, takes) {
				return false
			}
		}
	}
	return true
}

// solvedOnItsOwn reports whether an argument other than args[i] that is
// typed on its own (typedOnItsOwn) fills a parameter naming one of the type
// parameters in wanted: a lambda that takes that type parameter has it from
// that argument, so it does not need the literal's.
func (c *checker) solvedOnItsOwn(args []ast.Node, i int, slotOf func(int) int, params []Type, wanted map[*TypeParam_]bool) bool {
	for j, arg := range args {
		slot := slotOf(j)
		if j == i || slot < 0 || slot >= len(params) || !c.typedOnItsOwn(arg) {
			continue
		}
		solves := map[*TypeParam_]bool{}
		collectTypeParamPtrs(params[slot], solves)
		if anyShared(wanted, solves) {
			return true
		}
	}
	return false
}

// othersFixLiteralType reports whether the arguments other than args[i]
// whose types can be read without checking them (ownType) fix args[i]'s
// parameter as a type that holds a Byte, a Float or a Decimal and no
// subtype: the types a collection of number literals takes from the
// function beside it. A subtype's literals are not given this way, so
// `Iter.map([0, 1], verse)` with `verse` taking a PositiveInt reports the
// function it cannot take.
func (c *checker) othersFixLiteralType(args []ast.Node, i int, slotOf func(int) int, params []Type) bool {
	target := slotOf(i)
	if target < 0 || target >= len(params) {
		return false
	}
	subs := map[*TypeParam_]Type{}
	for j, arg := range args {
		slot := slotOf(j)
		if j == i || slot < 0 || slot >= len(params) {
			continue
		}
		t := c.ownType(valueOfArg(arg))
		if t == nil {
			continue
		}
		trial := maps.Clone(subs)
		if c.unifyInto(params[slot], t, trial) == nil {
			subs = trial
		}
	}
	return len(subs) > 0 && fixedLiteralType(Substitute(params[target], subs))
}

// fixedLiteralType reports whether t holds a number type a literal takes
// (literalInType) and no subtype.
func fixedLiteralType(t Type) bool {
	return literalInType(t) && !subtypeInType(t)
}

func anyShared(a, b map[*TypeParam_]bool) bool {
	for p := range a {
		if b[p] {
			return true
		}
	}
	return false
}

// isCheckedLiteralArg reports whether arg is a string literal read as a
// checked literal of param, a named type with type parameters of the call.
func (c *checker) isCheckedLiteralArg(arg ast.Node, param Type) bool {
	if na, ok := arg.(*ast.NamedArg); ok {
		arg = na.Value
	}
	arg = ungroupedArg(arg)
	if !ContainsTypeParam(param) {
		return false
	}
	if _, isParam := param.(*TypeParam_); isParam {
		return false
	}
	_, isTagged := arg.(*ast.TaggedString)
	if _, _, _, _, _, _, untagged := untaggedString(arg); !isTagged && !untagged {
		return false
	}
	_, build := c.targetLiteralType(param)
	return build != nil
}

// typedOnItsOwn reports whether arg's type is the same whatever its slot
// expects: a name of a value whose type holds no type parameter, or a
// lambda whose parameters are all annotated.
func (c *checker) typedOnItsOwn(arg ast.Node) bool {
	if na, ok := arg.(*ast.NamedArg); ok {
		arg = na.Value
	}
	switch v := ungroupedArg(arg).(type) {
	case *ast.Ident:
		return c.namesMonomorphicValue(Pos{Line: v.Line, Col: v.Col})
	case *ast.FieldAccess:
		return v.Field != nil && c.namesMonomorphicValue(Pos{Line: v.Field.Line, Col: v.Field.Col})
	case *ast.Lambda:
		for _, p := range v.Params {
			if p.TypeAnnotation == nil {
				return false
			}
		}
		return true
	case *ast.Call:
		return c.callTypedOnItsOwn(v)
	}
	return false
}

// callTypedOnItsOwn is typedOnItsOwn for a call: its callee is a named
// function given an argument for each parameter, each argument is typed on
// its own, and every type parameter of its result appears in its
// parameters, so the arguments alone solve the result. This is a handler
// a middleware returns, `Route.to_with("GET /b/{id}", auth(show))`: auth's
// P comes from show, and the route takes show's `{id: Int}`, through any
// number of layers.
func (c *checker) callTypedOnItsOwn(call *ast.Call) bool {
	ft := c.solvableCallee(call)
	if ft == nil {
		return false
	}
	for _, a := range call.Args {
		if _, named := a.(*ast.NamedArg); named || !c.typedOnItsOwn(a) {
			return false
		}
	}
	return true
}

// solvableCallee is the signature of call's callee when it is a named
// function given an argument for each parameter and every type parameter
// of its result appears in its parameters; nil otherwise.
func (c *checker) solvableCallee(call *ast.Call) *FuncType {
	var pos Pos
	switch f := call.Func.(type) {
	case *ast.Ident:
		pos = Pos{Line: f.Line, Col: f.Col}
	case *ast.FieldAccess:
		if f.Field == nil {
			return nil
		}
		pos = Pos{Line: f.Field.Line, Col: f.Field.Col}
	default:
		return nil
	}
	sym := c.fa.References[pos]
	if sym == nil {
		return nil
	}
	for sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym.Type == nil {
		return nil
	}
	ft, ok := resolveTypeVar(sym.Type).(*FuncType)
	if !ok || containsTypeVar(ft) || len(call.Args) != len(ft.Params) {
		return nil
	}
	inParams := map[*TypeParam_]bool{}
	for _, p := range ft.Params {
		collectTypeParamPtrs(p, inParams)
	}
	inResult := map[*TypeParam_]bool{}
	collectTypeParamPtrs(ft.Return, inResult)
	for p := range inResult {
		if !inParams[p] {
			return nil
		}
	}
	return ft
}

// ownType is the type of arg read without checking it, for an argument
// typedOnItsOwn says has one: a name of a value of known type, or a call
// of such names (solvableCallee), its callee's result with its type
// parameters solved from them. nil for anything else, a lambda among
// them, or when the arguments do not solve the result.
func (c *checker) ownType(arg ast.Node) Type {
	switch v := ungroupedArg(arg).(type) {
	case *ast.Ident:
		return c.monomorphicValueType(Pos{Line: v.Line, Col: v.Col})
	case *ast.FieldAccess:
		if v.Field != nil {
			return c.monomorphicValueType(Pos{Line: v.Field.Line, Col: v.Field.Col})
		}
	case *ast.Call:
		ft := c.solvableCallee(v)
		if ft == nil {
			return nil
		}
		subs := map[*TypeParam_]Type{}
		for i, a := range v.Args {
			if _, named := a.(*ast.NamedArg); named {
				return nil
			}
			t := c.ownType(a)
			if t == nil || c.unifyInto(ft.Params[i], t, subs) != nil {
				return nil
			}
		}
		if ret := Substitute(ft.Return, subs); !ContainsTypeParam(ret) {
			return ret
		}
	}
	return nil
}

// namesMonomorphicValue reports whether the name at pos refers to a symbol
// whose type is known and holds no type parameter.
func (c *checker) namesMonomorphicValue(pos Pos) bool {
	return c.monomorphicValueType(pos) != nil
}

// monomorphicValueType is the type of the symbol the name at pos refers
// to, when it is known and holds no type parameter; nil otherwise.
func (c *checker) monomorphicValueType(pos Pos) Type {
	sym := c.fa.References[pos]
	if sym == nil {
		return nil
	}
	for sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym.Type == nil || ContainsTypeParam(sym.Type) || containsTypeVar(sym.Type) {
		return nil
	}
	return sym.Type
}

// pipedLiteralExpected is the type a checked literal piped into call, a
// stage calling calleeTy, is expected to have when the stage's other
// arguments solve its parameter's type parameters on their own: `"PATCH
// /todos/{id}" |> Route.to_with(update)` checks the route as
// `Route<{id: Int}>`, as `Route.to_with("PATCH /todos/{id}", update)`
// does (deferUntilSolved). The head is checked before the stage, so
// only an argument whose type can be read without checking it counts (a
// name of a value of known type, or a middleware's call on such names:
// ownType), and the argument is checked with the stage. nil when
// head is no such literal or nothing solves its parameter. A head that
// holds number literals (holdsNumberLiteral) is expected the same way:
// `[-120, 0, 120] |> Iter.map(half)` is a list of Floats when `half` takes
// one, where the type the stage fixes holds a Byte, a Float or a Decimal
// and no subtype (fixedLiteralType).
func (c *checker) pipedLiteralExpected(head ast.Node, call *ast.Call, calleeTy Type) Type {
	ft, ok := resolveTypeVar(calleeTy).(*FuncType)
	if !ok || len(ft.Params) == 0 || !c.isCheckedLiteralArg(head, ft.Params[0]) && !holdsNumberLiteral(head) {
		return nil
	}
	subs := map[*TypeParam_]Type{}
	defParams := c.callDefParams(call.Func)
	positional := 1
	for _, a := range call.Args {
		value, slot := a, 0
		if na, named := a.(*ast.NamedArg); named {
			value, slot = na.Value, namedArgSlot(na.Name, defParams)
		} else {
			slot = positional
			positional++
		}
		if slot < 1 || slot >= len(ft.Params) {
			continue
		}
		t := c.ownType(value)
		if t == nil {
			continue
		}
		trial := make(map[*TypeParam_]Type, len(subs))
		for k, v := range subs {
			trial[k] = v
		}
		if c.unifyInto(ft.Params[slot], t, trial) == nil {
			subs = trial
		}
	}
	if len(subs) == 0 {
		return nil
	}
	expected := Substitute(ft.Params[0], subs)
	if !c.isCheckedLiteralArg(head, ft.Params[0]) && !fixedLiteralType(expected) {
		return nil
	}
	return expected
}
