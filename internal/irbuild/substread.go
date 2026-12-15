package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// madeName is a local the builder declares, which a node it substitutes
// is read as: the local's name and its key (madeLocal).
type madeName struct {
	name string
	key  analysis.Pos
}

// substReads has substRead read each node of subst as its local until the
// function it answers is called.
func (g *gen) substReads(subst map[ast.Node]madeName) func() {
	if g.readSubst == nil {
		g.readSubst = map[ast.Node]madeName{}
	}
	for n, name := range subst {
		g.readSubst[n] = name
	}
	return func() {
		for n := range subst {
			delete(g.readSubst, n)
		}
	}
}

// substRead is n, or the local the builder reads it as (readSubst): the
// left operand of a membership test, which the call the test stands for
// reads as the value it holds.
func (g *gen) substRead(n ast.Node) ast.Node {
	if local, ok := g.readSubst[n]; ok {
		line, col := nodePos(n)
		return g.madeRead(local.name, local.key, line, col)
	}
	return g.asTodo(n)
}

// asTodo is the placeholder n is when n is a bare `todo` that names no
// binding, and n otherwise (analysis.FileAnalysis.AsTodo).
func (g *gen) asTodo(n ast.Node) ast.Node {
	if g.fa == nil {
		return n
	}
	return g.srcFA().AsTodo(n)
}
