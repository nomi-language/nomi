package analysis

import "github.com/nomi-language/nomi/internal/ast"

// SignalsIteration reports whether n's own scope can `break` or `continue`
// the iteration whose callback it is part of: a `break` or `continue`
// statement in it, or a call to a function of this file that can, directly
// or through further calls (an iter-sensitive function, spec "Named
// Functions as Callbacks"). The bodies of the functions n builds (a lambda,
// a capture, a nested `fn`, a `concurrent` block) and a `defer`'s call are
// activations of their own and are not n's scope; a `break` there is not
// n's, and iter_sensitive.go rejects one with no callback of its own.
//
// n is a node of fa's file. The IR builder asks it of a callback's body, to
// lower the callback in the signalling form, and of a named function's body.
func (fa *FileAnalysis) SignalsIteration(n ast.Node) bool {
	return fa.signalsIn(n, false, map[*ast.FuncDef]bool{})
}

// IterSensitive reports whether fd, a function declared in fa's file, uses
// `break` or `continue` at its own level, directly or through a call to
// another function of this file that does: the iter-sensitive functions the
// checker admits only in an iteration callback's own scope.
func (fa *FileAnalysis) IterSensitive(fd *ast.FuncDef) bool {
	if fd == nil || fd.Body == nil {
		return false
	}
	return fa.signalsIn(fd.Body, false, map[*ast.FuncDef]bool{fd: true})
}

// breaksIteration is SignalsIteration for `break` alone: whether n's own
// scope can end the iteration, which `continue` never does. LoopNeverBreaks
// asks it.
func (fa *FileAnalysis) breaksIteration(n ast.Node) bool {
	return fa.signalsIn(n, true, map[*ast.FuncDef]bool{})
}

func (fa *FileAnalysis) signalsIn(n ast.Node, breakOnly bool, seen map[*ast.FuncDef]bool) bool {
	if n == nil {
		return false
	}
	found := false
	ast.Inspect(n, func(m ast.Node) bool {
		if found {
			return false
		}
		switch t := m.(type) {
		case *ast.Break:
			found = true
			return false
		case *ast.Continue:
			if !breakOnly {
				found = true
			}
			return false
		case *ast.Lambda, *ast.FuncDef, *ast.Capture, *ast.ConcurrentBlock, *ast.Defer:
			return false
		case *ast.Call:
			if fd := fa.fileFuncCallee(t); fd != nil && !seen[fd] && fd.Body != nil {
				seen[fd] = true
				if fa.signalsIn(fd.Body, breakOnly, seen) {
					found = true
					return false
				}
			}
		}
		return true
	})
	return found
}

// fileFuncCallee is the declaration of the function of fa's own file a call
// names by a bare name, or nil: a call through a local value, to another
// file's function or to the stdlib's is none.
func (fa *FileAnalysis) fileFuncCallee(call *ast.Call) *ast.FuncDef {
	id, isIdent := call.Func.(*ast.Ident)
	if fa == nil || !isIdent || id == nil {
		return nil
	}
	sym := resolvedSymbol(fa.References[Pos{Line: id.Line, Col: id.Col}])
	if sym == nil || sym.Kind != SymbolFunction {
		return nil
	}
	fd, isFunc := sym.Node.(*ast.FuncDef)
	if !isFunc || fd == nil || fa.Definitions[Pos{Line: fd.Line, Col: fd.Col}] != sym {
		return nil
	}
	return fd
}

// CallsIterBreak reports whether n's own scope, as SignalsIteration reads
// it, calls a function of this file that can `break` the iteration,
// directly or through further calls. The IR builder asks it of an inline
// `Iter.loop` body: such a call's `break v` stops the loop once the body
// has answered.
func (fa *FileAnalysis) CallsIterBreak(n ast.Node) bool {
	if n == nil || fa == nil {
		return false
	}
	found := false
	ast.Inspect(n, func(m ast.Node) bool {
		if found {
			return false
		}
		switch t := m.(type) {
		case *ast.Lambda, *ast.FuncDef, *ast.Capture, *ast.ConcurrentBlock, *ast.Defer:
			return false
		case *ast.Call:
			if fd := fa.fileFuncCallee(t); fd != nil && fd.Body != nil &&
				fa.signalsIn(fd.Body, true, map[*ast.FuncDef]bool{fd: true}) {
				found = true
				return false
			}
		}
		return true
	})
	return found
}
