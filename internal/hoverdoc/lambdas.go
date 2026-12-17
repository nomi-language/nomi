package hoverdoc

import (
	"strconv"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// Hover on a lambda's `fn` and `->`, and on a function declaration's `fn`.
//
// A lambda's `fn` and the `->` after its parameters show its function type
// with the parameters' names (`fn monster: Monster -> List<String>`), a
// parameter's default, and where the parameter types came from: the
// parameter of the call it is passed to, the piped value of a `then` or
// `tap` stage, the expected type, or the annotation. A declaration's `fn`
// shows what its name shows. KeywordAt adds the keyword's link to both, and
// the declaration's text.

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
// argument. A lambda written as the last positional argument
// fills the last parameter when no named argument does and the positionals
// leave it empty, as the checker routes a trailing callback past an empty
// slot (`Iter.reduce(xs, 0, fn acc, x -> ...)` fills `f`, past `from`).
func (s *shapeSearch) noteLambdaArgs(call *ast.Call) {
	piped := s.pipedCalls[call]
	names := paramNamesOf(s.calleeSymbol(call.Func))
	lastPositional, positionals, lastNamed := -1, 0, false
	for i, a := range call.Args {
		if na, named := a.(*ast.NamedArg); named {
			lastNamed = lastNamed || (len(names) > 0 && na.Name == names[len(names)-1])
			continue
		}
		lastPositional = i
		positionals++
	}
	if piped {
		positionals++
	}
	positional := 0
	for i, a := range call.Args {
		var fn ast.Node
		slot := -1
		switch a := a.(type) {
		case *ast.NamedArg:
			fn = a.Value
			for j, n := range names {
				if n == a.Name {
					slot = j
				}
			}
		default:
			fn = a
			slot = positional
			if piped {
				slot++
			}
			positional++
			if _, isLambda := a.(*ast.Lambda); isLambda && i == lastPositional && !lastNamed && positionals < len(names) {
				slot = len(names) - 1
			}
		}
		if slot < 0 {
			continue
		}
		switch fn := fn.(type) {
		case *ast.ListLit, *ast.MapLit:
			s.noteLiteral(fn, literalSource{arg: &lambdaArg{call: call, slot: slot}})
		case *ast.Lambda:
			if s.lambdaArgs == nil {
				s.lambdaArgs = map[*ast.Lambda]lambdaArg{}
			}
			s.lambdaArgs[fn] = lambdaArg{call: call, slot: slot}
		}
	}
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
		typeText := ""
		if i < len(ft.Params) {
			typeText = typeOr(ft.Params[i])
		}
		params[i] = ParamSignature(p, typeText) + renderDefault(p.Default)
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
// "`Option.map`'s `f: (T) -> U`", or "" when it is not known.
func (s *shapeSearch) filledParam(arg lambdaArg) string {
	callee := calleeText(arg.call.Func)
	if callee == "" {
		return ""
	}
	sym := s.calleeSymbol(arg.call.Func)
	if p, ok := declaredParam(sym, arg.slot); ok {
		typeText := ""
		if p.TypeAnnotation != nil {
			typeText = p.TypeAnnotation.TypeString()
		}
		text := ParamSignature(p, typeText)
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
