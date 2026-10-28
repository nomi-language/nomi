package analysis

import "github.com/nomi-language/nomi/internal/ast"

// An impl block whose receiver names a typealias the file declares is the
// impl of the type the alias stands for: under `typealias P Pt`, `impl P {
// ... }` is `impl Pt { ... }`, and under `typealias Boxed<T> Box<T>`, `impl
// Display for Boxed<Int>` is `impl Display for Box<Int>`. lowerAliasReceivers
// rewrites the receiver to the target with the arguments written in, so
// every later pass (registration, coherence, the orphan rule, the IR
// builder) sees the target, and a target no impl may name is the error the
// target written there gives.
//
// Only an alias declared in the file is rewritten here, since this runs
// before names resolve: an impl is top-level, and a top-level alias of the
// file is what its receiver name means. A receiver naming an alias another
// file declares is reported by defineImplBlockAnnotations.

// lowerAliasReceivers answers nodes with each impl block and derive whose
// receiver names
// one of the file's typealiases replaced by a copy over the alias's target,
// and whether it replaced any. Aliases over aliases are followed; one whose
// arguments do not match its parameters, a bound alias and a cycle are left
// for the checker to report.
func lowerAliasReceivers(nodes []ast.Node) ([]ast.Node, bool) {
	aliases := map[string]*ast.TypeAlias{}
	for _, n := range nodes {
		if a, ok := n.(*ast.TypeAlias); ok && a.TargetTypeExpr != nil {
			if _, dup := aliases[a.Name]; !dup {
				aliases[a.Name] = a
			}
		}
	}
	if len(aliases) == 0 {
		return nodes, false
	}
	var out []ast.Node
	changed := false
	for i, n := range nodes {
		var replacement ast.Node
		switch d := n.(type) {
		case *ast.ImplBlock:
			if recv, rewritten := expandAliasReceiver(d.Receiver, aliases); rewritten {
				cp := *d
				cp.Receiver = recv
				replacement = &cp
			}
		case *ast.ImplConformance:
			if recv, rewritten := expandAliasReceiver(d.Receiver, aliases); rewritten {
				cp := *d
				cp.Receiver = recv
				replacement = &cp
			}
		}
		if replacement != nil {
			if !changed {
				out = append(out, nodes[:i]...)
				changed = true
			}
			out = append(out, replacement)
			continue
		}
		if changed {
			out = append(out, n)
		}
	}
	if !changed {
		return nodes, false
	}
	return out, true
}

// expandAliasReceiver is recv with every alias it names at its head
// replaced by the alias's target, reporting whether it named one.
func expandAliasReceiver(recv ast.TypeExpr, aliases map[string]*ast.TypeAlias) (ast.TypeExpr, bool) {
	seen := map[string]bool{}
	changed := false
	for {
		var name string
		var args []ast.TypeExpr
		var line, col int
		switch t := recv.(type) {
		case *ast.SimpleType:
			name, line, col = t.Name, t.Line, t.Col
		case *ast.GenericType:
			name, args, line, col = t.Name, t.Params, t.Line, t.Col
		default:
			return recv, changed
		}
		a := aliases[name]
		if a == nil || seen[name] || len(args) != len(a.TypeParams) {
			return recv, changed
		}
		seen[name] = true
		subst := make(map[string]ast.TypeExpr, len(args))
		for i, p := range a.TypeParams {
			subst[p.Name] = args[i]
		}
		recv = substituteAliasTarget(a.TargetTypeExpr, subst, line, col)
		changed = true
	}
}

// substituteAliasTarget copies te with each parameter name replaced by its
// argument, as written at the use, and every other node placed at line:col,
// the receiver's name, so a diagnostic about the target points at the impl.
func substituteAliasTarget(te ast.TypeExpr, subst map[string]ast.TypeExpr, line, col int) ast.TypeExpr {
	switch t := te.(type) {
	case *ast.SimpleType:
		if arg, ok := subst[t.Name]; ok {
			return arg
		}
		return &ast.SimpleType{Name: t.Name, Line: line, Col: col}
	case *ast.GenericType:
		params := make([]ast.TypeExpr, len(t.Params))
		for i, p := range t.Params {
			params[i] = substituteAliasTarget(p, subst, line, col)
		}
		return &ast.GenericType{Name: t.Name, Params: params, Line: line, Col: col}
	case *ast.FuncType:
		params := make([]ast.TypeExpr, len(t.Params))
		for i, p := range t.Params {
			params[i] = substituteAliasTarget(p, subst, line, col)
		}
		cp := *t
		cp.Params = params
		if t.Return != nil {
			cp.Return = substituteAliasTarget(t.Return, subst, line, col)
		}
		cp.Line, cp.Col = line, col
		return &cp
	case *ast.AnonStructType:
		cp := *t
		cp.Fields = make([]ast.StructField, len(t.Fields))
		for i, f := range t.Fields {
			f.TypeAnnotation = substituteAliasTarget(f.TypeAnnotation, subst, line, col)
			cp.Fields[i] = f
		}
		cp.Line, cp.Col = line, col
		return &cp
	case *ast.QualifiedType:
		cp := *t
		cp.ModuleLine, cp.ModuleCol = line, col
		cp.Member = substituteAliasTarget(t.Member, subst, line, col)
		return &cp
	}
	return te
}
