package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// calleeDeclParams is the parameter list of the declaration a callee
// expression resolves to, or nil.
func (g *gen) calleeDeclParams(callee ast.Node) []ast.Param {
	params, _ := declParams(g.calleeDecl(callee))
	return params
}

// declParams is the parameter list of decl, a declaration a call can
// reach: a `fn`, an interface function or a `host fn`. ok is false for
// anything else.
func declParams(decl ast.Node) (params []ast.Param, ok bool) {
	switch d := decl.(type) {
	case *ast.FuncDef:
		return d.Params, true
	case *ast.InterfaceMethod:
		return d.Params, true
	case *ast.ExternFunc:
		return d.Params, true
	}
	return nil, false
}

// declaredHere reports whether fd is one of this file's functions: a
// top-level one or an impl block's.
func (g *gen) declaredHere(fd *ast.FuncDef) bool {
	for _, n := range g.nodes {
		if n == ast.Node(fd) {
			return true
		}
		if ib, isImpl := n.(*ast.ImplBlock); isImpl {
			for _, item := range ib.Items {
				if item == ast.Node(fd) {
					return true
				}
			}
		}
	}
	return false
}

// calleeDecl is the declaration a callee expression resolves to, as this
// gen's module declares it (ownDecl), or nil.
func (g *gen) calleeDecl(callee ast.Node) ast.Node {
	if g.fa == nil {
		return nil
	}
	line, col := calleeRefPos(callee)
	sym := g.srcFA().References[analysis.Pos{Line: line, Col: col}]
	if sym == nil {
		return nil
	}
	if sym.Resolved != nil {
		sym = sym.Resolved
	}
	return g.ownDecl(sym.Node)
}

// isLocalCallable reports whether id reads a function value this body or
// an enclosing one binds in a temporary, which a call reaches through the
// value: not a parameter of the function, whose callee the checker's
// record names.
func (bl *irScalarBuilder) isLocalCallable(id *ast.Ident) bool {
	l, held := bl.heldLocal(id)
	return held && l.temp != ir.NoTemp && l.k.tag == tagFunc
}

// irClosedLiteral is a default that names nothing: a scalar literal, or its
// negation, or a Bool literal (lowered by name, see the TypeIdent arm of
// lower), which reads the same in any scope it is lowered in.
func irClosedLiteral(n ast.Node) bool {
	switch x := n.(type) {
	case *ast.IntLit, *ast.FloatLit, *ast.DecimalLit, *ast.PercentLit, *ast.CodepointLit, *ast.StringLit:
		return true
	case *ast.TypeIdent:
		return x.Name == "True" || x.Name == "False"
	case *ast.Unary:
		if x.Op != "-" {
			return false
		}
		switch x.Right.(type) {
		case *ast.IntLit, *ast.FloatLit, *ast.DecimalLit, *ast.PercentLit:
			return true
		}
	}
	return false
}
