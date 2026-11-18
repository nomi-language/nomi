package irbuild

// `==` and `!=` over nominal and structural values:
//
//   - a STRUCT runs its `impl Equatable`, derived or written, and compares
//     structurally when the program declares none;
//   - an ENUM or a DISTINCT runs a hand-written impl only; a derived impl or
//     none compares structurally;
//   - a record or a tuple compares structurally.
//
// Structural comparison is the VM's `ir.Compare` over the shape, which runs
// rt.Equal. A distinct is
// compared through its inner value and a tuple slot by slot, because
// `ir.Compare` admits neither shape and the VM's executor is not this
// package's to widen: structural equality on two distincts of one static type is its
// inner values' equality, and on two tuples it is every slot's.
//
// Which of the two `==` means is the checker's: it records, for each
// operator, the impl it calls or that it compares by shape
// (analysis.FileAnalysis.Operators), and equatableVerdict reads that record.
// Only an operator over a type parameter is resolved here, at its
// instance's kind, where a structural answer is chosen once the impl's
// absence is established, because a missed lookup that became a structural
// comparison would be a wrong answer. An impl this builder cannot call
// declines the comparison. `!=` is `ir.Not` over the same answer.

import (
	"slices"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// enumEquality answers `==`/`!=` on an enum. handled is false for a kind
// that is not a retained enum, and for one std's own Equatable compares:
// the caller tries its next route.
func (bl *irScalarBuilder) enumEquality(t *ast.Binary, op ir.CompareOp, lhs, rhs ir.Temp, k kind) (v ir.Temp, ok, handled bool) {
	if k.tag != tagNamed || k.def == nil || !k.def.isEnum || !irRetainedEnumKind(k.def) || irParamShape(k) != ir.ValVariant {
		return ir.NoTemp, false, false
	}
	if og, d, hand, known := bl.handWrittenEquatable(t, k); !known {
		return ir.NoTemp, false, true
	} else if hand && d == nil {
		// std's own impl: stdEquality's business.
		return ir.NoTemp, false, false
	} else if hand {
		bl.op = operatorLowering{route: routeImpl}
		v, ok := bl.equatableImplCall(t, op, lhs, rhs, k, og, d)
		return v, ok, true
	}
	// An `embeds` variant is an enum record whose one field is the payload;
	// rt.Equal unwraps it, so the variant-shaped
	// comparison answers for it too.
	bl.op = operatorLowering{route: routeStructural}
	return bl.equalityCompare(t, op, ir.ValVariant, lhs, rhs), true, true
}

// valueEquality answers `==`/`!=` on a distinct, a struct, a record or a
// tuple. handled is false for any other kind, and the caller tries its
// next route.
func (bl *irScalarBuilder) valueEquality(t *ast.Binary, op ir.CompareOp, lhs, rhs ir.Temp, k kind) (v ir.Temp, ok, handled bool) {
	// Structural, unless an impl's equal is called below.
	bl.op = operatorLowering{route: routeStructural}
	switch {
	case irRetainedRecordKind(k) || irRetainedTupleKind(k):
		v, ok := bl.tupleRecordEquality(t, op, lhs, rhs, k)
		return v, ok, true
	case k.tag != tagNamed || k.def == nil || isDecimalKind(k):
		return ir.NoTemp, false, false
	}
	d := k.def
	if d.isDistinct && !d.rtOpaque && irRetainedMarker(d) {
		// A zero-sized marker has one value, so two of them are equal,
		// which is rt.Equal's answer; a written Equatable impl still
		// decides for itself.
		og, impl, hand, known := bl.handWrittenEquatable(t, k)
		switch {
		case !known:
			return ir.NoTemp, false, true
		case hand:
			bl.op = operatorLowering{route: routeImpl}
			v, ok := bl.equatableImplCall(t, op, lhs, rhs, k, og, impl)
			return v, ok, true
		}
		c := ir.NewBool(bl.g.irPos(t.Line, t.Col), bl.f.NewTemp(), op != ir.OpNe)
		bl.b.Append(c)
		bl.side(c.Dst(), irScalarSide{k: kindBool, deferrable: true})
		return c.Dst(), true, true
	}
	if d.isDistinct {
		if d.rtOpaque || !irDistinctOverValue(d) {
			return ir.NoTemp, false, false
		}
		og, impl, hand, known := bl.handWrittenEquatable(t, k)
		switch {
		case !known:
			return ir.NoTemp, false, true
		case hand:
			bl.op = operatorLowering{route: routeImpl}
			v, ok := bl.equatableImplCall(t, op, lhs, rhs, k, og, impl)
			return v, ok, true
		}
		eq, ok := bl.structuralEqual(t, lhs, rhs, k)
		if !ok {
			return ir.NoTemp, false, true
		}
		return bl.equalityNegate(t, op, eq), true, true
	}
	if d.isEnum || !irRetainedStructKind(d) || irParamShape(k) != ir.ValStruct {
		// A std struct the VM holds as another shape, such as a Range, is
		// not compared here.
		return ir.NoTemp, false, false
	}
	og, impl, has, known := bl.equatableVerdict(t, k)
	if !known {
		return ir.NoTemp, false, true
	}
	if !has {
		return bl.equalityCompare(t, op, ir.ValStruct, lhs, rhs), true, true
	}
	if impl == nil {
		// A std impl, or one no table here holds: stdEquality's business,
		// or a decline.
		return ir.NoTemp, false, false
	}
	bl.op = operatorLowering{route: routeImpl}
	v, ok = bl.equatableImplCall(t, op, lhs, rhs, k, og, impl)
	return v, ok, true
}

// tupleRecordEquality answers `==`/`!=` on a retained record or tuple, k:
// a record is one structural comparison, and a tuple compares part by part.
func (bl *irScalarBuilder) tupleRecordEquality(t *ast.Binary, op ir.CompareOp, lhs, rhs ir.Temp, k kind) (ir.Temp, bool) {
	if irRetainedRecordKind(k) {
		return bl.equalityCompare(t, op, ir.ValStruct, lhs, rhs), true
	}
	eq, ok := bl.structuralEqual(t, lhs, rhs, k)
	if !ok {
		return ir.NoTemp, false
	}
	return bl.equalityNegate(t, op, eq), true
}

// equalityCompare appends one structural comparison of the given shape.
func (bl *irScalarBuilder) equalityCompare(t *ast.Binary, op ir.CompareOp, shape ir.ValShape, lhs, rhs ir.Temp) ir.Temp {
	c := ir.NewCompare(bl.g.irPos(t.Line, t.Col), bl.f.NewTemp(), op, shape, lhs, rhs)
	bl.b.Append(c)
	bl.side(c.Dst(), irScalarSide{k: kindBool})
	return c.Dst()
}

// equalityNegate turns an `==` answer into the operator's.
func (bl *irScalarBuilder) equalityNegate(t *ast.Binary, op ir.CompareOp, eq ir.Temp) ir.Temp {
	if op != ir.OpNe {
		return eq
	}
	n := ir.NewNot(bl.g.irPos(t.Line, t.Col), bl.f.NewTemp(), eq)
	bl.b.Append(n)
	bl.side(n.Dst(), irScalarSide{k: kindBool})
	return n.Dst()
}

// structuralEqual is structural equality over two values of kind k, built from the
// shapes `ir.Compare` admits: a distinct through its inner value and a tuple
// slot by slot, joined by `and`. Every operand is already a value, so the
// short circuit changes nothing observable.
func (bl *irScalarBuilder) structuralEqual(t *ast.Binary, lhs, rhs ir.Temp, k kind) (ir.Temp, bool) {
	switch {
	case k == kindInt || k == kindFloat || k == kindString || k == kindBool:
		return bl.equalityCompare(t, ir.OpEq, irParamShape(k), lhs, rhs), true
	case k == kindUnit:
		// Unit has one value, so a Unit slot is always equal.
		c := ir.NewBool(bl.g.irPos(t.Line, t.Col), bl.f.NewTemp(), true)
		bl.b.Append(c)
		bl.side(c.Dst(), irScalarSide{k: kindBool})
		return c.Dst(), true
	case isDecimalKind(k):
		return bl.equalityCompare(t, ir.OpEq, ir.ValDecimal, lhs, rhs), true
	case irHeldKind(k):
		return bl.equalityCompare(t, ir.OpEq, ir.ValIface, lhs, rhs), true
	case irByteValueKind(k):
		// rt.Equal compares a Byte or Bytes by content, which is the body
		// of std's own `impl Equatable` for each; binary's bytes route.
		return bl.equalityCompare(t, ir.OpEq, ir.ValContainer, lhs, rhs), true
	case irEqualityContainerKind(k) || irScalarRangeKind(k) || irStdHandleKind(k) || irDynamicKind(k) || irTypeWitnessKind(k):
		// A Range over a scalar is a container rt.Equal compares, a Regex
		// a handle it compares by pattern, a Dynamic a tree it compares
		// by contents, and a witness the type it names, as compareOperands'
		// routes say.
		return bl.equalityCompare(t, ir.OpEq, ir.ValContainer, lhs, rhs), true
	case k.tag == tagNamed && irRetainedMarker(k.def):
		// A marker has one value, so a marker slot is equal unless a
		// written Equatable impl says otherwise, as valueEquality decides.
		// An impl not yet known (one another unit declares) has no block
		// here, which equatableImplCall declines.
		if og, impl, hand, known := bl.g.handWrittenEquatableImpl(k); hand || !known {
			return bl.equatableImplCall(t, ir.OpEq, lhs, rhs, k, og, impl)
		}
		c := ir.NewBool(bl.g.irPos(t.Line, t.Col), bl.f.NewTemp(), true)
		bl.b.Append(c)
		bl.side(c.Dst(), irScalarSide{k: kindBool})
		return c.Dst(), true
	case irRetainedRecordKind(k):
		return bl.equalityCompare(t, ir.OpEq, ir.ValStruct, lhs, rhs), true
	case k.tag == tagNamed && irRetainedStructKind(k.def) && irParamShape(k) == ir.ValStruct:
		return bl.equalityCompare(t, ir.OpEq, ir.ValStruct, lhs, rhs), true
	case k.tag == tagNamed && irRetainedEnumKind(k.def) && irParamShape(k) == ir.ValVariant:
		return bl.equalityCompare(t, ir.OpEq, ir.ValVariant, lhs, rhs), true
	case k.tag == tagNamed && irDistinctOverValue(k.def) && !k.def.rtOpaque:
		l := bl.distinctProjection(t, lhs, k, false, "irequality.go structuralEqual")
		r := bl.distinctProjection(t, rhs, k, false, "irequality.go structuralEqual")
		return bl.structuralEqual(t, l, r, k.def.inner)
	case irRetainedTupleKind(k):
		var acc ir.Temp
		for i, part := range k.comp.parts {
			l := bl.tupleProjection(t, lhs, i, part)
			r := bl.tupleProjection(t, rhs, i, part)
			eq, ok := bl.structuralEqual(t, l, r, part)
			if !ok {
				return ir.NoTemp, false
			}
			if i == 0 {
				acc = eq
				continue
			}
			acc = bl.equalityAnd(t, acc, eq)
		}
		return acc, true
	}
	return ir.NoTemp, false
}

// equalityAnd joins two computed Bool answers with the shared short circuit.
func (bl *irScalarBuilder) equalityAnd(t *ast.Binary, lhs, rhs ir.Temp) ir.Temp {
	pos := bl.g.irPos(t.Line, t.Col)
	dst := bl.f.NewTemp()
	sc := ir.BeginShortCircuit(bl.f.Region, bl.b, ir.LogicAnd, pos, pos, pos, dst, lhs)
	rightExit := sc.Rhs()
	bl.b = sc.Finish(rightExit, pos, rhs)
	bl.side(dst, irScalarSide{k: kindBool})
	return dst
}

// equatableImplCall calls the `equal` of impl d, declared in og, over two
// values of kind k, and negates the answer for `!=`.
func (bl *irScalarBuilder) equatableImplCall(t *ast.Binary, op ir.CompareOp, lhs, rhs ir.Temp, k kind, og *gen, d *implDef) (ir.Temp, bool) {
	if og == nil || d == nil || !d.lowerable {
		return ir.NoTemp, false
	}
	it := d.items["equal"]
	if it == nil || !it.lowerable || len(it.params) != 2 || it.result != kindBool {
		return ir.NoTemp, false
	}
	for _, p := range it.params {
		if p.tag != tagNamed || p.def == nil || k.def == nil || p.def.decl != k.def.decl {
			return ir.NoTemp, false
		}
	}
	if u := irGenUnit(bl.g, og); og != bl.g && u < 0 && !irStdProgramGen(bl.g, og) {
		return ir.NoTemp, false
	}
	// Inside the impl's own `equal` this is a recursive call: on fields
	// of the type (a tree's children) it ends with the data, and the
	// checker rejects comparing the impl's own arguments
	// (internal/analysis/self_recursion.go, protocolErrors).
	sym := og.irCalleeSym(it, d.recv.nomi()+"."+it.name)
	call := ir.NewCall(bl.g.irNodePos(t), bl.f.NewTemp(), irCallSite(t), sym, lhs, rhs)
	bl.b.Append(call)
	bl.side(call.Dst(), irScalarSide{k: kindBool})
	return bl.equalityNegate(t, op, call.Dst()), true
}

// irStdProgramGen reports whether og is one of the program's gens a std
// instance g is lowered for: its symbols link by name, as a std instance's
// calls to a program's Debug impls do.
func irStdProgramGen(g, og *gen) bool {
	if g.stdModule == "" || g.stdInsts == nil {
		return false
	}
	for _, p := range g.stdInsts.program {
		if p == og {
			return true
		}
	}
	return false
}

// irGenUnit is the file unit og builds, or -1.
func irGenUnit(g, og *gen) int {
	if g.reg == nil {
		return -1
	}
	for i, x := range g.reg.gens {
		if x == og {
			return i
		}
	}
	return -1
}

// equatableImplOf finds the `impl Equatable` for k's declaration in this gen
// or, for a type the program declares elsewhere, in the gen that holds it.
func (g *gen) equatableImplOf(k kind) (*gen, *implDef) {
	if d := g.implsByIface["Equatable"][k]; d != nil {
		return g, d
	}
	if k.def != nil && k.def.decl != nil && g.stdModule != "" && g.stdInsts != nil {
		// A std instance at a program's type (`Iter.contains<Point>`): the
		// impl is the program's, in one of its gens.
		for _, og := range g.stdInsts.program {
			if og == nil {
				continue
			}
			if d := og.implsByIface["Equatable"][k]; d != nil {
				return og, d
			}
			for _, d := range og.implOrder {
				if d.ifaceName == "Equatable" && d.recv.tag == tagNamed && d.recv.def != nil && d.recv.def.decl == k.def.decl {
					return og, d
				}
			}
		}
	}
	if g.reg == nil || k.def == nil || k.def.decl == nil {
		return nil, nil
	}
	if k.def.instOrigin != nil {
		// A mirror of another file's generic instance: its impls are
		// registered against the owner's instance, never in implOrder.
		return g.instanceImpl(k.def, "Equatable", "equal")
	}
	for _, og := range g.reg.gens {
		if og == nil || og == g {
			continue
		}
		for _, d := range og.implOrder {
			if d.ifaceName == "Equatable" && d.recv.tag == tagNamed && d.recv.def != nil && d.recv.def.decl == k.def.decl {
				return og, d
			}
		}
	}
	return nil, nil
}

// equatableVerdict is how `==` at t compares two values of k, a declared
// type: through an impl (has), d of og when this program's files declare
// it and nil for std's own, or by shape. It reads the checker's record of
// the operator (operatorUse): the impl block of the function it names, as
// the gen that registered it holds it (recordedImplItem). An operator
// over a type parameter or over interface values, and one the builder
// synthesized, names none, and is resolved at k (instanceEquatable); ok
// is false when that answer cannot be established.
func (bl *irScalarBuilder) equatableVerdict(t *ast.Binary, k kind) (og *gen, d *implDef, has, ok bool) {
	use := bl.g.operatorUse(t)
	if use == nil || use.Form == analysis.OperatorPerInstance || use.Form == analysis.OperatorDispatched {
		return bl.g.instanceEquatable(k)
	}
	if use.Form != analysis.OperatorByImpl || use.Impl == nil {
		return nil, nil, false, true
	}
	if og, it := bl.g.recordedImplItem(use.Impl.Method, nil, k); it != nil {
		return og, it.impl, true, true
	}
	// std's own impl, which stdEquality calls.
	return nil, nil, true, true
}

// handWrittenEquatable is equatableVerdict for an enum or a distinct, whose
// derived impl compares by shape: hand is a hand-written impl, d nil for
// std's own.
func (bl *irScalarBuilder) handWrittenEquatable(t *ast.Binary, k kind) (og *gen, d *implDef, hand, ok bool) {
	og, d, has, known := bl.equatableVerdict(t, k)
	if !has || !known {
		return nil, nil, false, known
	}
	if d == nil {
		use := bl.g.operatorUse(t)
		return nil, nil, use != nil && use.Impl != nil && !use.Impl.Derived(), true
	}
	return og, d, !d.synth, true
}

// instanceEquatable is equatableVerdict at an instance's kind k, for an
// operator the checker resolved over a type parameter: the impl the
// program's tables hold for k, or its established absence.
func (g *gen) instanceEquatable(k kind) (og *gen, d *implDef, has, known bool) {
	if k.def != nil && !k.def.isEnum && !k.def.isDistinct {
		if g.noEquatableImpl(k) {
			return nil, nil, false, true
		}
		og, d = g.equatableImplOf(k)
		return og, d, true, true
	}
	og, d, hand, known := g.handWrittenEquatableImpl(k)
	if !hand {
		// A derived impl of an enum or distinct compares by shape.
		return nil, nil, false, known
	}
	return og, d, true, known
}

// handWrittenEquatableImpl reports the hand-written `impl Equatable` for an
// enum or distinct, program-wide. known is false when the absence of one
// cannot be established: a table still short of its declarations, or a std
// declaration whose impls this builder does not classify.
func (g *gen) handWrittenEquatableImpl(k kind) (og *gen, d *implDef, hand, known bool) {
	og, d = g.equatableImplOf(k)
	if d != nil {
		return og, d, !d.synth, true
	}
	if k.def.decl != nil && g.reg != nil && g.reg.byDecl[k.def.decl] != nil {
		// A user declaration: every unit's table is searched above, and
		// declaresEquatable answers "declared" while any is incomplete.
		return nil, nil, false, !g.reg.declaresEquatable(k.def.decl)
	}
	if k.def.foreign != "" {
		return nil, nil, false, false
	}
	if g.std != nil && len(g.std.byIface["Equatable.equal"][k]) > 0 {
		// std declares no hand-written Equatable on an enum or a distinct
		// (see handWrittenNominalEquatable), so a std impl is derived.
		return nil, nil, false, true
	}
	return nil, nil, false, true
}

// bareVariantOwnKind types a payload-free prelude variant written with no
// expected type, `None == None` or `Maybe.equal(None, None)`: the checker's
// solution for it when there is one, and otherwise the instance over Unit.
// A payload-free variant's value is the same whatever the type arguments are,
// so the choice decides the temporary's stated type and nothing the program
// can observe.
func (bl *irScalarBuilder) bareVariantOwnKind(n ast.Node) (kind, bool) {
	name, line, col, ok := preludeValueName(n)
	if !ok {
		return kindInvalid, false
	}
	a, sym, vs, ok := bl.g.resolvedPreludeVariant(name, line, col)
	if !ok || vs.carries() {
		return kindInvalid, false
	}
	args, ok := bl.g.checkedPreludeArgs(a, sym)
	if !ok {
		// The type the checker gave this value, once inference solved it
		// (`if c { None } else { Some(2.5) }` makes this None a
		// Maybe<Float>).
		if k, solved := bl.g.recordedPreludeKind(n, a); solved {
			return k, true
		}
		args = make([]kind, len(a.spec.params))
		for i := range args {
			args[i] = kindUnit
		}
	}
	k := bl.g.preludeInstance(a, args)
	if k.tag != tagNamed || !irRetainedEnumKind(k.def) {
		// args are checkedPreludeArgs', each a retained prelude payload
		// (irRetainedPreludePayload), or Unit, and a prelude instance over
		// such payloads is retained, as Task.outcome's is (taskCall).
		panic("bareVariantOwnKind: " + name + " at " + k.nomi() + ", outside the retained domain")
	}
	return k, true
}

// equatableContainerOwner is the std container `Equatable.equal(a, b)`
// compares, by the checker's instantiation of the call: "List", "Vector",
// "Map", "Maybe" or "Result", or "" for anything else.
func (bl *irScalarBuilder) equatableContainerOwner(t *ast.Call) string {
	ft := bl.g.checkedCallSignature(t)
	if ft == nil || len(ft.Params) != 2 {
		return ""
	}
	k := bl.g.project(ft.Params[0])
	if _, vector := vectorElem(k); vector {
		return "Vector"
	}
	switch k.tag {
	case tagList:
		return "List"
	case tagMap:
		return "Map"
	}
	if k.tag != tagNamed || k.def == nil || k.def.preludeOf == nil {
		return ""
	}
	switch k.def.preludeOf.spec {
	case preludeSpecFor("std/maybe", "Maybe"):
		return "Maybe"
	case preludeSpecFor("std/results", "Result"):
		return "Result"
	}
	return ""
}

// containerEqualCall lowers `List.equal(a, b)`, `Vector.equal`, `Map.equal` and
// `Maybe.equal(a, b)` to
// the comparison `a == b` is. The first is std's
// `impl Equatable for List<T>`, whose body is `a == b` over two lists and so
// structural; and the second is with Maybe's derived impl, which agrees with
// structural comparison wherever the payload has no hand-written impl — the
// set irPreludeEqualityKind admits.
//
// It owns the call once the owner and method match: the operands are lowered
// here, with a bare `None` typed by bareVariantOwnKind, and cannot be lowered
// a second time by a later arm.
func (bl *irScalarBuilder) containerEqualCall(t *ast.Call, owner string) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	if (owner == "Maybe" || owner == "Result") && bl.recording == 0 && !bl.preludeEqualStructural(t) {
		// `Maybe.equal(a, b)` over payloads whose own impls decide (a
		// struct with a derived Equatable) or of two instances an embedded
		// value tells apart (`Some(circle)`, `Some(shape)`): the prelude
		// wrapper's Equatable is derived, so the call is `a == b`, lowered
		// as the operator is.
		return bl.compare(&ast.Binary{Op: "==", Left: t.Args[0], Right: t.Args[1], Line: t.Line, Col: t.Col}, ir.OpEq)
	}
	// kindInvalid: sentinel — the operand at this position is not bare.
	bare := []kind{kindInvalid, kindInvalid}
	for i, arg := range t.Args {
		if !bl.bareEqualityOperand(arg, ir.OpEq) {
			continue
		}
		k, ok := bl.bareVariantOwnKind(arg)
		if !ok {
			return no()
		}
		bare[i] = k
	}
	saved := bl.qualBare
	bl.qualBare = bare
	args := bl.irQualLowerArgs(t)
	bl.qualBare = saved
	if !args.ok || len(args.kinds) != 2 {
		return no()
	}
	lk, rk := args.kinds[0], args.kinds[1]
	var shape ir.ValShape
	switch owner {
	case "List":
		if lk != rk || !irEqualityListKind(lk) {
			return no()
		}
		shape = ir.ValContainer
	case "Vector", "Map":
		// std's `impl Equatable` for both is `a == b`, structural.
		if lk != rk || !irEqualityContainerKind(lk) {
			return no()
		}
		shape = ir.ValContainer
	case "Maybe", "Result":
		// Result's Equatable is derived, like Maybe's, so it agrees with
		// structural comparison over the payloads irPreludeEqualityKind admits.
		spec := preludeSpecFor("std/maybe", "Maybe")
		if owner == "Result" {
			spec = preludeSpecFor("std/results", "Result")
		}
		maybe := func(k kind) bool {
			return k.tag == tagNamed && k.def != nil && k.def.preludeOf != nil && k.def.preludeOf.spec == spec
		}
		if !maybe(lk) || !maybe(rk) {
			return no()
		}
		if rk != lk {
			// A bare `None` typed over Unit beside a solved operand: the
			// value is the same, so it is retyped to the other side's.
			at, want := 1, lk
			// kindInvalid: sentinel — the operand at this position is not bare.
			if bare[0] != kindInvalid {
				at, want = 0, rk
			}
			// kindInvalid: sentinel — neither operand is bare.
			if at == 1 && bare[1] == kindInvalid {
				panic("irbuild: containerEqualCall: the loop above sets at to the operand that is bare, so at == 1 implies bare[1] is set")
			}
			v, k, _, ok := bl.preludeBareValue(t.Args[at], want)
			if !ok {
				return no()
			}
			args.temps[at], args.kinds[at] = v, k
			lk, rk = args.kinds[0], args.kinds[1]
		}
		if !bl.g.irPreludeEqualityKind(rk) || lk != rk {
			return no()
		}
		shape = ir.ValVariant
	default:
		panic("irbuild: containerEqualCall: reached for " + owner + ", which equatableContainerOwner does not name")
	}
	c := ir.NewCompare(bl.g.irPos(t.Line, t.Col), bl.f.NewTemp(), ir.OpEq, shape, args.temps[0], args.temps[1])
	bl.b.Append(c)
	bl.side(c.Dst(), irScalarSide{k: kindBool})
	return c.Dst(), kindBool, false, true
}

// preludeEqualStructural reports whether the checker typed both operands of
// a `Maybe.equal` or `Result.equal` call as one instance whose payloads
// compare structurally (irPreludeEqualityKind), which containerEqualCall
// compares directly.
func (bl *irScalarBuilder) preludeEqualStructural(t *ast.Call) bool {
	if len(t.Args) != 2 {
		return true
	}
	tl, tr := bl.g.checkedExprType(t.Args[0]), bl.g.checkedExprType(t.Args[1])
	if tl == nil || tr == nil {
		return true
	}
	l, r := bl.g.project(tl), bl.g.project(tr)
	return l == r && bl.g.irPreludeEqualityKind(l)
}

// irEqualityListKind is a list `==` compares with rt.Equal: equality never
// dispatches on a list, whatever its elements, so every list the builder
// represents compares structurally, with an element of a declared type
// compared through its own impl (vm/keys.go). That includes a list of a
// distinct over a tuple, which only irRetainedValueKind admits. A list of
// functions has no equality, so the checker rejects `==` before this.
func irEqualityListKind(k kind) bool {
	return k.tag == tagList && (irRetainedListKind(k) || irListTransportKind(k) || irRetainedValueKind(k))
}

// irEqualityContainerKind is a list, vector, map or set `==` compares with
// structural equality: equality dispatches on none of them (std's
// `impl Equatable` for Vector and Map is `a == b` itself), and the VM's
// `ir.Compare` over a container runs rt.Equal.
func irEqualityContainerKind(k kind) bool {
	if _, vector := vectorElem(k); vector {
		// Any element: std's `impl Equatable for Vector<T>` is `a == b`,
		// and rt.Equal on a vector never dispatches.
		return true
	}
	return irEqualityListKind(k) || irRetainedVectorKind(k) ||
		irRetainedMapKind(k) || irMapTransportKind(k) ||
		// std's Set Equatable is `a.items == b.items`, the membership maps'
		// structural equality, which rt.Equal over the Set record answers.
		irRetainedSetKind(k)
}

// existentialDebugImpls names the Debug body of every type implementing k's
// interface in this unit (in every unit of the program, for a std instance
// body), as nestedDebugImpls names a container's leaves.
// Any implementer whose Debug the renderer cannot name declines, and so
// does an interface nothing implements or boxes into, except std's
// Display: a scalar or a std type enters it unboxed and unrecorded
// (irErases), and renders as itself. A box whose value holds k itself (a
// `List<Display>` boxed into Display) names k's implementers once: the
// walk that reaches k again inside them adds nothing.
func (bl *irScalarBuilder) existentialDebugImpls(k kind) ([]ir.DebugImpl, bool) {
	if irConjKind(k) {
		// A conjunction holds a value of a type implementing every member,
		// so the implementers of one name its Debug.
		return bl.existentialDebugImpls(k.comp.parts[0])
	}
	bl.g.noteDebugRendered(k)
	if bl.g.debugImplsVisiting[k] {
		return nil, true
	}
	if bl.g.debugImplsVisiting == nil {
		bl.g.debugImplsVisiting = map[kind]bool{}
	}
	bl.g.debugImplsVisiting[k] = true
	defer delete(bl.g.debugImplsVisiting, k)
	if s := bl.g.stdInsts; bl.g.stdModule != "" && s != nil && len(s.program) > 0 && k.iface != nil {
		// A std instance's body at a program's interface or at std's
		// Display or Debug (`List.inspect<Show>`, `List.inspect<Debug>`):
		// the implementers and boxes are the program's, in every unit.
		var impls []ir.DebugImpl
		seen := map[ir.DebugImpl]bool{}
		held := false
		for _, og := range s.program {
			if og == nil {
				continue
			}
			got, found, ok := (&irScalarBuilder{g: og}).unitExistentialDebugImpls(k, false)
			if !ok {
				return nil, false
			}
			held = held || found
			for _, im := range got {
				if !seen[im] {
					seen[im] = true
					impls = append(impls, im)
				}
			}
		}
		return impls, held || irStdDisplayExistential(k)
	}
	impls, found, ok := bl.unitExistentialDebugImpls(k, true)
	if !ok {
		return nil, false
	}
	if reg := bl.g.reg; reg != nil && k.iface != nil {
		// The program's other files implement and box into the interface
		// too: `struct Pool { conn: Conn }` in the file that declares
		// Conn, and `impl Conn for Memory` in the file that builds one.
		seen := make(map[ir.DebugImpl]bool, len(impls))
		for _, im := range impls {
			seen[im] = true
		}
		for _, og := range reg.gens {
			if og == nil || og == bl.g {
				continue
			}
			got, held, ok := (&irScalarBuilder{g: og}).unitExistentialDebugImpls(k, false)
			if !ok {
				return nil, false
			}
			found = found || held
			for _, im := range got {
				if !seen[im] {
					seen[im] = true
					impls = append(impls, im)
				}
			}
		}
	}
	return impls, found || irStdDisplayExistential(k)
}

// unitExistentialDebugImpls is existentialDebugImpls over this unit's impls
// and boxes. same says k's interface is this unit's own def; otherwise an
// impl of the interface is one of its declaration at k's arguments. found
// says the unit implements or boxes into the interface; ok is false when
// some implementer's Debug cannot be named.
func (bl *irScalarBuilder) unitExistentialDebugImpls(k kind, same bool) (impls []ir.DebugImpl, found, ok bool) {
	of := func(d *ifaceDef) bool {
		if same {
			return d == k.iface
		}
		return d != nil && sameIfaceInstance(d, k.iface)
	}
	// The impl blocks this unit declares, and those it registered at each
	// instance of a generic type it declares (`impl Labeled for Bx<T>` at
	// Bx<Int>, registerInstanceImpls), whose template block is no
	// implementer of its own.
	implementers := slices.Clone(bl.g.implOrder)
	for _, inst := range bl.g.genericImplQueue {
		implementers = append(implementers, inst.impl)
	}
	for _, d := range implementers {
		if !of(implIface(d)) || d.recv.tag != tagNamed || d.recv.def == nil {
			continue
		}
		nested, ok := bl.nestedDebugImpls(named(d.recv.def))
		if !ok {
			// An `embeds` enum enters the interface boxed under its name.
			nested, ok = bl.boxedEnumDebugImpls(named(d.recv.def))
		}
		if !ok && !irDebugValueKind(d.recv) {
			// A std container instance with no declared leaf (an impl for
			// `Maybe<Int>` or `Vector<Int>`) renders structurally.
			return nil, false, false
		}
		impls = append(impls, nested...)
	}
	// A container or `embeds` enum this unit boxes into the interface
	// (irboxed.go): the box renders as its value, whose nested declared
	// types are named as a container's leaves are.
	boxed := false
	for _, key := range bl.g.boxes.order {
		if p := bl.g.boxes.plans[key]; p == nil || !of(key.iface) {
			continue
		}
		nested, ok := bl.nestedDebugImpls(key.have)
		if !ok {
			nested, ok = bl.boxedEnumDebugImpls(key.have)
		}
		if !ok && !irDebugValueKind(key.have) {
			return nil, false, false
		}
		impls = append(impls, nested...)
		boxed = true
	}
	for d, kinds := range bl.g.stdProgHeld {
		// A std type held unboxed as a std interface (stdprogiface.go)
		// renders as itself.
		if of(d) && len(kinds) > 0 {
			boxed = true
		}
	}
	// Every value the checker typed entering the interface in this unit's
	// source, whether or not the body that boxes it is lowered yet: a body
	// lowered before the one that boxes a List into it (a derived Debug, a
	// function declared first) names the same implementers.
	for _, e := range bl.g.checkedErasures() {
		if !of(e.iface) {
			continue
		}
		for _, have := range e.kinds {
			nested, ok := bl.nestedDebugImpls(have)
			if !ok {
				nested, ok = bl.boxedEnumDebugImpls(have)
			}
			if !ok && !irDebugValueKind(have) {
				return nil, false, false
			}
			impls = append(impls, nested...)
			boxed = true
		}
	}
	return impls, len(impls) != 0 || boxed, true
}

// recordedPreludeKind is the instance of a's prelude enum the checker
// recorded as n's type, or false.
func (g *gen) recordedPreludeKind(n ast.Node, a *preludeAnchor) (kind, bool) {
	if g.fa == nil {
		return kindInvalid, false
	}
	et, ok := resolvedEnumType(g.srcFA().ExprTypes[n])
	if !ok || len(et.TypeArgs) != len(a.spec.params) {
		return kindInvalid, false
	}
	args := make([]kind, len(et.TypeArgs))
	for i, ty := range et.TypeArgs {
		args[i] = g.project(ty)
		if !irRetainedPreludePayload(args[i]) {
			return kindInvalid, false
		}
	}
	k := g.preludeInstance(a, args)
	if k.tag != tagNamed || k.def == nil || k.def.preludeOf == nil || k.def.preludeOf.spec != a.spec || !irRetainedEnumKind(k.def) {
		return kindInvalid, false
	}
	return k, true
}

// resolvedEnumType is ty, through solved inference variables, as an enum.
func resolvedEnumType(ty analysis.Type) (*analysis.EnumType, bool) {
	for {
		tv, isVar := ty.(*analysis.TypeVar)
		if !isVar || tv.Resolved == nil {
			break
		}
		ty = tv.Resolved
	}
	et, ok := ty.(*analysis.EnumType)
	return et, ok && et != nil
}

// operatorUse is the checker's record of what the operator t means, nil
// for an operator over a primitive and for one the builder synthesized:
// inside an instance, the record at the instance's types where the
// checker resolves it there (operatorUseAt), so an operator over a type
// parameter reaches the impl a written one at that type does.
func (g *gen) operatorUse(t ast.Node) *analysis.OperatorUse {
	use, _ := g.operatorUseAt(t)
	return use
}

// operatorRecord is the record the checker made for the operator t
// (analysis.FileAnalysis.Operators), as the body was checked.
func (g *gen) operatorRecord(t ast.Node) *analysis.OperatorUse {
	fa := g.srcFA()
	if fa == nil || t == nil {
		return nil
	}
	return fa.Operators[t]
}
