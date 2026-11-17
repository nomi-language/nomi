package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// An impl function the checker recorded (an operator's
// analysis.OperatorUse.Impl.Method; a call's analysis.Callee.Decl) is
// reached from the declaration the record names: a program's `fn` through
// the gens' implItemsByDecl, a std function through its identity
// (analysis.StdFunc) among the std index's functions of its owner. Neither
// lookup asks which impl a receiver's kind or an owner's name selects.

// recordedImplItem is the item of the impl function decl at receiver kind
// recv, and the gen that registered it: this gen's own, then, inside a std
// instance, the program's gens it is lowered for, then the other gens of
// the program. A generic receiver's block is registered once per instance,
// so recv picks among decl's items the one registered at it; another gen's
// item is its own mirror of the receiver's declaration (sameOperReceiver).
// Nil when no gen registered decl at recv.
func (g *gen) recordedImplItem(decl *ast.FuncDef, recv kind) (*gen, *implItem) {
	if decl == nil {
		return nil, nil
	}
	named := recv.tag == tagNamed && recv.def != nil && recv.def.decl != nil
	in := func(og *gen) *implItem {
		if og == nil {
			return nil
		}
		for _, it := range og.implItemsByDecl[decl] {
			if it.impl == nil {
				continue
			}
			if it.impl.recv == recv || og != g && sameOperReceiver(it.impl.recv, recv, named) {
				return it
			}
		}
		return nil
	}
	if it := in(g); it != nil {
		return g, it
	}
	var others []*gen
	if g.stdModule != "" && g.stdInsts != nil {
		others = append(others, g.stdInsts.program...)
	}
	if g.reg != nil {
		others = append(others, g.reg.gens...)
	}
	for _, og := range others {
		if og == g {
			continue
		}
		if it := in(og); it != nil {
			return og, it
		}
	}
	return nil, nil
}

// itemKinds are it's parameter and result kinds as this gen names them:
// it's own for an item og is this gen, else each imported (importKind).
// ok is false when one has no kind here.
func (g *gen) itemKinds(og *gen, it *implItem) (params []kind, result kind, ok bool) {
	if og == g {
		return it.params, it.result, true
	}
	params = make([]kind, len(it.params))
	for i, p := range it.params {
		ip, ok := g.importKind(p)
		if !ok {
			return nil, kindInvalid, false
		}
		params[i] = ip
	}
	result, ok = g.importKind(it.result)
	if !ok {
		return nil, kindInvalid, false
	}
	return params, result, true
}

// recordedOperatorImpl is the function the checker recorded for the
// operator t (analysis.OperatorUse.Impl.Method), a binary operator or a
// prefix `~~~`, whose operand implementing it (the left one of two) is of
// kind lk: a program's impl item and its gen, or a std function. recorded
// is false when the record names no impl: an operator over a primitive
// the checker leaves unrecorded, one over a type parameter (resolved at
// each instance's kind) or over interface values, and one the builder
// wrote itself.
func (bl *irScalarBuilder) recordedOperatorImpl(t ast.Node, lk kind) (og *gen, it *implItem, f *stdFunc, recorded bool) {
	use := bl.g.operatorUse(t)
	if use == nil || use.Form != analysis.OperatorByImpl || use.Impl == nil || isNilNode(use.Impl.Method) {
		return nil, nil, nil, false
	}
	if fd, ok := use.Impl.Method.(*ast.FuncDef); ok {
		if og, it := bl.g.recordedImplItem(fd, lk); it != nil {
			return og, it, nil, true
		}
	}
	return nil, nil, bl.g.stdFuncByID(bl.g.srcFA().StdFuncOf(use.Impl.Method)), true
}
