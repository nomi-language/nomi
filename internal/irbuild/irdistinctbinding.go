package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// distinctBinding shares the wrapping projection and destructureBind's
// fresh-local delivery and rebind rule. The original statement owns its
// source position and Unit discard.
//
// The written type name (`Id`, `calendar.Days`) selects nothing: the checker
// requires it to name the value's distinct type and types the binding as
// that type's inner value, so the value's kind is the one to unwrap.
func (bl *irScalarBuilder) distinctBinding(t *ast.DistinctDestructure) bool {
	if t.Binding == nil || ast.IsDiscardName(t.Binding.Name) {
		bl.g.dc.note("a distinct destructure without a retained named binding")
		return false
	}
	src, k, _, ok := bl.lower(t.Value)
	if ok && irSingleVariantPayload(k) {
		return bl.singleVariantBinding(t, src, k.def)
	}
	if !ok {
		return false
	}
	if dt, isDistinct := bl.g.srcFA().PatternTypes[t].(*analysis.DistinctType); isDistinct && dt.Subtype {
		// `Port(n) = port`: a refinement's value is its parent's
		// (refinement.go).
		return bl.destructureBind(t, t.Binding.Name, t.Line, t.Col, k, func() ir.Temp { return src })
	}
	if k.tag != tagNamed || !irDistinctOverValue(k.def) {
		// The checker admits `Id(x) = value` only over a distinct type that
		// wraps a value or a single-variant enum, held, so retained.
		panic("irbuild: a distinct destructure over " + k.nomi())
	}
	inner := bl.distinctProjection(t, src, k, true, "irdistinctbinding.go distinctBinding")
	return bl.destructureBind(t, t.Binding.Name, t.Line, t.Col, k.def.inner, func() ir.Temp { return inner })
}

// singleVariantBinding lowers `E.V(x) = value` over an enum whose one variant
// is V: the pattern always matches, so x binds V's payload with no test, as
// a `case` arm's `E.V(x)` binds it. A struct-shaped V's payload is the record
// of its fields, and an embedded wrapping distinct's is the distinct's inner
// value (the checker's checkSingleVariantDestructure).
func (bl *irScalarBuilder) singleVariantBinding(t *ast.DistinctDestructure, src ir.Temp, d *typeDef) bool {
	v := &d.variants[0]
	var payload ir.Temp
	var pk kind
	if v.kind == "struct" {
		var ok bool
		if payload, pk, ok = bl.variantRecord(t, src, d, v); !ok {
			return false
		}
	} else {
		payload, pk = bl.variantPayload(t, src, d, v), v.payloads[0].k
		if irEmbedsValueDistinct(v) {
			payload = bl.distinctProjection(t, payload, pk, false, "irdistinctbinding.go singleVariantBinding")
			pk = v.embeds.inner
		}
	}
	return bl.destructureBind(t, t.Binding.Name, t.Line, t.Col, pk, func() ir.Temp { return payload })
}

// irSingleVariantPayload reports whether k is a retained enum with one
// variant that carries a payload: a struct-shaped variant's fields, or one
// value. A variant with none is the checker's error.
func irSingleVariantPayload(k kind) bool {
	if k.tag != tagNamed || !irRetainedEnumKind(k.def) || len(k.def.variants) != 1 {
		return false
	}
	v := &k.def.variants[0]
	return v.kind == "struct" || len(v.payloads) == 1
}

// destructureBind binds the name a distinct destructure (`Id(n) = v`)
// introduces to the value read produces, under the plain binding's rebind rule: a fresh
// identity of any kind, a function value included. A test body may rebind
// only a name it bound itself, under the test-body binding's rule
// (testBinding).
// The subject is read before any component binds.
// The name is written at (line, col).
func (bl *irScalarBuilder) destructureBind(t ast.Node, name string, line, col int, part kind, read func() ir.Temp) bool {
	sym := bl.sh.localSym(name)
	_, shadows := bl.g.lookup(name)
	_, bound := bl.bound[name]
	if shadows || bound {
		if bl.inTest && (shadows || !bound) {
			bl.g.dc.note("a rebind: " + name)
			return false
		}
		sym = ir.NewSymbol(name)
		bl.sh.syms[name] = sym
	}
	bind := ir.NewBind(bl.g.irNodePos(t), bl.f.NewTemp(), read(), sym)
	bl.b.Append(bind)
	bl.side(bind.Dst(), irScalarSide{k: part})
	bl.bound[name], bl.boundK[name] = bind.Dst(), part
	bl.declareBindAt(bind, part, line, col)
	return true
}
