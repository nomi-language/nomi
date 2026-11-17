package analysis

import "github.com/nomi-language/nomi/internal/ast"

// reachedImpl is out, a classified callee, with the impl block it reaches
// (Callee.Impl) when the receiver's type is known at the call: the block
// that declares the impl function the reference names or the checker
// chose (DispatchImpl), or, for an interface function, the one block of
// the interface for the receiver's type. With a block, the callee is
// CalleeImpl and Decl the function that runs: the block's own, or the
// interface's when the block inherits its default. A call through a type
// parameter or on an interface value reaches no block here.
func (fa *FileAnalysis) reachedImpl(out Callee) Callee {
	if fa == nil || out.Ref == nil {
		return out
	}
	switch out.Kind {
	case CalleeFunction, CalleeHost, CalleeImpl:
		b := fa.implBlockHolding(out.Decl)
		if b == nil {
			return out
		}
		out.Kind, out.Impl = CalleeImpl, b
	case CalleeInterface:
		im, ok := out.Decl.(*ast.InterfaceMethod)
		if !ok || out.Qualifier.Kind == QualTypeParam {
			return out
		}
		base := resolveRef(out.Ref)
		b, _ := out.Impl.(*ast.ImplBlock)
		recv := out.For
		if out.Ref.DispatchReceiver != nil {
			recv = out.Ref.DispatchReceiver
		}
		if b == nil {
			b = fa.implBlockFor(recv, base.OwningInterface, fa.declaringOrigin(im))
		}
		if b == nil {
			return out
		}
		out.Kind, out.Impl = CalleeImpl, b
		if out.For == nil {
			out.For = recv
		}
		if m := implBlockMethod(b, base.Name); m != nil {
			out.Decl = m
		}
	default:
		return out
	}
	if fd, ok := out.Decl.(*ast.FuncDef); ok {
		out.InProgram = fa.inProgram(fd)
		if p := fa.Program(); p != nil {
			if declaring := p.ScopedFunctionFiles[fd]; declaring != nil {
				out.File = declaring.FilePath
			}
		}
	}
	return out
}

// declaringOrigin is the build key of the file that declares node, a
// function, or "" when no file the program reaches does.
func (fa *FileAnalysis) declaringOrigin(node ast.Node) string {
	if f := fa.declaringFileOf(node); f != nil {
		return f.Origin
	}
	return ""
}

// knownReceiver is t, a call's receiver type, when it names one nominal
// type at the call: no type parameter, no unsolved variable, no interface
// value. A refinement is its parent, whose impls it has.
func knownReceiver(t Type) (Type, string) {
	t = resolveTypeVar(t)
	for {
		dt := refinementOf(t)
		if dt == nil || dt.Inner == nil {
			break
		}
		t = resolveTypeVar(DistinctInner(dt))
	}
	if t == nil || ContainsTypeParam(t) || containsTypeVar(t) {
		return nil, ""
	}
	name := concreteTypeName(t)
	if name == "" {
		return nil, ""
	}
	return t, name
}
