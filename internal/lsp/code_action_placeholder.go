package lsp

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// "Use a placeholder" rewrites a lambda as the placeholder function it
// says (spec §5, *Partial Application*; style rule 31): `fn s -> s > 50`
// becomes `&1 > 50`, `fn l -> Set.contains?(letters, l)` becomes
// `Set.contains?(letters, &1)`. "Write as a lambda" is the way back: a
// placeholder function or a partial call becomes `fn x -> ...`, each
// parameter named for the callee's parameter it fills, else `x`, `y`, ...
//
// lambdaPlaceholder decides which lambdas the first applies to, and the
// placeholder sweep of the repository used the same function. A lambda
// qualifies when
//
//   - it has one parameter, or two, each a plain name with no annotation
//     and no default;
//   - its body is one expression, not a block: a call, an operator other
//     than `and`, `or` and `|>`, or a struct or tuple literal;
//   - each parameter stands in that expression exactly once, as a whole
//     argument, operand or field, in the order the parameters are written;
//   - everything else the expression holds is a name, a literal, a field
//     read or an operator over those. A placeholder function evaluates
//     those parts once, when it is made, where the lambda evaluates them
//     at each call, so a part that calls anything would run a different
//     number of times;
//   - it stands in a slot (an argument, a field, a tuple element, a
//     binding's value, a return, a body's result) where the checker
//     expected a function type of its arity, which gives `&N` its type;
//   - for a call, each parameter's type is the one the callee's parameter
//     declares, up to the callee's own type parameters: a partial call
//     takes the callee's parameter types, so a lambda over a List passed
//     where the callee takes an Iter keeps its lambda.
//
// Both rewrites need an expected function type, so a lambda bound with no
// annotation, whose parameter only its body types, keeps its form.

// placeholderRewrite is one lambda's placeholder form: the byte range of
// the lambda's text and the text that replaces it.
type placeholderRewrite struct {
	start, end int
	text       string
}

// placeholderUse is a lambda parameter's one read in the body.
type placeholderUse struct {
	param int
	id    *ast.Ident
	// pun marks a punned struct field, `#Point{x}`, whose one token is
	// both the field's label and the read.
	pun bool
}

// lambdaPlaceholder answers the placeholder form of l. When l does not
// qualify it answers why: notPlaceholderShape when the style rule keeps
// the lambda for its shape (a pattern, two steps, two uses, a field read,
// a seed), else what the position or the other arguments lack.
func (r *refactorRequest) lambdaPlaceholder(l *ast.Lambda) (placeholderRewrite, string) {
	var none placeholderRewrite
	if len(l.Params) == 0 || len(l.Params) > 2 || l.Body == nil || l.Body.EndLine != 0 || len(l.Body.Stmts) != 1 {
		return none, notPlaceholderShape
	}
	names := map[string]int{}
	for i, p := range l.Params {
		if p.Name == "" || strings.HasPrefix(p.Name, "_") || p.Destructure != nil || p.TypeAnnotation != nil || p.Default != nil {
			return none, notPlaceholderShape
		}
		if _, dup := names[p.Name]; dup {
			return none, notPlaceholderShape
		}
		names[p.Name] = i
	}
	stmt, ok := l.Body.Stmts[0].(*ast.ExprStmt)
	if !ok || stmt.Expr == nil {
		return none, notPlaceholderShape
	}
	body := stmt.Expr
	var operands []ast.Node
	var callee ast.Node
	switch e := body.(type) {
	case *ast.Call:
		if len(e.TypeArgs) > 0 || !isCalleeName(e.Func) {
			return none, notPlaceholderShape
		}
		callee = e.Func
		for _, a := range e.Args {
			if na, ok := a.(*ast.NamedArg); ok {
				operands = append(operands, na.Value)
				continue
			}
			operands = append(operands, a)
		}
	case *ast.Binary:
		switch e.Op {
		case "and", "or", "|>":
			return none, notPlaceholderShape
		}
		operands = []ast.Node{e.Left, e.Right}
	case *ast.Unary:
		operands = []ast.Node{e.Right}
	case *ast.StructLit:
		if e.Spread != nil {
			return none, notPlaceholderShape
		}
		for _, f := range e.Fields {
			operands = append(operands, f.Value)
		}
	case *ast.TupleLit:
		operands = e.Items
	default:
		return none, notPlaceholderShape
	}
	if callee != nil && mentions(callee, names) {
		return none, notPlaceholderShape
	}
	var uses []placeholderUse
	settled := true
	for _, op := range operands {
		if id, ok := op.(*ast.Ident); ok {
			if i, isParam := names[id.Name]; isParam {
				uses = append(uses, placeholderUse{param: i, id: id})
				continue
			}
		}
		if mentions(op, names) {
			return none, notPlaceholderShape
		}
		settled = settled && settledValue(op)
	}
	if len(uses) != len(l.Params) {
		return none, notPlaceholderShape
	}
	for i, u := range uses {
		if u.param != i {
			return none, notPlaceholderShape
		}
	}
	if !r.isFunctionSlot(l) {
		return none, "it does not stand in a slot"
	}
	ft, ok := analysis.ResolveTypeVar(r.fa.ExpectedTypes[l]).(*analysis.FuncType)
	if !ok || len(ft.Params) != len(l.Params) {
		return none, "no function type is expected where it stands"
	}
	if !settled {
		return none, "another part of the body calls something, which a placeholder function would run once"
	}
	if sl, ok := body.(*ast.StructLit); ok {
		for i := range uses {
			for _, f := range sl.Fields {
				if f.Value == uses[i].id && f.Line == uses[i].id.Line && f.Col == uses[i].id.Col {
					uses[i].pun = true
				}
			}
		}
	}
	if _, isCall := body.(*ast.Call); isCall {
		for _, u := range uses {
			if !r.fillsDeclaredType(u.id) {
				return none, "the call converts the parameter to the type the callee declares"
			}
		}
	}
	return r.placeholderText(l, uses)
}

// notPlaceholderShape is lambdaPlaceholder's answer for a lambda the
// style rule keeps for its shape.
const notPlaceholderShape = "the rule keeps its shape"

// placeholderText is the rewrite of l to its body with each use written
// `&N`.
func (r *refactorRequest) placeholderText(l *ast.Lambda, uses []placeholderUse) (placeholderRewrite, string) {
	var none placeholderRewrite
	if l.Line <= 0 || l.EndLine <= 0 || analysis.IsSynthesizedLine(l.Line) {
		return none, "it has no source position"
	}
	start := posToOffset(r.offs, l.Line, l.Col)
	end := posToOffset(r.offs, l.EndLine, l.EndCol)
	arrow := posToOffset(r.offs, l.ArrowLine, l.ArrowCol)
	if !(start < arrow && arrow+2 <= end && end <= len(r.content)) || r.content[start:start+2] != "fn" || r.content[arrow:arrow+2] != "->" {
		return none, "its text is not where its positions say"
	}
	text := r.content[start:end]
	// A comment inside the lambda would be lost or moved; a lambda in a
	// `//!` prompt must stay on its line.
	if strings.Contains(text, "//") {
		return none, "it holds a comment"
	}
	if strings.HasPrefix(strings.TrimSpace(r.content[r.lineStart(start):start]), "//") && strings.Contains(text, "\n") {
		return none, "it spans lines of a prompt"
	}
	bodyStart := arrow + 2
	for bodyStart < end && strings.ContainsRune(" \t\r\n", rune(r.content[bodyStart])) {
		bodyStart++
	}
	var b strings.Builder
	at := bodyStart
	for i, u := range uses {
		off := posToOffset(r.offs, u.id.Line, u.id.Col)
		if off < at || off+len(u.id.Name) > end || r.content[off:off+len(u.id.Name)] != u.id.Name {
			return none, "its text is not where its positions say"
		}
		b.WriteString(r.content[at:off])
		hole := fmt.Sprintf("&%d", i+1)
		if u.pun {
			hole = u.id.Name + ": " + hole
		}
		b.WriteString(hole)
		at = off + len(u.id.Name)
	}
	b.WriteString(r.content[at:end])
	return placeholderRewrite{start: start, end: end, text: b.String()}, ""
}

// isFunctionSlot reports whether n stands where a placeholder function
// takes the place n holds: a call's argument, a struct field's value, a
// tuple element, a binding's value, a return's value or a statement.
func (r *refactorRequest) isFunctionSlot(n ast.Node) bool {
	switch p := r.parent[n].(type) {
	case *ast.Call:
		for _, a := range p.Args {
			if a == n {
				return true
			}
		}
	case *ast.NamedArg:
		_, inCall := r.parent[p].(*ast.Call)
		return p.Value == n && inCall
	case *ast.StructLit:
		for _, f := range p.Fields {
			if f.Value == n {
				return true
			}
		}
	case *ast.TupleLit:
		for _, it := range p.Items {
			if it == n {
				return true
			}
		}
	case *ast.Binding:
		return p.Value == n
	case *ast.Return:
		return p.Value == n
	case *ast.ExprStmt:
		return p.Expr == n
	}
	return false
}

// isCalleeName reports whether a call's callee is a name the call reads
// when it runs: `f`, `Int.max`, `io.print`.
func isCalleeName(n ast.Node) bool {
	switch v := n.(type) {
	case *ast.Ident, *ast.TypeIdent:
		return true
	case *ast.FieldAccess:
		return isCalleeName(v.Object)
	}
	return false
}

// settledValue reports whether evaluating n runs nothing but reads and
// arithmetic: a name, a literal, a field read, a variant with no payload,
// an operator over those, or a collection, tuple or struct of them.
func settledValue(n ast.Node) bool {
	switch v := n.(type) {
	case *ast.Ident, *ast.TypeIdent, *ast.IntLit, *ast.FloatLit, *ast.DecimalLit, *ast.CodepointLit, *ast.DotVariant:
		return true
	case *ast.StringLit:
		return true
	case *ast.FieldAccess:
		return settledValue(v.Object)
	case *ast.GroupedExpr:
		return settledValue(v.Expr)
	case *ast.Unary:
		return settledValue(v.Right)
	case *ast.Binary:
		return v.Op != "|>" && settledValue(v.Left) && settledValue(v.Right)
	case *ast.ListLit:
		for _, e := range v.Items {
			if !settledValue(e) {
				return false
			}
		}
		return true
	case *ast.TupleLit:
		for _, e := range v.Items {
			if !settledValue(e) {
				return false
			}
		}
		return true
	case *ast.StructLit:
		if v.Spread != nil {
			return false
		}
		for _, f := range v.Fields {
			if !settledValue(f.Value) {
				return false
			}
		}
		return true
	}
	return false
}

// mentions reports whether a name of names is read anywhere in n.
func mentions(n ast.Node, names map[string]int) bool {
	found := false
	ast.Inspect(n, func(m ast.Node) bool {
		if id, ok := m.(*ast.Ident); ok {
			if _, hit := names[id.Name]; hit {
				found = true
			}
		}
		return !found
	})
	return found
}

// fillsDeclaredType reports whether the argument id has the type the
// callee's parameter declares, up to the callee's type parameters. A
// partial call takes the callee's parameter type, so an argument the call
// converts (a List where an Iter is declared) would change the function's
// type.
func (r *refactorRequest) fillsDeclaredType(id *ast.Ident) bool {
	want := analysis.ResolveTypeVar(r.fa.ExpectedTypes[id])
	got := analysis.ResolveTypeVar(r.fa.ExprTypes[id])
	if want == nil || got == nil {
		return false
	}
	switch want.(type) {
	case *analysis.TypeParam_, *analysis.TypeVar:
		return true
	}
	if want.String() == got.String() {
		return true
	}
	wantOwner := analysis.TypeOwnerName(want)
	return wantOwner != "" && wantOwner == analysis.TypeOwnerName(got) && analysis.ContainsTypeParam(want)
}

// usePlaceholder offers "Use a placeholder" on the innermost lambda under
// the range that qualifies.
func (r *refactorRequest) usePlaceholder() (string, string, bool) {
	var found *ast.Lambda
	for _, n := range r.all {
		l, ok := n.(*ast.Lambda)
		if !ok || l.Line <= 0 || l.EndLine <= 0 {
			continue
		}
		start := posToOffset(r.offs, l.Line, l.Col)
		end := posToOffset(r.offs, l.EndLine, l.EndCol)
		if start <= r.start && r.end <= end {
			found = l
		}
	}
	if found == nil {
		return "", "", false
	}
	rw, why := r.lambdaPlaceholder(found)
	if why != "" {
		return "", "", false
	}
	return "Use a placeholder", r.replace(rw.start, rw.end, rw.text), true
}

// writeAsLambda offers "Write as a lambda" on the innermost placeholder
// function or partial call under the range.
func (r *refactorRequest) writeAsLambda() (string, string, bool) {
	target := r.innermost(func(n ast.Node) bool {
		switch v := n.(type) {
		case *ast.PlaceholderFunc:
			return true
		case *ast.Call:
			return isPartialCall(v) && !r.isPipeStage(v)
		}
		return false
	})
	if target == nil || !r.isFunctionSlot(target) {
		return "", "", false
	}
	ft, ok := analysis.ResolveTypeVar(r.fa.ExpectedTypes[target]).(*analysis.FuncType)
	if !ok {
		return "", "", false
	}
	type hole struct {
		n         int
		line, col int
		width     int
	}
	var holes []hole
	switch v := target.(type) {
	case *ast.PlaceholderFunc:
		for _, h := range v.Holes() {
			holes = append(holes, hole{n: h.N, line: h.Line, col: h.Col, width: len(fmt.Sprintf("&%d", h.N))})
		}
	case *ast.Call:
		for _, a := range v.Args {
			if na, ok := a.(*ast.NamedArg); ok {
				a = na.Value
			}
			if p, ok := a.(*ast.Placeholder); ok {
				holes = append(holes, hole{n: p.N, line: p.Line, col: p.Col, width: len(fmt.Sprintf("&%d", p.N))})
			}
		}
	}
	if len(holes) == 0 {
		return "", "", false
	}
	for _, h := range holes {
		if h.n > len(ft.Params) {
			return "", "", false
		}
	}
	start, end, ok := r.span(target)
	if !ok {
		return "", "", false
	}
	tl, tc := nodePos(target)
	pos := analysis.Pos{Line: tl, Col: tc}
	used := map[string]bool{}
	params := make([]string, len(ft.Params))
	for i := range params {
		n := i + 1
		read := false
		for _, h := range holes {
			read = read || h.n == n
		}
		if !read {
			params[i] = "_"
			continue
		}
		base := r.holeParamName(target, n)
		name := r.freshName(base, pos)
		for k := 2; used[name]; k++ {
			name = r.freshName(fmt.Sprintf("%s%d", base, k), pos)
		}
		used[name] = true
		params[i] = name
	}
	var b strings.Builder
	at := start
	for _, h := range holes {
		off := posToOffset(r.offs, h.line, h.col)
		if off < at || off+h.width > end {
			return "", "", false
		}
		b.WriteString(r.content[at:off])
		b.WriteString(params[h.n-1])
		at = off + h.width
	}
	b.WriteString(r.content[at:end])
	text := "fn " + strings.Join(params, ", ") + " -> " + b.String()
	return "Write as a lambda", r.replace(start, end, text), true
}

// isPartialCall reports whether call holds a placeholder as one of its own
// arguments: a partial application.
func isPartialCall(call *ast.Call) bool {
	for _, a := range call.Args {
		if na, ok := a.(*ast.NamedArg); ok {
			a = na.Value
		}
		if _, ok := a.(*ast.Placeholder); ok {
			return true
		}
	}
	return false
}

// holeParamName is the name for parameter n of the placeholder function
// target: the callee's name for the parameter a hole `&n` fills as a whole
// argument, else `x`, `y`, `z`.
func (r *refactorRequest) holeParamName(target ast.Node, n int) string {
	var name string
	ast.Inspect(target, func(m ast.Node) bool {
		if name != "" {
			return false
		}
		call, ok := m.(*ast.Call)
		if !ok {
			if _, nested := m.(*ast.Lambda); nested {
				return false
			}
			return true
		}
		positional := 0
		for _, a := range call.Args {
			slot, named := positional, ""
			if na, ok := a.(*ast.NamedArg); ok {
				a, named = na.Value, na.Name
			} else {
				positional++
			}
			if holeNumber(a) != n {
				continue
			}
			if named != "" {
				name = named
			} else {
				name = r.calleeParamName(call, slot)
			}
			if name == "self" || strings.HasPrefix(name, "_") {
				name = ""
			}
			if name != "" {
				return false
			}
		}
		return true
	})
	if name != "" {
		return name
	}
	switch n {
	case 1:
		return "x"
	case 2:
		return "y"
	case 3:
		return "z"
	}
	return fmt.Sprintf("x%d", n)
}

// holeNumber is the number of the placeholder a is, or 0.
func holeNumber(a ast.Node) int {
	switch v := a.(type) {
	case *ast.Placeholder:
		return v.N
	case *ast.PlaceholderParam:
		return v.N
	}
	return 0
}

// calleeParamName is the name the declaration of call's callee gives its
// parameter at slot, or "" when the declaration is not known.
func (r *refactorRequest) calleeParamName(call *ast.Call, slot int) string {
	var id *ast.Ident
	switch f := call.Func.(type) {
	case *ast.Ident:
		id = f
	case *ast.FieldAccess:
		id = f.Field
	}
	if id == nil {
		return ""
	}
	sym := r.fa.References[analysis.Pos{Line: id.Line, Col: id.Col}]
	if sym == nil {
		return ""
	}
	if sym.Resolved != nil {
		sym = sym.Resolved
	}
	var params []ast.Param
	switch d := sym.Node.(type) {
	case *ast.FuncDef:
		params = d.Params
	case *ast.ExternFunc:
		params = d.Params
	case *ast.InterfaceMethod:
		params = d.Params
	}
	if slot < len(params) && params[slot].Destructure == nil {
		return params[slot].Name
	}
	return ""
}
