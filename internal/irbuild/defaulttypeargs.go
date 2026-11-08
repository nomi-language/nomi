package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// Default type arguments (spec §4 *Default type arguments*). A type
// annotation that leaves out arguments a declaration gives defaults to,
// `route: Route` for `Route<P = Unit>`, means the declaration at its
// defaults. The analyzer resolves the annotation so; this builder resolves
// annotations itself (typeOf), so it writes the left-out arguments in
// first: `Route` is read as `Route<Unit>`. Which declaration the name
// means is the analyzer's answer, the reference it recorded at the name.
// The default is the declaration's own syntax, resolved here; a default
// naming a type this file cannot name refuses, as an annotation naming it
// would.

// withDefaultTypeArgs answers te with the arguments it leaves out written
// as their defaults, or te itself.
func (g *gen) withDefaultTypeArgs(te ast.TypeExpr) ast.TypeExpr {
	var name string
	var args []ast.TypeExpr
	var line, col int
	switch t := te.(type) {
	case *ast.SimpleType:
		name, line, col = t.Name, t.Line, t.Col
	case *ast.GenericType:
		name, args, line, col = t.Name, t.Params, t.Line, t.Col
	default:
		return te
	}
	tps := g.declaredTypeParams(line, col, name)
	if len(args) >= len(tps) || tps[len(args)].Default == nil {
		return te
	}
	full := append([]ast.TypeExpr(nil), args...)
	for _, tp := range tps[len(args):] {
		if tp.Default == nil {
			return te
		}
		full = append(full, tp.Default)
	}
	return &ast.GenericType{Name: name, Params: full, Line: line, Col: col}
}

// declaredTypeParams is the type parameters of the declaration the type
// name at line:col refers to, or nil.
func (g *gen) declaredTypeParams(line, col int, name string) []ast.TypeParam {
	fa := g.srcFA()
	if fa == nil {
		return nil
	}
	sym := fa.References[analysis.Pos{Line: line, Col: col}]
	if sym == nil || sym.Name != name {
		return nil
	}
	if sym.Resolved != nil {
		sym = sym.Resolved
	}
	switch d := sym.Node.(type) {
	case *ast.StructDef:
		return d.TypeParams
	case *ast.EnumDef:
		return d.TypeParams
	case *ast.TypeDef:
		return d.TypeParams
	case *ast.InterfaceDef:
		return d.TypeParams
	case *ast.ExternType:
		return d.TypeParams
	}
	return nil
}
