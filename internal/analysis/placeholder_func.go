package analysis

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
)

// A placeholder function is the whole expression in the innermost slot
// that properly contains a placeholder `&N` (ast.PlaceholderFunc, the
// parser's slot rule): `&1 > 2`, `&1 * 2 + 1`, `#Point{x: &1, y: 0}`,
// `Int.max(&1, 0) + 1`, `&2 - &1`. Each `&N` (ast.PlaceholderParam) is its
// parameter N (spec §5, *Partial Application*).
//
// The function type its position expects fixes its arity and its
// parameters' types, as it gives an unannotated lambda's (checkLambdaExpecting):
// a call's parameter, an annotated binding, a field of function type. Each
// `&N` names one of those parameters; one no `&N` names is ignored, and one
// `&N` may stand several times. With no function type expected, nothing
// gives a placeholder its type and it is the error a lambda gives. A
// partial application (`add(1, &1)`) is no placeholder function: it is the
// call, which takes its parameters from the callee.

// checkPlaceholderFunc types n against expected and answers the function's
// type. The expression is checked with each `&N` read as parameter N
// (funcHoles), against the expected function's result.
func (c *checker) checkPlaceholderFunc(n *ast.PlaceholderFunc, expected Type) Type {
	holes := n.Holes()
	maxN := 0
	for _, h := range holes {
		maxN = max(maxN, h.N)
		c.fa.recordPlaceholder(h.Line, h.Col, h.N)
	}
	ft, isFunc := resolveTypeVar(expected).(*FuncType)
	var params []Type
	var ret Type
	unknown := false
	errsBefore := len(c.errors)
	if c.funcHoles == nil {
		c.funcHoles = map[*ast.PlaceholderParam]Type{}
	}
	if isFunc {
		// A callee type parameter nothing has solved yet (`U` in
		// `Iter.map(xs, &1 * 2)`) is solved by the body, as for a lambda.
		open := map[*TypeParam_]Type{}
		params = make([]Type, len(ft.Params))
		for i, p := range ft.Params {
			params[i] = c.openUnsolvedCalleeParams(p, open)
		}
		ret = Substitute(ft.Return, open)
		reported := map[int]bool{}
		for _, h := range holes {
			if h.N <= len(params) {
				c.funcHoles[h] = params[h.N-1]
				continue
			}
			c.funcHoles[h] = nil
			if !reported[h.N] {
				reported[h.N] = true
				c.reportBeyondArity(n, h, len(params))
			}
		}
	} else {
		switch resolveTypeVar(expected).(type) {
		case nil, *TypeVar, *TypeParam_:
			unknown = true
		}
		params = make([]Type, maxN)
		for _, h := range holes {
			c.funcHoles[h] = nil
		}
	}
	body := c.checkNodeExpecting(n.Expr, lambdaTailExpected(ret))
	if unknown {
		if !c.funcOperands[n] {
			c.reportUninferredHoles(n, holes, body)
		}
		// The parameters have no type, so neither has the function: a use
		// of it draws no follow-on mismatch.
		return nil
	}
	if !isFunc {
		if c.funcOperands[n] {
			// An operand of `and` or `or`: the operator reports the
			// function it meets (placeholderOperands).
			return nil
		}
		// A type expected here that is not a function's (`n: Int = &1 + 1`)
		// is the mismatch the position reports, as for a lambda.
		return &FuncType{Params: params, Return: body}
	}
	if body == nil {
		if len(c.errors) > errsBefore {
			return nil
		}
		body = TypeUnit
	}
	if ft.Return != nil && ContainsTypeParam(body) {
		if _, bodyIsTP := body.(*TypeParam_); !bodyIsTP {
			subs := map[*TypeParam_]Type{}
			_ = c.unifyInto(ft.Return, body, subs)
			if len(subs) > 0 {
				body = Substitute(body, subs)
			}
		}
	}
	return &FuncType{Params: params, Return: body}
}

// reportBeyondArity is the error for a placeholder `&N` past the arity of
// the function expected where n stands: "`Iter.map` passes one argument;
// `&2` names a second".
func (c *checker) reportBeyondArity(n *ast.PlaceholderFunc, h *ast.PlaceholderParam, arity int) {
	takes := "the function expected here takes " + countWord(arity, "argument")
	if call, ok := c.argumentHolder(n).(*ast.Call); ok {
		if callee := calleeText(call.Func); callee != "" {
			takes = "`" + callee + "` passes " + countWord(arity, "argument")
		}
	}
	c.report(errAt(h, fmt.Sprintf("%s; `&%d` names a %s", takes, h.N, ordinalWord(h.N))).
		WithHint("a placeholder `&N` is parameter N of the function the slot around it forms, and the function expected there fixes how many it has"))
}

// countWord is n things in words: "no argument", "one argument", "2
// arguments".
func countWord(n int, thing string) string {
	switch n {
	case 0:
		return "no " + thing
	case 1:
		return "one " + thing
	case 2:
		return "two " + thing + "s"
	case 3:
		return "three " + thing + "s"
	}
	return fmt.Sprintf("%d %ss", n, thing)
}

// ordinalWord spells n as an ordinal: first, second, ..., 11th.
func ordinalWord(n int) string {
	words := []string{"first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth"}
	if n >= 1 && n <= len(words) {
		return words[n-1]
	}
	return fmt.Sprintf("%dth", n)
}

// checkPlaceholderParam is the type of a placeholder: the parameter of the
// placeholder function around it it stands for. One no function claims (a
// whole binding's value, collection element or interpolation) has none.
func (c *checker) checkPlaceholderParam(n *ast.PlaceholderParam) Type {
	ty, ok := c.funcHoles[n]
	if !ok {
		c.report(errAt(n, fmt.Sprintf("`&%d` names no function's parameter here", n.N)).WithHint(placeholderAloneHint))
	}
	return ty
}

// placeholderAloneHint says where a placeholder forms a function.
const placeholderAloneHint = "a placeholder forms a function of the innermost argument or other slot around it, as in `Iter.map(xs, &1 * 2)`; alone as a binding's value, a collection element, an interpolation or in parentheses it forms none, so write a lambda"

// checkDiscardRead reports `_` read as a value. `_` is a discard name; a
// placeholder is written `&N`. When the `_` is an argument of a call (as a
// partial application wrote it), the help writes the call with each of its
// `_`s numbered, once, at the first.
func (c *checker) checkDiscardRead(n *ast.Ident) Type {
	if c.discardsReported[n] {
		return nil
	}
	hint := "a placeholder is written `&1`, as in `Iter.map(xs, &1 * 2)`"
	if call := c.discardHolder(n); call != nil {
		var holes []ast.Node
		for _, a := range call.Args {
			if na, named := a.(*ast.NamedArg); named {
				a = na.Value
			}
			if id, ok := a.(*ast.Ident); ok && id.Name == "_" {
				holes = append(holes, id)
			}
		}
		stage := c.isPipeStage(call)
		names := make([]string, len(holes))
		for i := range holes {
			names[i] = fmt.Sprintf("&%d", i+1)
			if stage {
				names[i] = "&1"
			}
			if id := holes[i].(*ast.Ident); id != n {
				if c.discardsReported == nil {
					c.discardsReported = map[*ast.Ident]bool{}
				}
				c.discardsReported[id] = true
			}
		}
		written := renderWithHoles(call, holes, names)
		switch {
		case len(holes) == 1:
			hint = "a placeholder is written `&1`: `" + written + "`"
		case stage:
			hint = "the piped value fills each `&1`: `" + written + "`"
		default:
			hint = "number the placeholders `&1`, `&2`, ... in the order they are written: `" + written + "`"
		}
	}
	c.report(errAt(n, "`_` is a discard name, not a value").WithHint(hint))
	return nil
}

// isPipeStage reports whether call is the stage of a pipe the checker is
// inside (exprStack).
func (c *checker) isPipeStage(call *ast.Call) bool {
	for _, n := range c.exprStack {
		if b, ok := n.(*ast.Binary); ok && b.Op == "|>" && b.Right == ast.Node(call) {
			return true
		}
	}
	return false
}

// discardHolder is the call whose argument the `_` n is, when the checker
// reached n through it (exprStack).
func (c *checker) discardHolder(n *ast.Ident) *ast.Call {
	for i := len(c.exprStack) - 1; i >= 0; i-- {
		switch p := c.exprStack[i].(type) {
		case *ast.Ident:
			if p == n {
				continue
			}
			return nil
		case *ast.NamedArg:
			continue
		case *ast.Call:
			if ownsArg(p, n) {
				return p
			}
			return nil
		case *ast.Binary:
			// A pipe checks its stage's arguments itself.
			if call, ok := p.Right.(*ast.Call); ok && p.Op == "|>" && ownsArg(call, n) {
				return call
			}
			return nil
		default:
			return nil
		}
	}
	return nil
}

// ownsArg reports whether n is one of call's arguments, positional or
// named.
func ownsArg(call *ast.Call, n ast.Node) bool {
	for _, a := range call.Args {
		if na, named := a.(*ast.NamedArg); named {
			a = na.Value
		}
		if a == n {
			return true
		}
	}
	return false
}

// placeholderFuncParams is the parameter list of the function n makes, by
// which a call of it bound to a name may name its arguments: a struct
// literal whose placeholders are its whole fields, each `&N` once, takes
// the fields' names (`mk(x: 3)` after `mk: (Int) -> Point = #Point{x: &1,
// y: 0}`). Any other placeholder function has no names to be called by. A
// field's default is the literal's, which fills a field the literal leaves
// out, so no parameter has one: a call passes every argument.
func placeholderFuncParams(n *ast.PlaceholderFunc) []ast.Param {
	return placeholderFuncNames(n.Expr, n.Holes())
}

// PlaceholderFuncNames is placeholderFuncParams, for the IR builder.
func PlaceholderFuncNames(n *ast.PlaceholderFunc) []ast.Param { return placeholderFuncParams(n) }

// placeholderFuncNames is placeholderFuncParams over the expression and
// its holes, nil when they have no names.
func placeholderFuncNames(expr ast.Node, holes []*ast.PlaceholderParam) []ast.Param {
	lit, ok := expr.(*ast.StructLit)
	if !ok || len(holes) == 0 {
		return nil
	}
	params := make([]ast.Param, len(holes))
	seen := 0
	for _, f := range lit.Fields {
		if ph, open := f.Value.(*ast.PlaceholderParam); open {
			if ph.N > len(params) || params[ph.N-1].Name != "" {
				return nil
			}
			params[ph.N-1] = ast.Param{Name: f.Name, Line: ph.Line, Col: ph.Col}
			seen++
		}
	}
	if seen != len(holes) {
		// A placeholder deeper in a field (`#Point{x: &1 + 1, y: &2}`), or
		// one standing twice, has no name, so neither has any.
		return nil
	}
	return params
}

// holeNumber is the parameter a placeholder names: an `&N`'s N, either
// kind.
func holeNumber(h ast.Node) int {
	switch v := h.(type) {
	case *ast.PlaceholderParam:
		return v.N
	case *ast.Placeholder:
		return v.N
	}
	return 0
}

// numberedNames names a lambda's parameters for holes inside scope: one
// name per parameter number up to the highest, and for each hole the name
// of the parameter it is.
func numberedNames(scope ast.Node, holes []ast.Node) (params, perHole []string) {
	maxN := 0
	for _, h := range holes {
		maxN = max(maxN, holeNumber(h))
	}
	params = holeNames(scope, maxN)
	perHole = make([]string, len(holes))
	for i, h := range holes {
		if n := holeNumber(h); n >= 1 && n <= len(params) {
			perHole[i] = params[n-1]
		}
	}
	return params, perHole
}

// reportUninferredHoles is the error for a placeholder function nothing
// gives a type to (`f = &1 > 2`), at its first placeholder. It names the
// function type to annotate the binding with, as far as the expression
// says it, and the lambda to write instead.
func (c *checker) reportUninferredHoles(n *ast.PlaceholderFunc, holes []*ast.PlaceholderParam, body Type) {
	if len(holes) == 0 {
		return
	}
	nodes := holesOf(holes)
	params, perHole := numberedNames(n.Expr, nodes)
	paramTys := make([]string, len(params))
	for i := range paramTys {
		paramTys[i] = "T"
		if len(params) > 1 {
			paramTys[i] = fmt.Sprintf("T%d", i+1)
		}
	}
	for _, h := range holes {
		// A struct literal's field or a call's parameter says what it is.
		if t := c.fa.ExpectedTypes[h]; t != nil && !containsTypeVar(t) && !ContainsTypeParam(t) {
			paramTys[h.N-1] = c.typef("%s", t)
		}
	}
	if b, ok := n.Expr.(*ast.Binary); ok && len(holes) == 1 {
		// `&1 > 2`: the other operand's type is the placeholder's.
		if other := b.Right; b.Left == ast.Node(holes[0]) || b.Right == ast.Node(holes[0]) {
			if other == ast.Node(holes[0]) {
				other = b.Left
			}
			if t := c.fa.ExprTypes[other]; t != nil && !containsTypeVar(t) && !ContainsTypeParam(t) {
				paramTys[holes[0].N-1] = c.typef("%s", t)
			}
		}
	}
	result := "R"
	if body != nil && !containsTypeVar(body) && !ContainsTypeParam(body) && !(paramTys[0] == "T" && isArithmeticOp(n.Expr)) {
		result = c.typef("%s", body)
	}
	src := format.RenderNode(n.Expr)
	annotated := make([]string, len(params))
	for i, name := range params {
		annotated[i] = name + ": " + paramTys[i]
	}
	lambda := "fn " + strings.Join(annotated, ", ") + " -> " + renderWithHoles(n.Expr, nodes, perHole)
	e := errAt(holes[0], "cannot infer type for `&"+fmt.Sprint(holes[0].N)+"` in `"+src+"`")
	if outer := c.argumentHolder(n); outer != nil {
		// `Some(&1 + 1)`: the placeholder makes the argument `&1 + 1` the
		// function, and a function of the whole call is the likelier
		// intent.
		e = e.WithHint(fmt.Sprintf("a placeholder forms a function of the innermost argument or other slot around it, here `%s`; for a function of `%s`, write `fn %s -> %s`",
			src, format.RenderNode(outer), strings.Join(params, ", "), renderWithHoles(outer, nodes, perHole)))
	} else {
		e = e.WithHint(fmt.Sprintf("annotate the binding with the function's type, as in `f: (%s) -> %s = %s`, or write a lambda with an annotated parameter, as in `%s`; a later use of the function does not give it one",
			strings.Join(paramTys, ", "), result, src, lambda))
	}
	c.report(e)
}

// argumentHolder is the call or literal n is an argument or element of,
// when the checker reached n through it (exprStack), or nil.
func (c *checker) argumentHolder(n *ast.PlaceholderFunc) ast.Node {
	for i := len(c.exprStack) - 1; i >= 0; i-- {
		switch p := c.exprStack[i].(type) {
		case *ast.PlaceholderFunc:
			if p == n {
				continue
			}
			return nil
		case *ast.NamedArg, *ast.GroupedExpr:
			continue
		case *ast.Call:
			for _, a := range p.Args {
				if na, named := a.(*ast.NamedArg); named {
					a = na.Value
				}
				if ungroupExpr(a) == ast.Node(n) {
					return p
				}
			}
			return nil
		case *ast.Binary:
			// A pipe checks its stage's arguments itself.
			if call, ok := p.Right.(*ast.Call); ok && p.Op == "|>" {
				for _, a := range call.Args {
					if na, named := a.(*ast.NamedArg); named {
						a = na.Value
					}
					if ungroupExpr(a) == ast.Node(n) {
						return call
					}
				}
			}
			return nil
		case *ast.StructLit:
			for _, f := range p.Fields {
				if ungroupExpr(f.Value) == ast.Node(n) {
					return p
				}
			}
			return nil
		case *ast.TupleLit, *ast.ListLit, *ast.VectorLit, *ast.SetLit:
			var items []ast.Node
			switch l := p.(type) {
			case *ast.TupleLit:
				items = l.Items
			case *ast.ListLit:
				items = l.Items
			case *ast.VectorLit:
				items = l.Items
			case *ast.SetLit:
				items = l.Items
			}
			for _, item := range items {
				if ungroupExpr(item) == ast.Node(n) {
					return p
				}
			}
			return nil
		default:
			return nil
		}
	}
	return nil
}

// isArithmeticOp reports whether n is an arithmetic operator, whose result
// type is its operands' only for the stdlib's own impls.
func isArithmeticOp(n ast.Node) bool {
	b, ok := n.(*ast.Binary)
	if !ok {
		return false
	}
	switch b.Op {
	case "+", "-", "*", "/", "%":
		return true
	}
	return false
}

// rejectLogicalHoles reports a placeholder that is a whole operand of `and`
// or `or`. Neither is a call: the right operand runs only when the left
// does not decide the answer, so an operand is a slot of its own, and a
// placeholder alone there forms no function. It reports whether it
// reported one.
func (c *checker) rejectLogicalHoles(n *ast.Binary) bool {
	if n.Op != "and" && n.Op != "or" {
		return false
	}
	var holes []ast.Node
	for _, side := range []ast.Node{n.Left, n.Right} {
		if ph, ok := side.(*ast.PlaceholderParam); ok {
			holes = append(holes, ph)
			// Reported here, once; the placeholder itself is then not
			// reported again.
			if c.funcHoles == nil {
				c.funcHoles = map[*ast.PlaceholderParam]Type{}
			}
			c.funcHoles[ph] = nil
		}
	}
	if len(holes) == 0 {
		return false
	}
	params, perHole := numberedNames(n, holes)
	c.report(errAt(holes[0], fmt.Sprintf("`&%d` cannot stand for an operand of `%s`, which is not a call", holeNumber(holes[0]), n.Op)).
		WithHint(fmt.Sprintf("`%s` runs its right operand only when the left does not decide the answer; write a lambda: `fn %s -> %s`",
			n.Op, strings.Join(params, ", "), renderWithHoles(n, holes, perHole))))
	return true
}

// placeholderOperands is run before an operator op checks its operands
// and answers what to run after. An operand of `and` or `or` is a slot, so
// a `_` inside one (`_ > 2` in `_ > 2 and ready`, `f(_)` in `f(_) or
// done`) makes only that operand a function: the operator then meets a
// function, which is its ordinary error. Its help says to write the lambda
// the author most likely meant, and a placeholder function there is not
// also reported for having no type.
func (c *checker) placeholderOperands(op ast.Node, operands ...ast.Node) func() {
	var funcs []ast.Node
	for _, operand := range operands {
		switch v := ungroupExpr(operand).(type) {
		case *ast.PlaceholderFunc:
			if c.funcOperands == nil {
				c.funcOperands = map[*ast.PlaceholderFunc]bool{}
			}
			c.funcOperands[v] = true
			funcs = append(funcs, v)
		case *ast.Call:
			if callHasPlaceholder(v.Args) {
				funcs = append(funcs, v)
			}
		}
	}
	if len(funcs) == 0 {
		return func() {}
	}
	errsBefore := len(c.errors)
	return func() {
		var holes []ast.Node
		for _, f := range funcs {
			holes = append(holes, operandHoles(f)...)
		}
		params, perHole := numberedNames(op, holes)
		hint := fmt.Sprintf("`%s` is a function of its placeholders, since `%s` takes its operands as slots of their own; to make the whole expression one, write a lambda: `fn %s -> %s`",
			format.RenderNode(ungroupExpr(funcs[0])), operatorText(op), strings.Join(params, ", "), renderWithHoles(op, holes, perHole))
		line, col := nodeLineCol(op)
		reported := false
		for i := errsBefore; i < len(c.errors); i++ {
			if e := c.errors[i]; e.Line == line && e.Col == col || e.Line == line && e.Col == 1 {
				c.errors[i] = e.WithHint(hint)
				reported = true
			}
		}
		if reported {
			return
		}
		// A placeholder function with no type meets the operator as a
		// value of no type, which the operator does not report.
		for _, f := range funcs {
			if pf, ok := f.(*ast.PlaceholderFunc); ok && c.fa.ExprTypes[pf] == nil {
				c.report(errAt(pf, fmt.Sprintf("`%s` is a function here, and `%s` does not take one", format.RenderNode(pf), operatorText(op))).WithHint(hint))
				return
			}
		}
	}
}

// operatorText is how a diagnostic names op: `+`, `-x`'s `-`, `..`.
func operatorText(op ast.Node) string {
	switch v := op.(type) {
	case *ast.Binary:
		return v.Op
	case *ast.Unary:
		return v.Op
	case *ast.RangeLit:
		if v.Inclusive {
			return "..="
		}
		return ".."
	}
	return ""
}

// operandHoles is the placeholders of a placeholder function or a partial call, in
// the order they are written.
func operandHoles(n ast.Node) []ast.Node {
	switch v := n.(type) {
	case *ast.PlaceholderFunc:
		return holesOf(v.Holes())
	case *ast.Call:
		var out []ast.Node
		for _, a := range v.Args {
			if na, ok := a.(*ast.NamedArg); ok {
				a = na.Value
			}
			if ph, ok := a.(*ast.Placeholder); ok {
				out = append(out, ph)
			}
		}
		return out
	}
	return nil
}

// holesOf is holes as nodes.
func holesOf(holes []*ast.PlaceholderParam) []ast.Node {
	out := make([]ast.Node, len(holes))
	for i, h := range holes {
		out[i] = h
	}
	return out
}

// holeNames is a parameter name for each of count placeholders in n, none of them
// a name n reads: `x` for one, `a`, `b`, ... for several.
func holeNames(n ast.Node, count int) []string {
	used := map[string]bool{}
	ast.Inspect(n, func(m ast.Node) bool {
		if id, ok := m.(*ast.Ident); ok {
			used[id.Name] = true
		}
		return true
	})
	pool := []string{"x", "y", "z", "v", "w"}
	if count > 1 {
		pool = []string{"a", "b", "c", "d", "e", "f", "g", "h"}
	}
	var out []string
	for _, name := range pool {
		if len(out) == count {
			break
		}
		if !used[name] {
			out = append(out, name)
		}
	}
	for i := 1; len(out) < count; i++ {
		if name := fmt.Sprintf("x%d", i); !used[name] {
			out = append(out, name)
		}
	}
	return out
}

// renderWithHoles is n as the formatter writes it, with each of holes (a
// Placeholder or a PlaceholderParam) written as the name at its index.
func renderWithHoles(n ast.Node, holes []ast.Node, names []string) string {
	byHole := make(map[ast.Node]string, len(holes))
	for i, h := range holes {
		if i < len(names) {
			byHole[h] = names[i]
		}
	}
	return format.RenderNode(replaceHoles(n, byHole))
}

// replaceHoles is a copy of n with each `&1` in names written as its name. It
// copies only the nodes on the way to a `_`.
func replaceHoles(n ast.Node, names map[ast.Node]string) ast.Node {
	switch v := n.(type) {
	case *ast.Placeholder:
		if name, ok := names[v]; ok {
			return &ast.Ident{Name: name, Line: v.Line, Col: v.Col}
		}
	case *ast.PlaceholderParam:
		if name, ok := names[v]; ok {
			return &ast.Ident{Name: name, Line: v.Line, Col: v.Col}
		}
	case *ast.Ident:
		if name, ok := names[v]; ok {
			return &ast.Ident{Name: name, Line: v.Line, Col: v.Col}
		}
	case *ast.PlaceholderFunc:
		return replaceHoles(v.Expr, names)
	case *ast.GroupedExpr:
		cp := *v
		cp.Expr = replaceHoles(v.Expr, names)
		return &cp
	case *ast.Binary:
		cp := *v
		cp.Left, cp.Right = replaceHoles(v.Left, names), replaceHoles(v.Right, names)
		return &cp
	case *ast.Unary:
		cp := *v
		cp.Right = replaceHoles(v.Right, names)
		return &cp
	case *ast.RangeLit:
		cp := *v
		cp.Start, cp.End = replaceHoles(v.Start, names), replaceHoles(v.End, names)
		return &cp
	case *ast.FieldAccess:
		cp := *v
		cp.Object = replaceHoles(v.Object, names)
		return &cp
	case *ast.StructLit:
		cp := *v
		cp.Fields = make([]ast.StructFieldVal, len(v.Fields))
		for i, f := range v.Fields {
			f.Value = replaceHoles(f.Value, names)
			cp.Fields[i] = f
		}
		return &cp
	case *ast.TupleLit:
		cp := *v
		cp.Items = make([]ast.Node, len(v.Items))
		for i, item := range v.Items {
			cp.Items[i] = replaceHoles(item, names)
		}
		return &cp
	case *ast.NamedArg:
		cp := *v
		cp.Value = replaceHoles(v.Value, names)
		return &cp
	case *ast.Call:
		cp := *v
		cp.Args = make([]ast.Node, len(v.Args))
		for i, a := range v.Args {
			cp.Args[i] = replaceHoles(a, names)
		}
		return &cp
	}
	return n
}

// checkStageHoles holds a pipe stage's placeholders to the one value a
// pipe passes: the stage is the function its `&1` makes, applied to the
// piped value, so every placeholder of it is `&1`, which the piped value
// fills wherever it stands.
func (c *checker) checkStageHoles(call *ast.Call) {
	for _, a := range call.Args {
		if na, named := a.(*ast.NamedArg); named {
			a = na.Value
		}
		if ph, ok := a.(*ast.Placeholder); ok && ph.N != 1 {
			c.report(errAt(ph, fmt.Sprintf("a pipe stage passes one argument, the piped value; `&%d` names a %s", ph.N, ordinalWord(ph.N))).
				WithHint("write `&1` wherever the piped value goes"))
		}
	}
}

// recordPlaceholder notes the placeholder `&n` at line and col for the
// semantic tokens (FileAnalysis.Placeholders).
func (fa *FileAnalysis) recordPlaceholder(line, col, n int) {
	if fa == nil || line <= 0 || IsSynthesizedLine(line) {
		return
	}
	if fa.Placeholders == nil {
		fa.Placeholders = map[Pos]int{}
	}
	fa.Placeholders[Pos{Line: line, Col: col}] = 1 + len(fmt.Sprint(n))
}
