package analysis

import (
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
)

// An iter-sensitive function is a top-level function whose own scope holds a
// `break` or a `continue` (spec "Named Functions as Callbacks"). Its signal
// acts only on an iteration it is directly the callback of, so it may be
// used in two ways: passed as the callback itself (`Iter.map(xs, keep)`), or
// called as the whole body of a callback lambda that passes its parameters
// on (`fn acc = 0, x -> keep(acc, x)`, ForwardedCall). Nomi has no non-local
// control flow, so any other call is an error (iter_sensitive.go).

// IterSignals is which of `break` and `continue` a function's own scope
// uses.
type IterSignals struct {
	Break, Continue bool
}

// Any reports whether the scope uses either.
func (s IterSignals) Any() bool { return s.Break || s.Continue }

// Words names the keywords used, as an error message writes them:
// "`break`", "`continue`" or "`break` and `continue`".
func (s IterSignals) Words() string {
	var w []string
	if s.Break {
		w = append(w, "`break`")
	}
	if s.Continue {
		w = append(w, "`continue`")
	}
	return strings.Join(w, " and ")
}

// FuncIterSignals is the `break` and `continue` fd's own scope uses. The
// bodies of the functions it builds (a lambda, a capture, a nested `fn`)
// and a `concurrent` block are not its scope: a signal there is theirs, or
// an error.
func FuncIterSignals(fd *ast.FuncDef) IterSignals {
	if fd == nil || fd.Body == nil {
		return IterSignals{}
	}
	return OwnScopeSignals(fd.Body)
}

// IterSensitive reports whether fd uses `break` or `continue` in its own
// scope. The checker admits such a top-level function only as an iteration
// callback or as a forwarding callback's whole body, and the IR builder
// lowers its body in the signalling form.
func IterSensitive(fd *ast.FuncDef) bool { return FuncIterSignals(fd).Any() }

// OwnScopeSignals is the `break` and `continue` n's own scope holds, as
// FuncIterSignals reads a function body.
func OwnScopeSignals(n ast.Node) IterSignals {
	var s IterSignals
	if n == nil {
		return s
	}
	ast.Inspect(n, func(m ast.Node) bool {
		switch m.(type) {
		case *ast.Break:
			s.Break = true
		case *ast.Continue:
			s.Continue = true
		case *ast.Lambda, *ast.FuncDef, *ast.Capture, *ast.ConcurrentBlock:
			return false
		}
		return true
	})
	return s
}

// ForwardedCall is the call a callback's whole body is when the callback
// only forwards to it, or nil: a lambda whose body is one call whose
// arguments are the lambda's parameters, each once and in order, a pattern
// parameter written as the same pattern rebuilt (`fn #(n, xs) = #(0, []), x
// -> keep(#(n, xs), x)`), or a capture whose call takes its holes in order
// (`&keep(&1)`). Such a callback answers whatever the call answers, so the
// callee's `break` and `continue` act on the callback's iteration.
func ForwardedCall(cb ast.Node) *ast.Call {
	switch t := cb.(type) {
	case *ast.Lambda:
		return lambdaForwardedCall(t)
	case *ast.Capture:
		call, ok := t.Body.(*ast.Call)
		if !ok || call == nil {
			return nil
		}
		for i, a := range call.Args {
			if ast.HoleNumber(a) != i+1 {
				return nil
			}
		}
		return call
	}
	return nil
}

func lambdaForwardedCall(lam *ast.Lambda) *ast.Call {
	if lam == nil || lam.Body == nil || len(lam.Body.Stmts) != 1 {
		return nil
	}
	body := lam.Body.Stmts[0]
	if es, wrapped := body.(*ast.ExprStmt); wrapped {
		body = es.Expr
	}
	call, ok := body.(*ast.Call)
	if !ok || call == nil || len(call.Args) != len(lam.Params) {
		return nil
	}
	for i, p := range lam.Params {
		if !rebuildsParam(p, call.Args[i]) {
			return nil
		}
	}
	return call
}

// rebuildsParam reports whether arg is parameter p as written: its name, or
// its pattern rebuilt as a literal of the same shape.
func rebuildsParam(p ast.Param, arg ast.Node) bool {
	if p.Destructure == nil {
		id, ok := arg.(*ast.Ident)
		return ok && p.Name != "" && !ast.IsDiscardName(p.Name) && id.Name == p.Name
	}
	return rebuildsPattern(p.Destructure, arg)
}

func rebuildsPattern(pat, expr ast.Node) bool {
	switch p := pat.(type) {
	case *ast.IdentPattern:
		id, ok := expr.(*ast.Ident)
		return ok && !ast.IsDiscardName(p.Name) && id.Name == p.Name
	case *ast.TuplePattern:
		lit, ok := expr.(*ast.TupleLit)
		if !ok || p.Flat || len(lit.Items) != len(p.Patterns) || !sameTypeName(p.TypeName, lit.TypeName) {
			return false
		}
		for i := range p.Patterns {
			if !rebuildsPattern(p.Patterns[i], lit.Items[i]) {
				return false
			}
		}
		return true
	case *ast.StructPattern:
		lit, ok := expr.(*ast.StructLit)
		if !ok || lit.Spread != nil || len(lit.Fields) != len(p.Fields) || !sameTypeName(p.TypeName, lit.TypeName) {
			return false
		}
		for i, f := range p.Fields {
			v := lit.Fields[i]
			if v.Name != f.Name {
				return false
			}
			if f.Pattern != nil {
				if !rebuildsPattern(f.Pattern, v.Value) {
					return false
				}
				continue
			}
			id, ok := v.Value.(*ast.Ident)
			if !ok || ast.IsDiscardName(f.Binding) || id.Name != f.Binding {
				return false
			}
		}
		return true
	}
	return false
}

func sameTypeName(a, b ast.TypeExpr) bool {
	if a == nil || b == nil {
		return a == nil && b == nil
	}
	return typeExprHoverString(a) == typeExprHoverString(b)
}

// IterSensitiveCallee is the declaration of the iter-sensitive function a
// callee or a reference names (`keep`, `other.keep`, a generic one's
// per-call-site reference), in this file or another, or nil.
func (fa *FileAnalysis) IterSensitiveCallee(fn ast.Node) *ast.FuncDef {
	fd := fa.topLevelFunc(fn)
	if fd == nil || !IterSensitive(fd) {
		return nil
	}
	return fd
}

// topLevelFunc is the declaration of the top-level function an Ident or a
// file-qualified FieldAccess names, or nil.
func (fa *FileAnalysis) topLevelFunc(fn ast.Node) *ast.FuncDef {
	if fa == nil {
		return nil
	}
	var pos Pos
	switch n := fn.(type) {
	case *ast.Ident:
		if n == nil {
			return nil
		}
		pos = Pos{Line: n.Line, Col: n.Col}
	case *ast.FieldAccess:
		if n == nil || n.Field == nil {
			return nil
		}
		pos = Pos{Line: n.Field.Line, Col: n.Field.Col}
	default:
		return nil
	}
	sym := resolvedSymbol(fa.References[pos])
	if sym == nil || sym.Kind != SymbolFunction || sym.OwningType != "" {
		return nil
	}
	fd, _ := sym.Node.(*ast.FuncDef)
	return fd
}

// breaksIteration reports whether a callback body can end its iteration: a
// `break` of its own, or a forwarded call (ForwardedCall) to a function
// whose own scope breaks. LoopNeverBreaks asks it.
func (fa *FileAnalysis) breaksIteration(lam *ast.Lambda) bool {
	if OwnScopeSignals(lam.Body).Break {
		return true
	}
	call := ForwardedCall(lam)
	return call != nil && FuncIterSignals(fa.IterSensitiveCallee(call.Func)).Break
}
