package analysis

import (
	"cmp"
	"fmt"
	"slices"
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
// function itself with its own parameters before it can return, directly or
// through other functions that pass them on.
const UnconditionalRecursionCode = "unconditional-recursion"

// selfRecursion checks one function body for calls back into the function
// with the arguments it was given. Such a call repeats the call that is
// running, so a body that cannot avoid one never returns.
type selfRecursion struct {
	fa   *FileAnalysis
	file *fileRecursion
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
	// for an impl function, `Shape.area` for an interface's default, the bare
	// name otherwise.
	owner     string
	line, col int
	// certain is whether a call of the function runs this body. An `open`
	// default's call runs an implementor's own function when it writes one.
	certain bool
	// origin is whether the rule reports the function for calling itself.
	// A default with no `self` parameter is chosen by its call's context,
	// which a call in its body may give differently.
	origin bool
	// state and facts are the function's summary (summary).
	state summaryState
	facts *factSet
	// calls and exits remember mayCall's and mayExit's answer per node.
	// mustCall asks both of every operand it passes, and each answer
	// walks the operand's whole subtree, so without them a chain of n
	// operators (`"a" + "a" + …`) or n nested `if`s took n² steps.
	calls, exits map[ast.Node]bool
	// walked counts the nodes mayCall and mayExit computed an answer for.
	walked int
}

// checkSelfRecursion runs the rules over fn, a function the checker has just
// checked. impl is the block fn is an item of, or nil.
//
// The render rule is an error in a Display `to_string` or Debug `inspect`:
// rendering the receiver itself (`"${foo}"`, `Display.to_string(foo)`,
// `io.print(foo)`, `dbg foo`, ...) calls the function being defined with the
// value it was given. It applies wherever the rendering appears in the body,
// conditional or not: the recursive call receives the same value and takes
// the same path.
//
// The unconditional rule runs once the file is checked
// (fileRecursion.report), over every function given to it.
func (c *checker) checkSelfRecursion(fn *ast.FuncDef, impl *ast.ImplBlock) {
	if fn == nil || fn.Body == nil || fn.AutoSynth || IsSynthesizedLine(fn.Line) {
		return
	}
	r := &selfRecursion{fa: c.fa, decl: fn, name: fn.Name, params: fn.Params, body: fn.Body,
		owner: fn.Name, line: fn.Line, col: fn.Col, certain: true, origin: true}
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
	c.recursionFile().add(r)
}

// checkDefaultRecursion gives the unconditional rule m, a default body of
// the interface iface. A call of m on its own receiver reaches this body
// whether or not m is `open`: the body runs only for a receiver whose type
// does not write m, and the same receiver dispatches the same way again.
// A call of a final default from another function runs its body too; one
// of an `open` default may run an implementor's own function. A default
// with no parameter of type `self` is chosen by its call's expected type,
// which another call may give differently, so it is not reported for
// calling itself, and an `open` one is left out.
func (c *checker) checkDefaultRecursion(iface *ast.InterfaceDef, it *InterfaceType, m *ast.InterfaceMethod) {
	if m.Body == nil || IsSynthesizedLine(m.Line) {
		return
	}
	receiver := hasSelfParam(it, m.Name)
	if m.Open && !receiver {
		return
	}
	c.recursionFile().add(&selfRecursion{fa: c.fa, decl: m, name: m.Name, params: m.Params, body: m.Body,
		owner: iface.Name + "." + m.Name, line: m.Line, col: m.Col, certain: !m.Open, origin: receiver})
}

func (c *checker) recursionFile() *fileRecursion {
	if c.recursion == nil {
		c.recursion = &fileRecursion{funcs: map[ast.Node]*selfRecursion{}}
	}
	return c.recursion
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

// fileRecursion is the unconditional rule over one file: every function
// the file's check walked, by declaration, and each one's summary of the
// calls it makes on every path. A cycle may cross only this file's
// functions, whose references and types the checker has recorded.
type fileRecursion struct {
	funcs map[ast.Node]*selfRecursion
	order []*selfRecursion
	// work counts the nodes the rule walks and the facts it carries.
	// Past budget, when the cost test sets one, it panics.
	work, budget int
}

func (f *fileRecursion) add(r *selfRecursion) {
	if f.funcs[r.decl] != nil {
		return
	}
	r.file = f
	f.funcs[r.decl] = r
	f.order = append(f.order, r)
}

func (f *fileRecursion) count() {
	f.work++
	if f.budget > 0 && f.work > f.budget {
		panic(fmt.Sprintf("the unconditional-recursion rule did more than %d steps", f.budget))
	}
}

// report is the rule's errors. A function whose summary holds a call of
// itself with its own parameters never returns. When the call comes back
// through other functions, the cycle is reported once, at its first
// function in source order, or at the `open` default it starts from.
//
// The rule is conservative: a call in tail position counts only when
// nothing before it on its path calls anything, because a tail call does
// not grow the stack and an effect before it can make the loop a
// deliberate one. That holds at each function of a cycle.
func (f *fileRecursion) report() []TypeError {
	if f == nil {
		return nil
	}
	funcs := slices.Clone(f.order)
	slices.SortStableFunc(funcs, func(a, b *selfRecursion) int {
		return cmp.Or(cmp.Compare(a.line, b.line), cmp.Compare(a.col, b.col))
	})
	reported := map[*selfRecursion]bool{}
	var errs []TypeError
	for _, r := range funcs {
		if !r.origin {
			continue
		}
		via, ok := r.summary().has(callFact{callee: r, args: identityArgs(len(r.params))})
		if !ok {
			continue
		}
		cycle := []*selfRecursion{r}
		for via.through != nil && len(cycle) <= len(funcs) {
			cycle = append(cycle, via.through)
			via, _ = via.through.summary().has(via.fact)
		}
		// Every function after r in the cycle is certain to run its body
		// when called. r itself may be an `open` default, which loops only
		// when its own body is running, so the cycle starts there.
		first := 0
		for i, m := range cycle {
			if r.certain && (m.line < cycle[first].line || m.line == cycle[first].line && m.col < cycle[first].col) {
				first = i
			}
		}
		cycle = append(cycle[first:], cycle[:first]...)
		if reported[cycle[0]] {
			continue
		}
		reported[cycle[0]] = true
		errs = append(errs, cycleError(cycle))
	}
	return errs
}

// cycleError is the error for a cycle of calls that returns to its first
// function with the arguments it was given.
func cycleError(cycle []*selfRecursion) TypeError {
	r := cycle[0]
	e := TypeError{Line: r.line, Col: r.col, Code: UnconditionalRecursionCode}
	if len(cycle) == 1 {
		names := make([]string, len(r.params))
		for i, p := range r.params {
			names[i] = p.Name
		}
		e.Message = fmt.Sprintf(
			"every path through %s calls %s(%s) with the arguments it was given, so it never returns",
			r.name, r.owner, strings.Join(names, ", "))
		return e
	}
	var b strings.Builder
	b.WriteString(r.owner)
	for i, m := range cycle[1:] {
		if i > 0 {
			b.WriteString(", which")
		}
		b.WriteString(" calls " + m.owner)
	}
	b.WriteString(", which calls " + r.owner + " with the same arguments, so ")
	if len(cycle) == 2 {
		b.WriteString("neither returns")
	} else {
		b.WriteString("none of them returns")
	}
	e.Message = b.String()
	return e.WithHint("give one of them a path that returns without the call, or change an argument on the way")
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
	return i >= 0 && r.paramIndex(expr) == i
}

// paramIndex is the index of the function's parameter that expr is, named
// directly or through a chain of plain bindings of it, or -1.
func (r *selfRecursion) paramIndex(expr ast.Node) int {
	for depth := 0; depth < 16; depth++ {
		id, ok := unparen(expr).(*ast.Ident)
		if !ok {
			return -1
		}
		s := r.ref(id.Line, id.Col)
		if s == nil {
			return -1
		}
		switch s.Kind {
		case SymbolParam:
			if s.Node != r.decl {
				return -1
			}
			for i, p := range r.params {
				if p.Destructure == nil && p.Name != "" && !ast.IsDiscardName(p.Name) && p.Name == s.Name {
					return i
				}
			}
			return -1
		case SymbolBinding:
			b, ok := s.Node.(*ast.Binding)
			if !ok || b.Name != s.Name || b.Value == nil {
				return -1
			}
			expr = b.Value
		default:
			return -1
		}
	}
	return -1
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

// calleeOf is the function of this file a callee names, through the
// checker's references, or nil.
func (r *selfRecursion) calleeOf(callee ast.Node) *selfRecursion {
	if r.isSelfCallee(callee) {
		return r
	}
	var s *Symbol
	switch x := unparen(callee).(type) {
	case *ast.Ident:
		s = r.ref(x.Line, x.Col)
	case *ast.FieldAccess:
		if x.Field != nil {
			s = r.ref(x.Field.Line, x.Field.Col)
		}
	}
	if s == nil || (s.Kind != SymbolFunction && s.Kind != SymbolInterfaceMethod) {
		return nil
	}
	return r.file.funcs[s.Node]
}

// passedArgs is how args pass r's parameters to callee's: for each of
// callee's parameters in order, a rune holding the index of the parameter
// of r it is given, in its own position or by its own name. ok is false
// when some parameter of callee is given anything else or left to its
// default.
func (r *selfRecursion) passedArgs(callee *selfRecursion, args []ast.Node) (string, bool) {
	if len(args) != len(callee.params) {
		return "", false
	}
	slots := make([]rune, len(args))
	seen := make([]bool, len(args))
	for i, a := range args {
		j := i
		if na, ok := a.(*ast.NamedArg); ok {
			j = -1
			for k, p := range callee.params {
				if p.Name == na.Name {
					j = k
				}
			}
			if j < 0 {
				return "", false
			}
			a = na.Value
		}
		k := r.paramIndex(a)
		if seen[j] || k < 0 {
			return "", false
		}
		slots[j], seen[j] = rune(k), true
	}
	return string(slots), true
}

// callOfParams is the call n makes when it calls a function of this file
// passing only r's parameters.
func (r *selfRecursion) callOfParams(n ast.Node) (callFact, bool) {
	fn, args, ok := call(n)
	if !ok {
		return callFact{}, false
	}
	callee := r.calleeOf(fn)
	if callee == nil {
		return callFact{}, false
	}
	passed, ok := r.passedArgs(callee, args)
	return callFact{callee: callee, args: passed}, ok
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

// callFact is a call a function makes on every path: of callee, with
// callee's parameter j given the caller's parameter args[j] (passedArgs).
type callFact struct {
	callee *selfRecursion
	args   string
}

// factVia says where a fact came from: a call in the function's own body
// when through is nil, else the fact `fact` of through's summary, reached
// by a call of through.
type factVia struct {
	through *selfRecursion
	fact    callFact
}

// factSet is a set of call facts in the order they were found.
type factSet struct {
	order []callFact
	via   map[callFact]factVia
}

func (s *factSet) add(f callFact, v factVia) {
	if _, ok := s.via[f]; ok {
		return
	}
	if s.via == nil {
		s.via = map[callFact]factVia{}
	}
	s.via[f] = v
	s.order = append(s.order, f)
}

func (s *factSet) has(f callFact) (factVia, bool) {
	if s == nil {
		return factVia{}, false
	}
	v, ok := s.via[f]
	return v, ok
}

// common is the facts of s that t holds too.
func (s *factSet) common(t *factSet) *factSet {
	out := &factSet{}
	for _, f := range s.order {
		if _, ok := t.via[f]; ok {
			out.add(f, s.via[f])
		}
	}
	return out
}

func (s *factSet) addAll(t *factSet) {
	for _, f := range t.order {
		s.add(f, t.via[f])
	}
}

func identityArgs(n int) string {
	slots := make([]rune, n)
	for i := range slots {
		slots[i] = rune(i)
	}
	return string(slots)
}

// composeArgs is inner, a fact of a callee's in terms of its parameters, in
// terms of the caller's parameters that outer passes it.
func composeArgs(outer, inner string) string {
	o := []rune(outer)
	in := []rune(inner)
	for j, k := range in {
		in[j] = o[k]
	}
	return string(in)
}

type summaryState uint8

const (
	unsummarized summaryState = iota
	summarizing
	summarized
)

// summary is the calls r makes on every path that pass only its
// parameters to functions of this file: the calls in its body, and the
// calls each certain callee's summary makes, in terms of r's parameters.
// It is computed once. A function whose summary is being computed, because
// a cycle reached it again, answers with none, so each body is walked once
// and a cycle is seen from the first of its functions the walk reaches. A
// summary drops its calls of other functions already summarized: only the
// function a call names reads a fact about it, from its own summary, and
// one already summarized never reads another's again. What is left is the
// calls of the functions still being summarized and of `open` defaults,
// which no call summarizes, so a chain of calls carries no facts along it.
func (r *selfRecursion) summary() *factSet {
	switch r.state {
	case summarizing:
		return nil
	case summarized:
		return r.facts
	}
	r.state = summarizing
	facts := &factSet{}
	r.mustCall(r.body, true, true, facts)
	kept := &factSet{}
	for _, f := range facts.order {
		r.file.count()
		if f.callee == r || f.callee.state != summarized {
			kept.add(f, facts.via[f])
		}
	}
	r.facts, r.state = kept, summarized
	return kept
}

// addCall adds a call of f.callee to facts, and, when that call is certain
// to run the callee's body, the calls its summary makes.
func (r *selfRecursion) addCall(f callFact, facts *factSet) {
	facts.add(f, factVia{})
	if !f.callee.certain {
		return
	}
	sum := f.callee.summary()
	if sum == nil {
		return
	}
	for _, g := range sum.order {
		r.file.count()
		facts.add(callFact{callee: g.callee, args: composeArgs(f.args, g.args)}, factVia{through: f.callee, fact: g})
	}
}

// mustCall adds to facts the calls of this file's functions, passing only
// r's parameters, that every execution of n that does not fault reaches
// before n completes. tail is whether n's value is the function's result;
// clean is whether nothing before n on the current path may have called
// anything.
//
// A call outside tail position always counts: each one keeps its caller's
// frame, so a chain of them ends in a stack overflow. One in tail position
// counts only on a clean path, where the loop has no effect that could be
// its purpose.
func (r *selfRecursion) mustCall(n ast.Node, tail, clean bool, facts *factSet) {
	if n == nil {
		return
	}
	r.file.count()
	if f, ok := r.callOfParams(n); ok {
		if !tail || clean {
			r.addCall(f, facts)
		}
		return
	}
	switch x := n.(type) {
	case *ast.ExprStmt:
		r.mustCall(x.Expr, tail, clean, facts)
	case *ast.GroupedExpr:
		r.mustCall(x.Expr, tail, clean, facts)
	case *ast.Block:
		if x == nil {
			return
		}
		for i, s := range x.Stmts {
			r.mustCall(s, tail && i == len(x.Stmts)-1, clean, facts)
			if r.mayExit(s) {
				return
			}
			clean = clean && !r.mayCall(s)
		}
	case *ast.Binding:
		r.mustCall(x.Value, false, clean, facts)
	case *ast.PatternBinding:
		r.mustCall(x.Value, false, clean, facts)
	case *ast.With:
		r.mustCall(x.Value, false, clean, facts)
	case *ast.Return:
		r.mustCall(x.Value, true, clean, facts)
	case *ast.TryOp:
		r.mustCall(x.Expr, false, clean, facts)
	case *ast.Unwrap:
		r.mustCall(x.Expr, false, clean, facts)
	case *ast.Dbg:
		r.mustCall(x.Expr, false, clean, facts)
	case *ast.Then:
		r.mustCall(x.Fn(), false, clean, facts)
	case *ast.Tap:
		r.mustCall(x.Fn(), false, clean, facts)
	case *ast.Unary:
		r.mustCall(x.Right, false, clean, facts)
	case *ast.Is:
		r.mustCall(x.Value, false, clean, facts)
	case *ast.Ascription:
		r.mustCall(x.Value, tail, clean, facts)
	case *ast.FieldAccess:
		r.mustCall(x.Object, false, clean, facts)
	case *ast.NamedArg:
		r.mustCall(x.Value, false, clean, facts)
	case *ast.Call:
		r.mustCall(x.Func, false, clean, facts)
		if r.mayExit(x.Func) {
			return
		}
		r.mustCallSeq(x.Args, clean && !r.mayCall(x.Func), facts)
	case *ast.Binary:
		switch x.Op {
		case "and", "or":
			r.mustCall(x.Left, false, clean, facts)
			return
		case "|>":
			r.mustCall(x.Left, false, clean, facts)
			if rc, ok := unparen(x.Right).(*ast.Call); ok && !r.mayExit(x.Left) {
				r.mustCallSeq(rc.Args, clean && !r.mayCall(x.Left), facts)
			}
			return
		}
		r.mustCallSeq([]ast.Node{x.Left, x.Right}, clean, facts)
	case *ast.StringInterp:
		var parts []ast.Node
		for _, p := range x.Parts {
			if se, ok := p.(ast.StringExpr); ok {
				parts = append(parts, se.Expr)
			}
		}
		r.mustCallSeq(parts, clean, facts)
	case *ast.ListLit:
		r.mustCallSeq(x.Operands(), clean, facts)
	case *ast.TupleLit:
		r.mustCallSeq(x.Items, clean, facts)
	case *ast.If:
		if x.Else == nil {
			return
		}
		r.mustCall(x.Cond, false, clean, facts)
		if r.mayExit(x.Cond) {
			return
		}
		clean = clean && !r.mayCall(x.Cond)
		then := &factSet{}
		r.mustCall(x.Then, tail, clean, then)
		if len(then.order) == 0 {
			return
		}
		els := &factSet{}
		r.mustCall(x.Else, tail, clean, els)
		facts.addAll(then.common(els))
	case *ast.Case:
		if len(x.Branches) == 0 {
			return
		}
		r.mustCall(x.Value, false, clean, facts)
		if r.mayExit(x.Value) {
			return
		}
		clean = clean && !r.mayCall(x.Value)
		for _, br := range x.Branches {
			if br.Guard != nil && (r.mayExit(br.Guard) || r.mayCall(br.Guard)) {
				if r.mayExit(br.Guard) {
					return
				}
				clean = false
			}
		}
		var common *factSet
		for _, br := range x.Branches {
			arm := &factSet{}
			r.mustCall(br.Body, tail, clean, arm)
			if common == nil {
				common = arm
			} else {
				common = common.common(arm)
			}
			if len(common.order) == 0 {
				return
			}
		}
		facts.addAll(common)
	}
}

// mustCallSeq is mustCall over operands evaluated left to right, none in
// tail position.
func (r *selfRecursion) mustCallSeq(ns []ast.Node, clean bool, facts *factSet) {
	for _, n := range ns {
		r.mustCall(n, false, clean, facts)
		if r.mayExit(n) {
			return
		}
		clean = clean && !r.mayCall(n)
	}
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
// early without faulting: a `return`, a `try`, a binding's `else`, and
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
