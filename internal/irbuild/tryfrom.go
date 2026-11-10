package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// A `?` that converts its error (spec §11 *Propagating with `?`*, rule 3).
//
// The checker applies the boundary error type F's `impl From<E>` at a `?`
// on a `Result<T, E>` whose E does not inhabit F, and records it on the
// `?`'s hover symbol: TryOpInfo.Convert, with the impl's `from` as the
// symbol's DispatchImpl (analysis's try_from.go). The `?` lowers as
//
//	case x { Ok(v) -> v, Err(e) -> return Err(F.from(e)) }
//
// the Err edge calling the impl through the same plan a written
// `F.from(e)` takes (qualImplPlan for a receiver this file names,
// qualSiblingIfaceImplPlan for another file's), and leaving through an
// ir.Try of the rebuilt `Err`, so every delivery a plain `?` gets (a `defer`
// run on the way out, a `with` restored) is the same. The Try always
// propagates; the edge after it is never taken.

// recordedTryConversion is the `?`'s hover symbol when the checker applies a
// `From` impl at it, else nil.
func (g *gen) recordedTryConversion(t *ast.TryOp) *analysis.Symbol {
	if g.fa == nil {
		return nil
	}
	sym := g.srcFA().References[analysis.Pos{Line: t.Line, Col: t.Col}]
	if sym == nil || sym.Kind != analysis.SymbolTryOp || sym.TryOp == nil || sym.TryOp.Convert == nil || sym.DispatchImpl == nil {
		return nil
	}
	return sym
}

// convertingTry lowers a converting `?` whose operand, a Result of kind k,
// is already in src.
func (bl *irScalarBuilder) convertingTry(t *ast.TryOp, operand, whole ast.Node, src ir.Temp, k kind, pure bool, conv *analysis.Symbol) (ir.Temp, kind, bool, bool) {
	no := func(why string) (ir.Temp, kind, bool, bool) {
		bl.g.dc.note(why)
		return ir.NoTemp, kindInvalid, false, false
	}
	d := k.def
	if !irTryBoundaryKind(bl.returnKind) {
		return no("a converting `?` whose boundary is not a Result")
	}
	bd := bl.returnKind.def
	if bd.preludeOf.spec != d.preludeOf.spec || len(bd.variants) != 2 || len(d.variants) != 2 {
		return no("a converting `?` whose operand and boundary are not both Results")
	}
	okV, errV, bErr := &d.variants[0], &d.variants[1], &bd.variants[1]
	if len(okV.payloads) != 1 || len(errV.payloads) != 1 || len(bErr.payloads) != 1 {
		return no("a converting `?` over a Result of another shape")
	}
	if !pure {
		cp := ir.NewCopy(bl.g.irNodePos(operand), bl.f.NewTemp(), src)
		bl.b.Append(cp)
		bl.side(cp.Dst(), irScalarSide{k: k, copy: irCopyForce})
		src = cp.Dst()
	}
	pos := bl.g.irNodePos(t)
	test := bl.variantTest(t, src, d, errV)
	bl.b.Append(test)
	bl.side(test.Dst(), irScalarSide{k: kindBool})
	failed := bl.f.NewBlock(pos, "try convert")
	next := bl.f.NewBlock(pos, "try unwrap")
	bl.b.SetTerm(ir.NewBranch(pos, test.Dst(), failed.ID(), next.ID()))
	bl.b = failed
	e := bl.variantPayload(t, src, d, errV)
	f, ok := bl.fromCall(t, e, errV.payloads[0].k, bErr.payloads[0].k)
	if !ok {
		return no("a converting `?` whose `From` impl does not lower: " + conv.TryOp.Convert.Label())
	}
	made, _, _, _ := bl.variantValue(t, bd, bErr, []ir.Temp{f}, false)
	bl.b.Append(ir.NewTry(pos, made, renderNode(whole)))
	bl.b.SetTerm(ir.NewJump(pos, next.ID()))
	bl.b = next
	v := bl.variantPayload(whole, src, d, okV)
	return v, okV.payloads[0].k, true, true
}

// fromCall calls the `from` of the boundary error type's `From` impl the
// checker chose on e, of kind ek, for a value of kind fk. The call is
// written at the `?`, whose reference carries the impl (dispatchedImpl).
func (bl *irScalarBuilder) fromCall(t *ast.TryOp, e ir.Temp, ek, fk kind) (ir.Temp, bool) {
	owner := kindOwnerName(fk)
	if owner == "" {
		return ir.NoTemp, false
	}
	call := &ast.Call{
		Func: &ast.FieldAccess{
			Object: &ast.TypeIdent{Name: owner, Line: t.Line, Col: t.Col},
			Field:  &ast.Ident{Name: "from", Line: t.Line, Col: t.Col},
			Line:   t.Line, Col: t.Col,
		},
		Args: []ast.Node{t},
		Line: t.Line,
		Col:  t.Col,
	}
	args := irQualArgs{temps: []ir.Temp{e}, kinds: []kind{ek}, mobile: []bool{true}, ok: true}
	var plan *irQualPlan
	if bl.g.qualifierKind(owner) == fk {
		plan = bl.qualImplPlan(call, args, owner, "from")
	}
	if plan == nil && fk.def != nil {
		plan = bl.qualSiblingIfaceImplPlan(call, args, fk.def, "from", "From")
	}
	if plan == nil || plan.result != fk {
		return ir.NoTemp, false
	}
	v, rk, _, ok := bl.qualEmit(call, args, plan)
	return v, ok && rk == fk
}

// kindOwnerName is the name a type-qualified call on a value of kind k
// writes as its qualifier: a declared type's own name, or a scalar's.
func kindOwnerName(k kind) string {
	switch k {
	case kindInt:
		return "Int"
	case kindFloat:
		return "Float"
	case kindString:
		return "String"
	case kindBool:
		return "Bool"
	}
	if k.tag == tagNamed && k.def != nil {
		return k.def.nomi
	}
	return ""
}
