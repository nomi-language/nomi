package irbuild

import (
	"strconv"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// placeholderFunc lowers a placeholder function (`&1 > 2`, `&1 * 2 + 1`,
// `#Point{x: &1, y: 0}`, `Int.max(&1, 0) + 1`; ast.PlaceholderFunc) as
// partialApplication lowers a partial call: what is written beside the
// placeholders is evaluated now, in the order it is written, and the result
// is the lambda the partial's is, whose body is the expression with every
// placeholder filled.
//
// What is written beside the placeholders is each largest part of the
// expression with none in it, an operand or an argument on the way to one
// (placeholderWritten); a callee is not one, and is read where the body
// calls it. The body is the expression itself, so it lowers as the same
// expression written in full would, with what the checker recorded for it.
// While it lowers, holeSubst reads each `&N` as the lambda's parameter N and
// each evaluated part as the binding that holds it, which the lambda
// captures as it captures any local. A part that reads the same wherever it
// is lowered (a literal, a name, a lambda; placeholderOperandStays) stays
// in the body.
func (bl *irScalarBuilder) placeholderFunc(t *ast.PlaceholderFunc) (ir.Temp, kind, bool, bool) {
	no := func(why string) (ir.Temp, kind, bool, bool) {
		irDeclineNote(why)
		return ir.NoTemp, kindInvalid, false, false
	}
	if bl.g.fa == nil {
		return no("a placeholder function with no analysis")
	}
	ft, _ := analysis.ResolveTypeVar(bl.g.srcFA().ExprTypes[t]).(*analysis.FuncType)
	holes := t.Holes()
	if ft == nil || len(holes) == 0 {
		return no("a placeholder function the checker gave no function type")
	}
	for _, h := range holes {
		if h.N < 1 || h.N > len(ft.Params) {
			return no("a placeholder past the arity the checker gave its function")
		}
	}
	kinds := make([]kind, len(ft.Params))
	for i, p := range ft.Params {
		kinds[i] = bl.g.project(p)
		if !irCallableValueKind(kinds[i]) && kinds[i] != kindUnit {
			return no("a placeholder function's parameter outside the domain: " + kinds[i].nomi())
		}
	}
	subst := map[ast.Node]string{}
	open := make(map[ast.Node]bool, len(holes))
	for _, h := range holes {
		open[h] = true
	}
	for i, operand := range placeholderWritten(t.Expr, open) {
		if placeholderOperandStays(operand) {
			continue
		}
		var v ir.Temp
		var k kind
		var ok bool
		if want := bl.g.project(bl.g.srcFA().ExprTypes[operand]); irCallableValueKind(want) {
			v, k, _, ok = bl.lowerWant(operand, want)
		} else {
			v, k, _, ok = bl.lower(operand)
		}
		if !ok {
			return ir.NoTemp, kindInvalid, false, false
		}
		name := "%partial" + strconv.Itoa(t.Line) + "." + strconv.Itoa(t.Col) + "." + strconv.Itoa(i)
		bl.patternBinding(operand, name, v, k)
		subst[operand] = name
	}
	lam := &ast.Lambda{Line: t.Line, Col: t.Col, EndLine: t.Line, EndCol: t.Col}
	// The parameters are the checker's function type's, by number: `&N`
	// reads parameter N, a parameter no `&N` names is taken and ignored,
	// and one `&N` may be read several times. A struct literal's
	// placeholders are called by their fields' names, as the checker names
	// them (placeholderFuncNames); any other's by none.
	slots := partialSlots{kinds: kinds, names: make([]string, len(kinds))}
	if params := analysis.PlaceholderFuncNames(t); len(params) == len(kinds) {
		for i, p := range params {
			slots.names[i] = p.Name
		}
	}
	for i := range kinds {
		name := "%open" + strconv.Itoa(t.Line) + "." + strconv.Itoa(t.Col) + "." + strconv.Itoa(i+1)
		lam.Params = append(lam.Params, ast.Param{Name: name, Line: t.Line, Col: t.Col})
	}
	for _, h := range holes {
		subst[h] = lam.Params[h.N-1].Name
	}
	lam.Body = &ast.Block{Line: t.Line, Col: t.Col, Stmts: []ast.Node{t.Expr}}
	if bl.partialOpen == nil {
		bl.partialOpen = map[*ast.Lambda]partialSlots{}
	}
	bl.partialOpen[lam] = slots
	defer delete(bl.partialOpen, lam)
	if bl.g.holeSubst == nil {
		bl.g.holeSubst = map[ast.Node]string{}
	}
	for n, name := range subst {
		bl.g.holeSubst[n] = name
	}
	defer func() {
		for n := range subst {
			delete(bl.g.holeSubst, n)
		}
	}()
	return bl.lambda(lam)
}

// placeholderWritten is what is written beside a placeholder function's
// placeholders (open) in n, in the order it is written: each largest part with no
// `_` in it, met on the way to a `_` through an operand, a parenthesized
// expression, a field read's receiver, a call's argument or a literal's
// field or element.
func placeholderWritten(n ast.Node, open map[ast.Node]bool) []ast.Node {
	if isNilNode(n) || open[n] {
		return nil
	}
	holds := false
	ast.Inspect(n, func(m ast.Node) bool {
		if open[m] {
			holds = true
		}
		return !holds
	})
	if !holds {
		return []ast.Node{n}
	}
	var out []ast.Node
	add := func(ns ...ast.Node) {
		for _, c := range ns {
			out = append(out, placeholderWritten(c, open)...)
		}
	}
	switch v := n.(type) {
	case *ast.Binary:
		add(v.Left, v.Right)
	case *ast.Unary:
		add(v.Right)
	case *ast.RangeLit:
		add(v.Start, v.End)
	case *ast.GroupedExpr:
		add(v.Expr)
	case *ast.FieldAccess:
		add(v.Object)
	case *ast.Call:
		for _, a := range v.Args {
			if na, named := a.(*ast.NamedArg); named {
				a = na.Value
			}
			add(a)
		}
	case *ast.StructLit:
		for _, f := range v.Fields {
			add(f.Value)
		}
	case *ast.TupleLit:
		add(v.Items...)
	}
	return out
}

// holeRead is n, or the name a placeholder function's body reads it as
// while that body lowers (holeSubst).
func (g *gen) holeRead(n ast.Node) ast.Node {
	if name, ok := g.holeSubst[n]; ok {
		line, col := nodePos(n)
		return &ast.Ident{Name: name, Line: line, Col: col}
	}
	return n
}

// placeholderOperandStays reports whether a placeholder function's written
// operand is lowered in its body rather than evaluated when the function is
// made: one that runs nothing and reads the same at either place. A name
// reads the value it holds where the function is made, since a closure
// captures by value.
func placeholderOperandStays(n ast.Node) bool {
	switch v := n.(type) {
	case *ast.IntLit, *ast.FloatLit, *ast.DecimalLit, *ast.CodepointLit, *ast.StringLit,
		*ast.Ident, *ast.TypeIdent, *ast.DotVariant, *ast.Lambda, *ast.FieldAccessor:
		return true
	case *ast.GroupedExpr:
		return placeholderOperandStays(v.Expr)
	case *ast.Unary:
		return irClosedLiteral(v)
	case *ast.ListLit:
		return len(v.Items) == 0 && v.TypeName == nil
	case *ast.MapLit:
		return len(v.Entries) == 0 && v.TypeName == nil && v.Spread == nil
	case *ast.SetLit:
		return len(v.Items) == 0 && v.TypeName == nil && v.Spread == nil
	case *ast.VectorLit:
		return len(v.Items) == 0 && v.TypeName == nil && v.Spread == nil
	}
	return false
}
