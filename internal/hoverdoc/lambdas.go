package hoverdoc

import (
	"strconv"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
)

// Hover on a lambda's `fn` and `->`, and on a function declaration's `fn`.
//
// A lambda's `fn` and the `->` after its parameters show its function type
// with the parameters' names (`fn monster: Monster -> List<String>`), a
// seeded parameter's default, and where the parameter types came from: the
// parameter of the call it is passed to, the piped value of a `then` or
// `tap` stage, the expected type, or the annotation. A declaration's `fn`
// shows what its name shows.

// placeholderFunc claims each placeholder `&N` of a function the slot rule
// forms (`&1 > 2`, `#Point{x: &1, y: 0}`): the function, and which of its
// parameters the placeholder is.
func (s *shapeSearch) placeholderFunc(n *ast.PlaceholderFunc) {
	size := spanSize(spanOf(n))
	if size <= 0 {
		size = 1 << 30
	}
	for _, h := range n.Holes() {
		s.claim(h.Line, h.Col, 1+len(strconv.Itoa(h.N)), size, func() string { return s.renderPlaceholderFunc(n, h) })
	}
}

// renderPlaceholderFunc is the hover of the placeholder h of n.
func (s *shapeSearch) renderPlaceholderFunc(n *ast.PlaceholderFunc, h *ast.PlaceholderParam) string {
	ft, _ := analysis.ResolveTypeVar(s.fa.ExprTypes[n]).(*analysis.FuncType)
	if ft == nil || h.N < 1 || h.N > len(ft.Params) {
		return ""
	}
	params := make([]string, len(ft.Params))
	for j, p := range ft.Params {
		if params[j] = s.pipeType(p); params[j] == "" {
			params[j] = "_"
		}
	}
	result := s.pipeType(ft.Return)
	if result == "" {
		result = "_"
	}
	return fence("("+strings.Join(params, ", ")+") -> "+result) + "\n\n" +
		"`&" + strconv.Itoa(h.N) + "` is the " + ordinalWord(h.N) + " parameter of the function `" + format.RenderNode(n.Expr) + "` forms, of type `" + params[h.N-1] + "`."
}

// ordinalWord spells n as an ordinal: first, second, ..., 12th.
func ordinalWord(n int) string {
	words := []string{"first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth"}
	if n >= 1 && n <= len(words) {
		return words[n-1]
	}
	return strconv.Itoa(n) + "th"
}

// lambdaArg is where a lambda stands as a call's argument: the call and
// the parameter it fills.
type lambdaArg struct {
	call *ast.Call
	slot int
}

// lambda claims the `fn` and the `->` of l.
func (s *shapeSearch) lambda(l *ast.Lambda) {
	size := spanSize(spanOf(l))
	if size <= 0 {
		size = 1 << 30
	}
	render := func() string { return s.renderLambda(l) }
	s.claim(l.Line, l.Col, 2, size, render)
	if l.ArrowLine > 0 {
		s.claim(l.ArrowLine, l.ArrowCol, 2, size, render)
	}
}

// funcKeyword claims the `fn` of a function declaration: the hover of its
// name.
func (s *shapeSearch) funcKeyword(fd *ast.FuncDef) {
	if fd.FnCol <= 0 || fd.Line <= 0 {
		return
	}
	size := spanSize(spanOf(fd))
	if size <= 0 {
		size = 1 << 30
	}
	s.claim(fd.Line, fd.FnCol, 2, size, func() string {
		sym, _, _, ok := s.fa.TokenAt(analysis.Pos{Line: fd.Line, Col: fd.Col})
		if !ok {
			return ""
		}
		return RenderForEditor(sym, s.fa)
	})
}

// noteLambdaArgs records each lambda among call's arguments with the
// parameter it fills. piped is whether a pipe passes call its first
// argument.
func (s *shapeSearch) noteLambdaArgs(call *ast.Call) {
	piped := s.pipedCalls[call] && len(pipeHolesOf(call)) == 0
	positional := 0
	for _, a := range call.Args {
		var l *ast.Lambda
		slot := -1
		switch a := a.(type) {
		case *ast.NamedArg:
			l, _ = a.Value.(*ast.Lambda)
			if l != nil {
				for j, n := range paramNamesOf(s.calleeSymbol(call.Func)) {
					if n == a.Name {
						slot = j
					}
				}
			}
		default:
			l, _ = a.(*ast.Lambda)
			slot = positional
			if piped {
				slot++
			}
			positional++
		}
		if l == nil || slot < 0 {
			continue
		}
		if s.lambdaArgs == nil {
			s.lambdaArgs = map[*ast.Lambda]lambdaArg{}
		}
		s.lambdaArgs[l] = lambdaArg{call: call, slot: slot}
	}
}

// pipeHolesOf is the indexes of call's `&1` arguments, positional or named.
func pipeHolesOf(call *ast.Call) []int {
	var holes []int
	for i, a := range call.Args {
		switch a := a.(type) {
		case *ast.Placeholder:
			holes = append(holes, i)
		case *ast.NamedArg:
			if _, ok := a.Value.(*ast.Placeholder); ok {
				holes = append(holes, i)
			}
		}
	}
	return holes
}

func (s *shapeSearch) renderLambda(l *ast.Lambda) string {
	ft, _ := analysis.ResolveTypeVar(s.fa.ExprTypes[l]).(*analysis.FuncType)
	if ft == nil {
		return ""
	}
	typeOr := func(t analysis.Type) string {
		if spelled := s.pipeType(t); spelled != "" {
			return spelled
		}
		return "_"
	}
	params := make([]string, len(l.Params))
	for i, p := range l.Params {
		params[i] = ParamDisplayName(p)
		if i < len(ft.Params) {
			params[i] += ": " + typeOr(ft.Params[i])
		}
		if p.Default != nil {
			def := renderConstValue(p.Default)
			if id, ok := p.Default.(*ast.Ident); ok {
				def = id.Name
			}
			if def == "" {
				def = "…"
			}
			params[i] += " = " + def
		}
	}
	sig := "fn "
	if len(params) > 0 {
		sig += strings.Join(params, ", ") + " "
	}
	sig += "-> " + typeOr(ft.Return)
	out := fence(sig)
	if from := s.lambdaSource(l); from != "" {
		out += "\n\n" + from
	}
	return out
}

// lambdaSource says where a lambda's parameter types came from, and for a
// lambda passed as an argument, which parameter it fills.
func (s *shapeSearch) lambdaSource(l *ast.Lambda) string {
	annotated := len(l.Params) > 0
	for _, p := range l.Params {
		if p.TypeAnnotation == nil {
			annotated = false
		}
	}
	if arg, ok := s.lambdaArgs[l]; ok {
		fills := s.filledParam(arg)
		switch {
		case fills == "":
		case len(l.Params) == 0:
			return "Fills " + fills + "."
		case annotated:
			return "Fills " + fills + "; parameter types from the annotation."
		default:
			return "Fills " + fills + ", which gives its parameter types."
		}
	}
	switch stage := s.lambdaStages[l]; {
	case stage != "" && len(l.Params) > 0 && !annotated:
		return "The `" + stage + "` stage's lambda; its parameter is the piped value."
	case stage != "":
		return "The `" + stage + "` stage's lambda."
	}
	if annotated {
		return "Parameter types from the annotation."
	}
	if want := s.fa.ExpectedTypes[l]; want != nil && len(l.Params) > 0 {
		if spelled := s.pipeType(want); spelled != "" {
			return "Parameter types from the expected type `" + spelled + "`."
		}
	}
	return ""
}

// filledParam is the parameter a lambda argument fills, as
// "`Maybe.map`'s `f: (T) -> U`", or "" when it is not known.
func (s *shapeSearch) filledParam(arg lambdaArg) string {
	callee := calleeText(arg.call.Func)
	if callee == "" {
		return ""
	}
	sym := s.calleeSymbol(arg.call.Func)
	if p, ok := declaredParam(sym, arg.slot); ok {
		text := ParamDisplayName(p)
		if p.TypeAnnotation != nil {
			text += ": " + p.TypeAnnotation.TypeString()
		}
		return "`" + callee + "`'s `" + text + "`"
	}
	return "argument " + strconv.Itoa(arg.slot+1) + " of `" + callee + "`"
}

// declaredParam is the declared parameter at slot of the function sym
// names.
func declaredParam(sym *analysis.Symbol, slot int) (ast.Param, bool) {
	if sym == nil {
		return ast.Param{}, false
	}
	real := sym
	if real.Resolved != nil {
		real = real.Resolved
	}
	var params []ast.Param
	switch n := real.Node.(type) {
	case *ast.FuncDef:
		params = n.Params
	case *ast.ExternFunc:
		params = n.Params
	case *ast.InterfaceMethod:
		params = n.Params
	}
	if slot < 0 || slot >= len(params) {
		return ast.Param{}, false
	}
	return params[slot], true
}
