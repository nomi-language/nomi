package parser

import (
	"reflect"
	"sync"

	"github.com/nomi-language/nomi/internal/ast"
)

// The slot rule (spec §5, *Partial Application*). A slot is a place an
// expression stands on its own: a call's argument, positional or named, a
// struct or tuple literal's field or element, a collection literal's
// element, key or value, an interpolation's hole, the value of a binding, a
// `return`, a default or an `assert`, a subject, an operand of `and`, `or`
// and `|>`, a call's callee, and a statement. A placeholder `&N` turns the
// whole expression in the innermost slot that properly contains it into a
// function (ast.PlaceholderFunc), whose parameter N it is. An operator's, a
// range's and a field read's operands and the inside of parentheses are no
// slot, so a placeholder there reaches past them: `&1 * 2 + 1` is one
// function.
//
// A placeholder that is a whole slot by itself does not make that slot a
// function. In an argument slot (a call's argument, a struct literal's
// field, a tuple literal's element) it reaches the next slot out:
// `#Point{x: &1, y: 0}` is a function wherever it stands, and so is
// `Int.max(&1, 0)`. Anywhere else a whole placeholder (`x = &1`, `[&1]`,
// `"${&1}"`, `(&1)`) is left for the checker to report.
//
// Two forms stay the Call they are, with their placeholders as arguments,
// for the checker and the builder to read as they always have. A call
// whose placeholders are its own arguments, numbered `&1`, `&2`, ... in the
// order they are written, each once, is a partial application, which takes
// the callee's parameter types, names and defaults (`add(1, &1)`,
// `connect(&1, port: &2)`). And a pipe stage whose placeholders are its own
// arguments is the stage the piped value fills (`x |> divide(100, &1)`),
// which the checker holds to one `&1`. A call's callee is a slot, so
// `f(2, &1)(4)` builds the partial and calls it.

// bindPlaceholders applies the slot rule to every statement of a file.
func bindPlaceholders(stmts []ast.Node) {
	for i, s := range stmts {
		if holdsPlaceholder(s) {
			stmts[i] = boundary(s)
		}
	}
}

// holdsPlaceholder reports whether a placeholder stands anywhere under n,
// so that a statement with none is not walked again.
func holdsPlaceholder(n ast.Node) bool {
	found := false
	ast.Inspect(n, func(m ast.Node) bool {
		if _, ok := m.(*ast.PlaceholderParam); ok {
			found = true
		}
		return !found
	})
	return found
}

// hole is a placeholder that leaves the expression it was met in, with the
// way to write another node in its place.
type hole struct {
	ph  *ast.PlaceholderParam
	set func(ast.Node)
}

// boundary binds a slot no placeholder crosses and answers the expression
// to store there.
func boundary(n ast.Node) ast.Node {
	if isNil(n) {
		return n
	}
	if _, whole := n.(*ast.PlaceholderParam); whole {
		return n
	}
	return closeOver(n, expr(n))
}

// argument binds the argument slot at p and answers the placeholder it
// passes to the slot around it, a whole one.
func argument(p *ast.Node) []hole {
	if ph, whole := (*p).(*ast.PlaceholderParam); whole {
		return []hole{{ph: ph, set: func(n ast.Node) { *p = n }}}
	}
	*p = closeOver(*p, expr(*p))
	return nil
}

// operand walks a position that is no slot, at p.
func operand(p *ast.Node) []hole {
	if ph, whole := (*p).(*ast.PlaceholderParam); whole {
		return []hole{{ph: ph, set: func(n ast.Node) { *p = n }}}
	}
	return expr(*p)
}

// closeOver makes n, a slot's whole expression, the function of the
// placeholders that reached it. A partial application stays the call it
// is, its placeholders open arguments.
func closeOver(n ast.Node, holes []hole) ast.Node {
	if len(holes) == 0 {
		return n
	}
	if partialCall(n, holes) {
		openArgs(holes)
		return n
	}
	line, col := n.LineNum(), 0
	if sp, ok := n.(ast.HasSpan); ok && !sp.GetSpan().IsZero() {
		line, col = sp.GetSpan().StartLine, sp.GetSpan().StartCol
	}
	return &ast.PlaceholderFunc{Expr: n, Line: line, Col: col}
}

// openArgs writes each of holes as the open argument (ast.Placeholder) a
// partial application or a pipe stage reads.
func openArgs(holes []hole) {
	for _, h := range holes {
		h.set(&ast.Placeholder{TriviaCarrier: h.ph.TriviaCarrier, SpanCarrier: h.ph.SpanCarrier, N: h.ph.N, Line: h.ph.Line, Col: h.ph.Col})
	}
}

// partialCall reports whether n is a call whose placeholders (holes) are
// its own arguments, numbered from 1 in the order they are written.
func partialCall(n ast.Node, holes []hole) bool {
	if !ownArguments(n, holes) {
		return false
	}
	for i, h := range holes {
		if h.ph.N != i+1 {
			return false
		}
	}
	return true
}

// ownArguments reports whether n is a call each of whose holes is one of
// its own arguments.
func ownArguments(n ast.Node, holes []hole) bool {
	for g, grouped := n.(*ast.GroupedExpr); grouped; g, grouped = n.(*ast.GroupedExpr) {
		// Parentheses are no slot: `(add(&1, &2))` is the partial.
		n = g.Expr
	}
	call, ok := n.(*ast.Call)
	if !ok {
		return false
	}
	for _, h := range holes {
		own := false
		for _, a := range call.Args {
			if na, named := a.(*ast.NamedArg); named {
				a = na.Value
			}
			if a == ast.Node(h.ph) {
				own = true
			}
		}
		if !own {
			return false
		}
	}
	return true
}

// stage binds a pipe's stage: a call whose placeholders are its own
// arguments stays the call the piped value fills.
func stage(n ast.Node) ast.Node {
	if isNil(n) {
		return n
	}
	if _, whole := n.(*ast.PlaceholderParam); whole {
		return n
	}
	if try, ok := n.(*ast.TryOp); ok && !isNil(try.Expr) {
		// `x |> try f(&1)`: the stage is the call `try` unwraps.
		try.Expr = stage(try.Expr)
		return n
	}
	holes := expr(n)
	if len(holes) > 0 && ownArguments(n, holes) {
		openArgs(holes)
		return n
	}
	return closeOver(n, holes)
}

// expr binds the slots inside n and answers the placeholders that leave it.
func expr(n ast.Node) []hole {
	switch v := n.(type) {
	case nil, *ast.Placeholder, *ast.PlaceholderParam, *ast.PlaceholderFunc:
		return nil
	case *ast.Binary:
		switch v.Op {
		case "and", "or":
			v.Left, v.Right = boundary(v.Left), boundary(v.Right)
			return nil
		case "|>":
			v.Left, v.Right = boundary(v.Left), stage(v.Right)
			return nil
		}
		return append(operand(&v.Left), operand(&v.Right)...)
	case *ast.Unary:
		return operand(&v.Right)
	case *ast.RangeLit:
		return append(operand(&v.Start), operand(&v.End)...)
	case *ast.GroupedExpr:
		if _, whole := v.Expr.(*ast.PlaceholderParam); whole {
			// `(&1)` is no argument.
			return nil
		}
		return operand(&v.Expr)
	case *ast.FieldAccess:
		if isNil(v.Object) {
			return nil
		}
		return operand(&v.Object)
	case *ast.Call:
		v.Func = boundary(v.Func)
		var out []hole
		for i := range v.Args {
			if na, named := v.Args[i].(*ast.NamedArg); named {
				out = append(out, argument(&na.Value)...)
				continue
			}
			out = append(out, argument(&v.Args[i])...)
		}
		return out
	case *ast.StructLit:
		if v.Spread != nil {
			// An update's fields and its base are slots of their own.
			v.Spread = boundary(v.Spread)
			for i := range v.Fields {
				v.Fields[i].Value = boundary(v.Fields[i].Value)
			}
			return nil
		}
		var out []hole
		for i := range v.Fields {
			out = append(out, argument(&v.Fields[i].Value)...)
		}
		return out
	case *ast.TupleLit:
		if v.TypeName != nil {
			for i := range v.Items {
				v.Items[i] = boundary(v.Items[i])
			}
			return nil
		}
		var out []hole
		for i := range v.Items {
			out = append(out, argument(&v.Items[i])...)
		}
		return out
	}
	rewriteChildren(n)
	return nil
}

// rewriteChildren binds every node directly under n as a slot, storing the
// function a slot becomes where the field holds any node.
func rewriteChildren(n ast.Node) {
	v := reflect.ValueOf(n)
	if v.Kind() != reflect.Pointer || v.IsNil() || v.Elem().Kind() != reflect.Struct {
		return
	}
	rewriteFields(v.Elem())
}

func rewriteFields(v reflect.Value) {
	t := v.Type()
	for i := range v.NumField() {
		if f := t.Field(i); f.IsExported() && mayHoldNode(f.Type) {
			rewriteValue(v.Field(i))
		}
	}
}

func rewriteValue(v reflect.Value) {
	switch v.Kind() {
	case reflect.Interface:
		if v.IsNil() {
			return
		}
		inner := v.Elem()
		if node, ok := v.Interface().(ast.Node); ok && inner.Kind() == reflect.Pointer {
			if inner.IsNil() {
				return
			}
			if r := boundary(node); r != node && v.CanSet() && reflect.TypeOf(r).AssignableTo(v.Type()) {
				v.Set(reflect.ValueOf(r))
			}
			return
		}
		if inner.Kind() == reflect.Struct && mayHoldNode(inner.Type()) {
			// A part held by value (an interpolation's StringExpr).
			cp := reflect.New(inner.Type()).Elem()
			cp.Set(inner)
			rewriteFields(cp)
			if v.CanSet() {
				v.Set(cp)
			}
		}
	case reflect.Pointer:
		if v.IsNil() {
			return
		}
		if node, ok := v.Interface().(ast.Node); ok {
			// A field of one node type (`Body *Block`) holds a node that
			// is no argument, so it never becomes a function in place.
			boundary(node)
			return
		}
		rewriteValue(v.Elem())
	case reflect.Struct:
		if v.CanAddr() {
			if node, ok := v.Addr().Interface().(ast.Node); ok {
				boundary(node)
				return
			}
		}
		rewriteFields(v)
	case reflect.Slice, reflect.Array:
		for i := range v.Len() {
			rewriteValue(v.Index(i))
		}
	}
}

var (
	nodeIface = reflect.TypeFor[ast.Node]()
	holdsMu   sync.Mutex
	holds     = map[reflect.Type]bool{}
)

// mayHoldNode reports whether a value of type t can hold a node, so that
// names, positions and trivia are never walked.
func mayHoldNode(t reflect.Type) bool {
	holdsMu.Lock()
	defer holdsMu.Unlock()
	return mayHoldNodeLocked(t, map[reflect.Type]bool{})
}

func mayHoldNodeLocked(t reflect.Type, visiting map[reflect.Type]bool) bool {
	if v, ok := holds[t]; ok {
		return v
	}
	if visiting[t] {
		// A type that holds itself: answered by its other fields, and
		// walked if it is met again.
		return true
	}
	visiting[t] = true
	var out bool
	switch t.Kind() {
	case reflect.Interface:
		out = t == nodeIface || nodeIface.Implements(t) || t.NumMethod() > 0
	case reflect.Pointer:
		out = t.Implements(nodeIface) || mayHoldNodeLocked(t.Elem(), visiting)
	case reflect.Slice, reflect.Array:
		out = mayHoldNodeLocked(t.Elem(), visiting)
	case reflect.Struct:
		for i := range t.NumField() {
			if f := t.Field(i); f.IsExported() && mayHoldNodeLocked(f.Type, visiting) {
				out = true
				break
			}
		}
	}
	delete(visiting, t)
	holds[t] = out
	return out
}

func isNil(n ast.Node) bool {
	if n == nil {
		return true
	}
	v := reflect.ValueOf(n)
	return v.Kind() == reflect.Pointer && v.IsNil()
}
