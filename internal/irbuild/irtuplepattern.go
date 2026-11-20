package irbuild

import (
	"strconv"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// tupleCaseComponents validates the complete pattern before changing the graph.
func tupleCaseComponents(pattern ast.Node, k kind) ([]int, bool) {
	pat, ok := pattern.(*ast.TuplePattern)
	if !ok || !irRetainedTupleKind(k) || len(pat.Patterns) != len(k.comp.parts) {
		return nil, false
	}
	var tested []int
	for i, component := range pat.Patterns {
		switch component.(type) {
		case *ast.WildcardPattern:
		case *ast.IdentPattern:
		case *ast.IntLit:
			if !irIntLiteralKind(k.comp.parts[i]) {
				return nil, false
			}
			tested = append(tested, i)
		case *ast.StringLit:
			if k.comp.parts[i] != kindString {
				return nil, false
			}
			tested = append(tested, i)
		default:
			// A nested pattern (`(Some(id), _)`) is a component test that
			// patternTest builds.
			if !irFieldSubPattern(component, k.comp.parts[i]) {
				return nil, false
			}
			tested = append(tested, i)
		}
	}
	return tested, true
}

// tupleCaseTest tests a tuple pattern: each component but a `_` read off
// subj and matched in order, so a later component is read only once the
// tests before it passed. A tuple of names tests nothing.
func (bl *irScalarBuilder) tupleCaseTest(pat *ast.TuplePattern, subj ir.Temp, k kind, next *ir.Block) bool {
	if !irRetainedTupleKind(k) || len(pat.Patterns) != len(k.comp.parts) {
		// The checker types the pattern against the tuple's type.
		panic("irbuild: a tuple pattern of " + strconv.Itoa(len(pat.Patterns)) + " over " + k.nomi())
	}
	for i, component := range pat.Patterns {
		if _, wildcard := component.(*ast.WildcardPattern); wildcard {
			continue
		}
		part := bl.tupleProjection(pat, subj, i, k.comp.parts[i])
		if !bl.patternTest(component, part, k.comp.parts[i], next) {
			return false
		}
	}
	return true
}

func (bl *irScalarBuilder) patternBinding(at ast.Node, name string, part ir.Temp, k kind) {
	if ast.IsDiscardName(name) {
		return
	}
	if bl.orJoin != nil {
		// An alternative of an `or` pattern: the name is declared once,
		// where the alternatives join (irorpattern.go).
		bl.orJoinCopy(at, name, part, k)
		return
	}
	// Pattern declarations belong to this arm, including when they shadow an
	// enclosing declaration. Its caller owns the cloned lexical symbol tables.
	sym := ir.NewSymbol(name)
	bl.sh.syms[name] = sym
	bind := ir.NewBind(bl.g.irNodePos(at), bl.f.NewTemp(), part, sym)
	bl.b.Append(bind)
	bl.side(bind.Dst(), irScalarSide{k: k})
	bl.bound[name], bl.boundK[name] = bind.Dst(), k
	line, col := irBindingSite(at, name)
	bl.declareBindAt(bind, k, line, col)
}
