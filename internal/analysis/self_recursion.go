package analysis

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
)

// RecursiveRenderCode tags a Display or Debug implementation that renders its
// own receiver through the function it is defining.
const RecursiveRenderCode = "recursive-render"

// RecursiveProtocolCode tags an Equatable `equal`, Comparable `compare` or
// Hashable `hash` implementation that compares or hashes its own arguments
// through the function it is defining.
const RecursiveProtocolCode = "recursive-protocol"

// UnconditionalRecursionCode tags a function every path of which calls the
// function itself with its own parameters before it can return.
const UnconditionalRecursionCode = "unconditional-recursion"

// selfRecursion checks one function body for calls back into the function
// with the arguments it was given. Such a call repeats the call that is
// running, so a body that cannot avoid one never returns.
type selfRecursion struct {
	fa *FileAnalysis
	// decl is the function being checked: a *ast.FuncDef, or the
	// *ast.InterfaceMethod of an interface's default body. Its parameters'
	// symbols name it as their Node.
	decl   ast.Node
	name   string
	params []ast.Param
	body   ast.Node
	// iface is the interface the enclosing `impl Iface for T` block
	// implements, when fn is one of that block's functions; nil otherwise.
	iface *ast.InterfaceDef
	// recvDecl is the declaration of the impl block's receiver type, or nil.
	recvDecl ast.Node
	// owner is how the function is spelled at a call site: `Foo.to_string`
	// for an impl function, the bare name otherwise.
	owner string
	// calls and exits remember mayCall's and mayExit's answer per node.
	// mustRecurse asks both of every operand it passes, and each answer
	// walks the operand's whole subtree, so without them a chain of n
	// operators (`"a" + "a" + …`) or n nested `if`s took n² steps.
	calls, exits map[ast.Node]bool
	// walked counts the nodes mayCall and mayExit computed an answer for.
	walked int
}

// checkSelfRecursion runs both rules over fn, a function the checker has just
// checked. impl is the block fn is an item of, or nil.
//
// The render rule is an error in a Display `to_string` or Debug `inspect`:
// rendering the receiver itself (`"${foo}"`, `Display.to_string(foo)`,
// `io.print(foo)`, `dbg foo`, ...) calls the function being defined with the
// value it was given. It applies wherever the rendering appears in the body,
// conditional or not: the recursive call receives the same value and takes
// the same path.
//
// The unconditional rule reports a function each path of which reaches a
// call to itself with its parameters unchanged before it can return. It is
// conservative: a recursive call in tail position counts only when nothing
// before it on its path calls anything, because a tail call does not grow
// the stack and an effect before it can make the loop a deliberate one.
func (c *checker) checkSelfRecursion(fn *ast.FuncDef, impl *ast.ImplBlock) {
	if fn == nil || fn.Body == nil || fn.AutoSynth || IsSynthesizedLine(fn.Line) {
		return
	}
	r := &selfRecursion{fa: c.fa, decl: fn, name: fn.Name, params: fn.Params, body: fn.Body, owner: fn.Name}
	if impl != nil {
		if impl.Interface != nil {
			r.iface = r.interfaceOf(impl.Interface)
		}
		if recv := TypeExprBaseName(impl.Receiver); recv != "" {
			r.owner = recv + "." + fn.Name
		}
		r.recvDecl = r.typeDeclOf(impl.Receiver)
	}
	if r.machineRendered() {
		return
	}
	if errs := r.renderErrors(); len(errs) > 0 {
		c.errors = append(c.errors, errs...)
		return
	}
	if errs := r.protocolErrors(); len(errs) > 0 {
		c.errors = append(c.errors, errs...)
		return
	}
	c.checkUnconditionalRecursion(r, fn.Line, fn.Col)
}

// checkDefaultRecursion applies the unconditional rule to m, a default body
// of the interface iface. A call of m on its own receiver reaches this body
// whether or not m is `open`: the body runs only for a receiver whose type
// does not write m, and the same receiver dispatches the same way again.
// A default with no parameter of type `self` is chosen by its call's
// expected type, which another call may give differently, so it is not
// checked.
func (c *checker) checkDefaultRecursion(iface *ast.InterfaceDef, it *InterfaceType, m *ast.InterfaceMethod) {
	if m.Body == nil || IsSynthesizedLine(m.Line) || !hasSelfParam(it, m.Name) {
		return
	}
	r := &selfRecursion{fa: c.fa, decl: m, name: m.Name, params: m.Params, body: m.Body, owner: iface.Name + "." + m.Name}
	c.checkUnconditionalRecursion(r, m.Line, m.Col)
}

// hasSelfParam reports whether the interface function name takes a
// parameter of type `self`.
func hasSelfParam(it *InterfaceType, name string) bool {
	ft := interfaceMethodFuncType(it, name)
	if ft == nil || it.SelfParam == nil {
		return false
	}
	for _, p := range ft.Params {
		if p == Type(it.SelfParam) {
			return true
		}
	}
	return false
}

// checkUnconditionalRecursion reports r's function at line:col when every
// path through its body calls it with the arguments it was given.
func (c *checker) checkUnconditionalRecursion(r *selfRecursion, line, col int) {
	if !r.mustRecurse(r.body, true, true) {
		return
	}
	names := make([]string, len(r.params))
	for i, p := range r.params {
		names[i] = p.Name
	}
	c.errors = append(c.errors, TypeError{
		Line: line,
		Col:  col,
		Message: fmt.Sprintf(
			"every path through %s calls %s(%s) with the arguments it was given, so it never returns",
			r.name, r.owner, strings.Join(names, ", ")),
		Code: UnconditionalRecursionCode,
	})
}

// ref is the symbol recorded at a position, followed through import
// re-exports to the declaration.
func (r *selfRecursion) ref(line, col int) *Symbol {
	s := r.fa.References[Pos{Line: line, Col: col}]
	for i := 0; s != nil && s.Resolved != nil && i < 16; i++ {
		s = s.Resolved
	}
	return s
}

func (r *selfRecursion) interfaceOf(t ast.TypeExpr) *ast.InterfaceDef {
	st, ok := t.(*ast.SimpleType)
	if !ok {
		return nil
	}
	s := r.ref(st.Line, st.Col)
	if s == nil {
		return nil
	}
	def, _ := s.Node.(*ast.InterfaceDef)
	return def
}

// typeDeclOf is the declaration a receiver type names, or nil.
func (r *selfRecursion) typeDeclOf(t ast.TypeExpr) ast.Node {
	var line, col int
	switch x := t.(type) {
	case *ast.SimpleType:
		line, col = x.Line, x.Col
	case *ast.GenericType:
		line, col = x.Line, x.Col
	default:
		return nil
	}
	if s := r.ref(line, col); s != nil {
		return s.Node
	}
	return nil
}

func unparen(n ast.Node) ast.Node {
	for {
		g, ok := n.(*ast.GroupedExpr)
		if !ok {
			return n
		}
		n = g.Expr
	}
}

// isParam reports whether expr is the function's parameter i, either named
// directly or through a chain of plain bindings (`x = foo`) of it.
func (r *selfRecursion) isParam(expr ast.Node, i int) bool {
	if i >= len(r.params) {
		return false
	}
	p := r.params[i]
	if p.Destructure != nil || p.Name == "" || ast.IsDiscardName(p.Name) {
		return false
	}
	for depth := 0; depth < 16; depth++ {
		id, ok := unparen(expr).(*ast.Ident)
		if !ok {
			return false
		}
		s := r.ref(id.Line, id.Col)
		if s == nil {
			return false
		}
		switch s.Kind {
		case SymbolParam:
			return s.Node == r.decl && s.Name == p.Name
		case SymbolBinding:
			b, ok := s.Node.(*ast.Binding)
			if !ok || b.Name != s.Name || b.Value == nil {
				return false
			}
			expr = b.Value
		default:
			return false
		}
	}
	return false
}

// isSelfCallee reports whether callee names the function being checked:
// its own name, its owner-qualified name (`Foo.to_string`, or `Shape.area`
// in Shape's default `area`), or, in an interface impl, the
// interface-qualified name (`Display.to_string`), which dispatches on the
// receiver's type back to this impl when the receiver is passed unchanged.
func (r *selfRecursion) isSelfCallee(callee ast.Node) bool {
	names := func(s *Symbol) bool {
		return s != nil && (s.Kind == SymbolFunction || s.Kind == SymbolInterfaceMethod) && s.Node == r.decl
	}
	switch x := unparen(callee).(type) {
	case *ast.Ident:
		return names(r.ref(x.Line, x.Col))
	case *ast.FieldAccess:
		if x.Field == nil {
			return false
		}
		if names(r.ref(x.Field.Line, x.Field.Col)) {
			return true
		}
		if r.iface == nil || x.Field.Name != r.name {
			return false
		}
		var line, col int
		switch o := x.Object.(type) {
		case *ast.Ident:
			line, col = o.Line, o.Col
		case *ast.TypeIdent:
			line, col = o.Line, o.Col
		default:
			return false
		}
		s := r.ref(line, col)
		return s != nil && s.Node == ast.Node(r.iface)
	}
	return false
}

// call normalizes a call or a pipe into its callee and arguments. ok is
// false for anything else, for a partial capture's call (`&f(&1, x)` builds
// a function rather than calling one), and for a call with explicit type
// arguments, which may name another instantiation.
func call(n ast.Node) (callee ast.Node, args []ast.Node, ok bool) {
	switch x := unparen(n).(type) {
	case *ast.Call:
		if len(x.TypeArgs) > 0 {
			return nil, nil, false
		}
		for _, a := range x.Args {
			if isPlaceholderArg(a) {
				return nil, nil, false
			}
		}
		return x.Func, x.Args, true
	case *ast.Binary:
		if x.Op != "|>" {
			return nil, nil, false
		}
		switch rhs := unparen(x.Right).(type) {
		case *ast.Call:
			if len(rhs.TypeArgs) > 0 {
				return nil, nil, false
			}
			return rhs.Func, append([]ast.Node{x.Left}, rhs.Args...), true
		}
	}
	return nil, nil, false
}

// sameArgs reports whether args pass every parameter of the function
// through unchanged, in its own position or by its own name.
func (r *selfRecursion) sameArgs(args []ast.Node) bool {
	if len(args) != len(r.params) {
		return false
	}
	seen := make([]bool, len(args))
	for i, a := range args {
		j := i
		if na, ok := a.(*ast.NamedArg); ok {
			j = -1
			for k, p := range r.params {
				if p.Name == na.Name {
					j = k
				}
			}
			if j < 0 {
				return false
			}
			a = na.Value
		}
		if seen[j] || !r.isParam(a, j) {
			return false
		}
		seen[j] = true
	}
	return true
}

// isSelfCall reports whether n calls the function being checked with the
// arguments it was given.
func (r *selfRecursion) isSelfCall(n ast.Node) bool {
	callee, args, ok := call(n)
	return ok && r.isSelfCallee(callee) && r.sameArgs(args)
}

// machineRendered reports whether the function is a std host type's Debug
// inspect, which the machine computes (internal/irbuild's machineImpls): its
// body may render its own receiver, as a std collection's equal may be `a ==
// b` (protocolErrors). `Type<T>`'s is `Debug.inspect(w)`, which spells the
// type the witness names as no Nomi body can.
func (r *selfRecursion) machineRendered() bool {
	_, host := r.recvDecl.(*ast.ExternType)
	return host && IsStdlibKey(r.fa.Origin) && r.iface != nil && r.iface.Name == "Debug" && r.name == "inspect"
}

// renderErrors applies the render rule to a Display `to_string` or Debug
// `inspect` implementation.
func (r *selfRecursion) renderErrors() []TypeError {
	if r.iface == nil || len(r.params) != 1 {
		return nil
	}
	var display bool
	switch {
	case r.iface.Name == "Display" && r.name == "to_string":
		display = true
	case r.iface.Name == "Debug" && r.name == "inspect":
	default:
		return nil
	}
	recv := r.params[0].Name
	dispatch := r.iface.Name + "." + r.name + "(" + recv + ")"
	var errs []TypeError
	report := func(line, col int, over ast.Node, form string, direct bool) {
		msg := fmt.Sprintf("%s calls %s, the function being defined, so it never returns", form, dispatch)
		if direct {
			msg = fmt.Sprintf("%s calls the function being defined with its own receiver, so it never returns", form)
		}
		e := TypeError{Line: line, Col: col, Message: msg, Code: RecursiveRenderCode}
		if sp, ok := spanOf(over); ok && sp.StartLine == line && sp.StartCol == col {
			e.EndLine, e.EndCol = sp.EndLine, sp.EndCol
		}
		if display {
			// Every type has a structural Debug, so inspecting the receiver
			// is the rendering that cannot recurse here.
			e = e.WithHint("Debug.inspect(" + recv + ") renders its fields")
		}
		errs = append(errs, e)
	}
	WalkNodes(r.body, func(n ast.Node) {
		switch x := n.(type) {
		case *ast.StringInterp:
			if !display {
				return
			}
			for _, part := range x.Parts {
				se, ok := part.(ast.StringExpr)
				if !ok || !r.isParam(se.Expr, 0) {
					continue
				}
				line, col := slotPosition(se)
				report(line, col, nil, `"${`+exprText(se.Expr)+`}"`, false)
			}
		case *ast.Dbg:
			if !display && x.Expr != nil && r.isParam(x.Expr, 0) {
				report(x.Line, x.Col, x, "dbg "+exprText(x.Expr), false)
			}
		case *ast.Call, *ast.Binary:
			callee, args, ok := call(x)
			if !ok || len(args) != 1 || !r.isParam(args[0], 0) {
				return
			}
			line, col := stmtStart(x)
			form := calleeText(callee) + "(" + exprText(args[0]) + ")"
			if r.isSelfCallee(callee) {
				report(line, col, x, form, true)
				return
			}
			if r.isStdIORender(callee, display) {
				report(line, col, x, form, false)
			}
		}
	})
	return errs
}

// protocolErrors applies the protocol rule to an Equatable `equal`,
// Comparable `compare` or Hashable `hash` implementation: comparing its own
// arguments with the operator that dispatches to it (`a == b` and `a != b`
// in `equal`, `a < b` and the other orderings in `compare`), or calling it
// through its interface or its type (`Equatable.equal?(a, b)`,
// `P.hash(p)`) with its own arguments, calls the function being defined
// with values it was given, which takes the same path again. Like the render
// rule it applies wherever the comparison appears in the body. Comparing a
// field, even one of the impl's own type (a tree's children), is legal.
func (r *selfRecursion) protocolErrors() []TypeError {
	if r.iface == nil || IsStdlibKey(r.fa.Origin) {
		// The stdlib's collections (`Set` is a struct there) compare in
		// the runtime, so their `equal` is `a == b`.
		return nil
	}
	switch r.recvDecl.(type) {
	case *ast.StructDef, *ast.EnumDef, *ast.TypeDef:
		// A declared type, whose `==` and orderings dispatch to its impls.
		// A host type's (`Int`, `List`) are the runtime's own, so its
		// `equal` may be `a == b`.
	default:
		return nil
	}
	var ops map[string]bool
	var verb, example string
	switch {
	case r.iface.Name == "Equatable" && r.name == "equal?" && len(r.params) == 2:
		ops = map[string]bool{"==": true, "!=": true}
		verb, example = "compare", "%s.field == %s.field"
	case r.iface.Name == "Comparable" && r.name == "compare" && len(r.params) == 2:
		ops = map[string]bool{"<": true, ">": true, "<=": true, ">=": true}
		verb, example = "compare", "Comparable.compare(%s.field, %s.field)"
	case r.iface.Name == "Hashable" && r.name == "hash" && len(r.params) == 1:
		verb, example = "hash", "Hashable.hash(%s.field)"
	default:
		return nil
	}
	typeName := strings.TrimSuffix(r.owner, "."+r.name)
	names := make([]any, len(r.params))
	for i, p := range r.params {
		names[i] = p.Name
	}
	hint := fmt.Sprintf("%s the fields instead (`%s`), or write `derive %s for %s`",
		verb, fmt.Sprintf(example, names...), r.iface.Name, typeName)
	isArg := func(n ast.Node) bool {
		for i := range r.params {
			if r.isParam(n, i) {
				return true
			}
		}
		return false
	}
	var errs []TypeError
	report := func(n ast.Node, form string) {
		line, col := stmtStart(n)
		e := TypeError{
			Line: line,
			Col:  col,
			Message: fmt.Sprintf("%s calls %s's `%s`, the function being defined, with its own arguments, so it calls itself forever",
				form, typeName, r.name),
			Code: RecursiveProtocolCode,
		}
		if sp, ok := spanOf(n); ok && sp.StartLine == line && sp.StartCol == col {
			e.EndLine, e.EndCol = sp.EndLine, sp.EndCol
		}
		errs = append(errs, e.WithHint(hint))
	}
	WalkNodes(r.body, func(n ast.Node) {
		switch x := n.(type) {
		case *ast.Binary:
			if ops[x.Op] && isArg(x.Left) && isArg(x.Right) {
				report(x, "`"+exprText(x.Left)+" "+x.Op+" "+exprText(x.Right)+"`")
				return
			}
		}
		switch n.(type) {
		case *ast.Call, *ast.Binary:
			callee, args, ok := call(n)
			if !ok || len(args) != len(r.params) || !r.isSelfCallee(callee) {
				return
			}
			texts := make([]string, len(args))
			for i, a := range args {
				if na, named := a.(*ast.NamedArg); named {
					a = na.Value
				}
				if !isArg(a) {
					return
				}
				texts[i] = exprText(a)
			}
			report(n, "`"+calleeText(unparen(callee))+"("+strings.Join(texts, ", ")+")`")
		}
	})
	return errs
}

// isStdIORender reports whether callee is the std/io function that renders
// its argument through the interface being implemented: `io.print` and
// `io.write` through Display, `io.inspect` through Debug.
func (r *selfRecursion) isStdIORender(callee ast.Node, display bool) bool {
	fa, ok := unparen(callee).(*ast.FieldAccess)
	if !ok || fa.Field == nil {
		return false
	}
	switch fa.Field.Name {
	case "print", "write":
		if !display {
			return false
		}
	case "inspect":
		if display {
			return false
		}
	default:
		return false
	}
	obj, ok := ast.QualifierIdent(fa.Object)
	if !ok {
		return false
	}
	s := r.ref(obj.Line, obj.Col)
	if s == nil || s.Kind != SymbolModule {
		return false
	}
	imp, ok := s.Node.(*ast.ImportStmt)
	if !ok || len(imp.Names) != 0 || len(imp.ModulePath) != 2 {
		return false
	}
	return identText(imp.ModulePath[0]) == "std" && identText(imp.ModulePath[1]) == "io"
}

func identText(n ast.Node) string {
	switch x := n.(type) {
	case *ast.Ident:
		return x.Name
	case *ast.TypeIdent:
		return x.Name
	}
	return ""
}

func exprText(n ast.Node) string {
	if s := identText(unparen(n)); s != "" {
		return s
	}
	return "..."
}

// mustRecurse reports whether every execution of n that does not fault
// reaches a qualifying self-call before n completes. tail is whether n's
// value is the function's result; clean is whether nothing before n on the
// current path may have called anything.
//
// A self-call outside tail position always qualifies: each one keeps its
// caller's frame, so the chain ends in a stack overflow. One in tail position
// qualifies only on a clean path, where the loop has no effect that could be
// its purpose.
func (r *selfRecursion) mustRecurse(n ast.Node, tail, clean bool) bool {
	if n == nil {
		return false
	}
	if r.isSelfCall(n) {
		return !tail || clean
	}
	switch x := n.(type) {
	case *ast.ExprStmt:
		return r.mustRecurse(x.Expr, tail, clean)
	case *ast.GroupedExpr:
		return r.mustRecurse(x.Expr, tail, clean)
	case *ast.Block:
		if x == nil {
			return false
		}
		for i, s := range x.Stmts {
			if r.mustRecurse(s, tail && i == len(x.Stmts)-1, clean) {
				return true
			}
			if r.mayExit(s) {
				return false
			}
			clean = clean && !r.mayCall(s)
		}
		return false
	case *ast.Binding:
		return r.mustRecurse(x.Value, false, clean)
	case *ast.PatternBinding:
		return r.mustRecurse(x.Value, false, clean)
	case *ast.With:
		return r.mustRecurse(x.Value, false, clean)
	case *ast.Return:
		return r.mustRecurse(x.Value, true, clean)
	case *ast.TryOp:
		return r.mustRecurse(x.Expr, false, clean)
	case *ast.Unwrap:
		return r.mustRecurse(x.Expr, false, clean)
	case *ast.Dbg:
		return r.mustRecurse(x.Expr, false, clean)
	case *ast.Then:
		return r.mustRecurse(x.Fn(), false, clean)
	case *ast.Tap:
		return r.mustRecurse(x.Fn(), false, clean)
	case *ast.Unary:
		return r.mustRecurse(x.Right, false, clean)
	case *ast.Is:
		return r.mustRecurse(x.Value, false, clean)
	case *ast.Ascription:
		return r.mustRecurse(x.Value, tail, clean)
	case *ast.FieldAccess:
		return r.mustRecurse(x.Object, false, clean)
	case *ast.NamedArg:
		return r.mustRecurse(x.Value, false, clean)
	case *ast.Call:
		if r.mustRecurse(x.Func, false, clean) {
			return true
		}
		return r.mustRecurseSeq(x.Args, clean && !r.mayCall(x.Func))
	case *ast.Binary:
		switch x.Op {
		case "and", "or":
			return r.mustRecurse(x.Left, false, clean)
		case "|>":
			if r.mustRecurse(x.Left, false, clean) {
				return true
			}
			if rc, ok := unparen(x.Right).(*ast.Call); ok && !r.mayExit(x.Left) {
				return r.mustRecurseSeq(rc.Args, clean && !r.mayCall(x.Left))
			}
			return false
		}
		return r.mustRecurseSeq([]ast.Node{x.Left, x.Right}, clean)
	case *ast.StringInterp:
		var parts []ast.Node
		for _, p := range x.Parts {
			if se, ok := p.(ast.StringExpr); ok {
				parts = append(parts, se.Expr)
			}
		}
		return r.mustRecurseSeq(parts, clean)
	case *ast.ListLit:
		return r.mustRecurseSeq(x.Operands(), clean)
	case *ast.TupleLit:
		return r.mustRecurseSeq(x.Items, clean)
	case *ast.If:
		if x.Else == nil {
			return false
		}
		if r.mustRecurse(x.Cond, false, clean) {
			return true
		}
		if r.mayExit(x.Cond) {
			return false
		}
		clean = clean && !r.mayCall(x.Cond)
		return r.mustRecurse(x.Then, tail, clean) && r.mustRecurse(x.Else, tail, clean)
	case *ast.Case:
		if len(x.Branches) == 0 {
			return false
		}
		if r.mustRecurse(x.Value, false, clean) {
			return true
		}
		if r.mayExit(x.Value) {
			return false
		}
		clean = clean && !r.mayCall(x.Value)
		for _, br := range x.Branches {
			if br.Guard != nil && (r.mayExit(br.Guard) || r.mayCall(br.Guard)) {
				if r.mayExit(br.Guard) {
					return false
				}
				clean = false
			}
		}
		for _, br := range x.Branches {
			if !r.mustRecurse(br.Body, tail, clean) {
				return false
			}
		}
		return true
	}
	return false
}

// mustRecurseSeq is mustRecurse over operands evaluated left to right, none
// in tail position.
func (r *selfRecursion) mustRecurseSeq(ns []ast.Node, clean bool) bool {
	for _, n := range ns {
		if r.mustRecurse(n, false, clean) {
			return true
		}
		if r.mayExit(n) {
			return false
		}
		clean = clean && !r.mayCall(n)
	}
	return false
}

// mayCall over-approximates whether evaluating n may call a function: any
// call, interpolation (Display), `dbg`, an operator or a pattern on a
// non-primitive operand (an operator impl), and every node kind not listed.
// Creating a lambda calls nothing.
func (r *selfRecursion) mayCall(n ast.Node) bool {
	if v, ok := r.calls[n]; ok {
		return v
	}
	v := r.mayCallUncached(n)
	if r.calls == nil {
		r.calls = map[ast.Node]bool{}
	}
	r.calls[n] = v
	return v
}

func (r *selfRecursion) mayCallUncached(n ast.Node) bool {
	r.walked++
	switch x := n.(type) {
	case nil:
		return false
	case *ast.Ident, *ast.TypeIdent, *ast.IntLit, *ast.FloatLit, *ast.DecimalLit, *ast.PercentLit,
		*ast.CodepointLit, *ast.StringLit, *ast.Lambda, *ast.Capture, *ast.FuncDef, *ast.Placeholder, *ast.PlaceholderParam:
		return false
	case *ast.ExprStmt:
		return r.mayCall(x.Expr)
	case *ast.GroupedExpr:
		return r.mayCall(x.Expr)
	case *ast.Binding:
		return r.mayCall(x.Value)
	case *ast.Return:
		return r.mayCall(x.Value)
	case *ast.FieldAccess:
		return r.mayCall(x.Object)
	case *ast.Unary:
		return !r.primitive(x.Right) || r.mayCall(x.Right)
	case *ast.Binary:
		if x.Op == "|>" {
			return true
		}
		if x.Op != "and" && x.Op != "or" && (!r.primitive(x.Left) || !r.primitive(x.Right)) {
			return true
		}
		return r.mayCall(x.Left) || r.mayCall(x.Right)
	case *ast.ListLit:
		return r.anyMayCall(x.Operands())
	case *ast.TupleLit:
		return r.anyMayCall(x.Items)
	case *ast.Block:
		if x == nil {
			return false
		}
		return r.anyMayCall(x.Stmts)
	case *ast.If:
		if x.CondPattern != nil {
			return true
		}
		return r.mayCall(x.Cond) || r.mayCall(x.Then) || (x.Else != nil && r.mayCall(x.Else))
	}
	return true
}

func (r *selfRecursion) anyMayCall(ns []ast.Node) bool {
	for _, n := range ns {
		if r.mayCall(n) {
			return true
		}
	}
	return false
}

// primitive reports whether the checker typed n as Int, Float, Byte, String
// or Bool, whose operators call no user code.
func (r *selfRecursion) primitive(n ast.Node) bool {
	t := r.fa.ExprTypes[n]
	for i := 0; i < 16; i++ {
		tv, ok := t.(*TypeVar)
		if !ok || tv.Resolved == nil {
			break
		}
		t = tv.Resolved
	}
	if t == nil {
		return false
	}
	if _, ok := t.(*PrimitiveType); ok {
		return true
	}
	return t == TypeBool
}

// mayExit over-approximates whether evaluating n may leave the function
// early without faulting: a `return`, a `??`, a binding's `else`, and
// every node kind not listed. A lambda or nested `fn` exits only itself.
func (r *selfRecursion) mayExit(n ast.Node) bool {
	if v, ok := r.exits[n]; ok {
		return v
	}
	v := r.mayExitUncached(n)
	if r.exits == nil {
		r.exits = map[ast.Node]bool{}
	}
	r.exits[n] = v
	return v
}

func (r *selfRecursion) mayExitUncached(n ast.Node) bool {
	r.walked++
	switch x := n.(type) {
	case nil:
		return false
	case *ast.Ident, *ast.TypeIdent, *ast.IntLit, *ast.FloatLit, *ast.DecimalLit, *ast.PercentLit,
		*ast.CodepointLit, *ast.StringLit, *ast.Lambda, *ast.Capture, *ast.FuncDef, *ast.Placeholder, *ast.PlaceholderParam:
		return false
	case *ast.Return, *ast.TryOp, *ast.Break, *ast.Continue:
		return true
	case *ast.ExprStmt:
		return r.mayExit(x.Expr)
	case *ast.GroupedExpr:
		return r.mayExit(x.Expr)
	case *ast.Binding:
		return r.mayExit(x.Value)
	case *ast.PatternBinding:
		return x.Else != nil || r.mayExit(x.Value)
	case *ast.Dbg:
		return r.mayExit(x.Expr)
	case *ast.Unwrap:
		return r.mayExit(x.Expr)
	case *ast.Then:
		return r.mayExit(x.Fn())
	case *ast.Tap:
		return r.mayExit(x.Fn())
	case *ast.FieldAccess:
		return r.mayExit(x.Object)
	case *ast.Unary:
		return r.mayExit(x.Right)
	case *ast.Is:
		return r.mayExit(x.Value)
	case *ast.Ascription:
		return r.mayExit(x.Value)
	case *ast.NamedArg:
		return r.mayExit(x.Value)
	case *ast.Binary:
		return r.mayExit(x.Left) || r.mayExit(x.Right)
	case *ast.Call:
		return r.mayExit(x.Func) || r.anyMayExit(x.Args)
	case *ast.StringInterp:
		for _, p := range x.Parts {
			if se, ok := p.(ast.StringExpr); ok && r.mayExit(se.Expr) {
				return true
			}
		}
		return false
	case *ast.ListLit:
		return r.anyMayExit(x.Operands())
	case *ast.TupleLit:
		return r.anyMayExit(x.Items)
	case *ast.Block:
		if x == nil {
			return false
		}
		return r.anyMayExit(x.Stmts)
	case *ast.If:
		return r.mayExit(x.Cond) || r.mayExit(x.Then) || (x.Else != nil && r.mayExit(x.Else))
	case *ast.Case:
		if r.mayExit(x.Value) {
			return true
		}
		for _, br := range x.Branches {
			if r.mayExit(br.Guard) || r.mayExit(br.Body) {
				return true
			}
		}
		return false
	}
	return true
}

func (r *selfRecursion) anyMayExit(ns []ast.Node) bool {
	for _, n := range ns {
		if r.mayExit(n) {
			return true
		}
	}
	return false
}
