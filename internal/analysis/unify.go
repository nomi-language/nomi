package analysis

import (
	"fmt"
	"maps"
)

// Unify attempts to make two types equal by resolving type variables.
// It also handles TypeParam_ bindings via the optional subs map: when a TypeParam_
// is encountered, it's bound in subs (or checked for consistency if already bound).
// Pass nil for subs if no type param resolution is needed.
func Unify(a, b Type) error {
	return unifyFull(a, b, nil, nil, nil)
}

// UnifyWith is like Unify but also resolves TypeParam_ pointers into the subs
// map. Subs is keyed by *TypeParam_ pointer identity rather than name so that
// distinct scopes carrying same-named type parameters (e.g. Option<T> and
// Result<T, E>) don't collide.
func UnifyWith(a, b Type, subs map[*TypeParam_]Type) error {
	return unifyFull(a, b, subs, nil, nil)
}

// UnifyWithImpls is like UnifyWith but also knows which types implement which
// interfaces, enabling concrete-vs-interface unification (e.g. List<Int> against
// Iter<T> binds T to Int). Pass a slice of impls maps in lookup order
// (e.g. file-local impls first, then stdlib impls). `implTypeArgs` is the
// parallel slice of file-local + stdlib interface type-argument templates
// ([type][iface]→template), used by `unifyInterfaceAgainstConcrete` to bind any
// generic interface's type parameters from a concrete receiver (Iter's
// element type is one ordinary entry — its `T` solves from `each_while?`'s
// declared `yield: (T) -> Bool` parameter like every other interface).
func UnifyWithImpls(a, b Type, subs map[*TypeParam_]Type, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs) error {
	return unifyFull(a, b, subs, impls, implTypeArgs)
}

func unifyFull(a, b Type, subs map[*TypeParam_]Type, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs) error {
	return unifyIn(unifySym, a, b, subs, impls, implTypeArgs, nil)
}

// UnifyInto unifies have, the type of a value, with want, the type of the
// position it flows into (a parameter, an annotated binding, a field, a list
// element, a result), and admits a function value whose type is assignable to
// want's: a function type `(P1) -> R1` is assignable to `(P2) -> R2` when each
// P2 is assignable to its P1 (parameters are contravariant) and R1 is
// assignable to R2 (results are covariant). Inside a function type,
// "assignable" is the same, a covariant conversion of a type argument
// included (spec §5 *Covariant conversion*): the conversions the IR
// builder's adapter closure performs on each argument and the result
// (irbuild/irfuncwiden.go). Below the top, type arguments convert by
// their parameters' variance (unifyArg). rigid holds the type parameters of the
// function being checked, by name: types there, never solved in subs.
func UnifyInto(want, have Type, subs map[*TypeParam_]Type, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs, rigid map[string]*TypeParam_) error {
	return unifyIn(unifyAssign, want, have, subs, impls, implTypeArgs, rigid)
}

// unifyMode is how unifyIn compares two types.
type unifyMode uint8

const (
	// unifySym has no direction: a join of two branches, two list elements,
	// two operands. Outside function types it admits interface against
	// concrete and enum against embedded type either way round. Two function
	// types meet strictly, since neither may be widened into the other
	// without knowing which flows where.
	unifySym unifyMode = iota
	// unifyStrict equates two types up to inference variables and type
	// parameters: no interface admits a concrete type and no enum an
	// embedded one. A function's parameter or result is compared this way
	// when nothing says which way the value flows.
	unifyStrict
	// unifyAssign is UnifyInto: a is the expected type and b the actual one.
	// An embedded type enters its enum only from b, never a's embedded type
	// from b's enum: a Shape may hold another variant, so it is not a Circle
	// until a match says so.
	unifyAssign
	// unifyAssignIn is unifyAssign inside a function type: a is expected and
	// b actual, and only b into a is admitted.
	unifyAssignIn
	// unifyAssignCo is unifyAssign inside a covariant position: a
	// container's or a declared generic type's covariant type argument
	// (spec §5 *Covariant conversion*), a tuple's elements, a record's
	// fields, a function type's result, and swapped (b expected, a actual)
	// at a contravariant one. a is expected and b actual: a value enters
	// an interface (boxed where its type does not name its impl), a
	// function another whose parameters and result convert, an embedded
	// type its enum, and a collection an Iter, each of which the builder
	// does element by element (internal/irbuild, irembedsrebuild.go).
	unifyAssignCo
	// unifyAssignExact is unifyAssign inside an invariant type argument:
	// a declared generic type's parameter its fields both hold and take,
	// a std struct's or host type's, or an interface's other than Iter's.
	// No interface admits a concrete type, a type parameter or a
	// collection (as an Iter), no enum an embedded type, and a function
	// type meets another strictly.
	unifyAssignExact
)

// iterElem is the mode for std Iter's element type, met by another Iter's
// or by the element type of a concrete type viewed as an Iter. Inside a
// function type it stays unifyAssignIn: an Iter only hands its elements
// out, and the builder's adapter converts a List of Lists where an
// `Iter<Iter<T>>` is expected as a direct call's argument does
// (irfuncwiden.go). Every other interface's type argument is declNested's.
func (m unifyMode) iterElem(iface *InterfaceType) unifyMode {
	if isStdIterType(iface) {
		switch m {
		case unifyAssignIn:
			return unifyAssignIn
		case unifyAssign, unifyAssignCo:
			// An Iter only hands its elements out, so its element fits
			// as a value does at the top: a List<Int> is an
			// Iter<Display> (spec §5 *Assignability*). Under an invariant
			// type argument it compares exactly, as the Iter itself does.
			return unifyAssign
		}
	}
	return m.declNested()
}

// widensSubtype reports whether m admits a subtype's value where one
// of its ancestors is expected: where a value flows one known way and
// converts (subtype.go).
func (m unifyMode) widensSubtype() bool {
	switch m {
	case unifyAssign, unifyAssignIn, unifyAssignCo:
		return true
	}
	return false
}

// nested is the mode for a covariant type argument: a List's, Vector's,
// Set's, Option's or Result's, a Map's key and value, and a declared
// generic type's covariant parameter (unifyArg).
func (m unifyMode) nested() unifyMode {
	switch m {
	case unifyStrict:
		return unifyStrict
	case unifyAssign, unifyAssignCo, unifyAssignIn:
		return unifyAssignCo
	case unifyAssignExact:
		return m
	}
	return unifySym
}

// declNested is the mode for an invariant type argument, which compares
// exactly but for `embeds`.
func (m unifyMode) declNested() unifyMode {
	switch m {
	case unifyStrict, unifyAssignIn:
		return unifyStrict
	case unifyAssign, unifyAssignCo, unifyAssignExact:
		return unifyAssignExact
	}
	return unifySym
}

// field is the mode for a tuple's elements and a record's fields, which
// convert as the value does: `(1, Pt{x: 5})` returned as a `(Int, Named)`.
// Under an invariant type argument they stay exact.
func (m unifyMode) field() unifyMode {
	switch m {
	case unifyStrict:
		return unifyStrict
	case unifyAssign, unifyAssignCo, unifyAssignIn:
		return unifyAssignCo
	case unifyAssignExact:
		return m
	}
	return unifySym
}

// rebound is the mode a type parameter's existing binding meets another type
// in. A parameter bound to a function type joins another function type
// strictly: `pick(c, f, g)` with `fn pick<T>(c: Bool, a: T, b: T) -> T` widens
// neither function's parameters into the other's.
func (m unifyMode) rebound(existing Type) unifyMode {
	if _, isFunc := resolveTypeVar(existing).(*FuncType); isFunc {
		return unifyStrict
	}
	return m
}

func unifyIn(m unifyMode, a, b Type, subs map[*TypeParam_]Type, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs, rigid map[string]*TypeParam_) error {
	if a == nil || b == nil {
		return nil
	}

	a = resolveTypeVar(a)
	b = resolveTypeVar(b)

	// `()` and Unit are two spellings of "no value" — the checker infers an
	// empty tuple for a FuncType return whose body is Unit-typed. Collapse the
	// empty tuple to the Unit singleton on both sides so the PrimitiveType case
	// below sees Unit ≡ Unit instead of TupleType vs PrimitiveType (which would
	// spuriously fail, e.g. `(Display) -> ()` vs `(Display) -> Unit`).
	if isEmptyTuple(a) {
		a = TypeUnit
	}
	if isEmptyTuple(b) {
		b = TypeUnit
	}

	// Same TypeParam_ on both sides — trivially equal when pointer-identical.
	if tpa, ok1 := a.(*TypeParam_); ok1 {
		if tpb, ok2 := b.(*TypeParam_); ok2 && tpa == tpb {
			return nil
		}
	}

	// When there's no subs map (caller doesn't want TypeParam_ recording),
	// TypeVar binding takes precedence over TypeParam_. Without this, a
	// nil-subs unify between a TypeVar and a TypeParam_ would silently
	// no-op (TypeParam_ branch requires subs, TypeVar branch is reached
	// later but only fires when neither side is a TypeParam_).
	if subs == nil {
		if _, isVarA := a.(*TypeVar); isVarA {
			if _, isTPB := b.(*TypeParam_); isTPB {
				a.(*TypeVar).Resolved = b
				return nil
			}
		}
		if _, isVarB := b.(*TypeVar); isVarB {
			if _, isTPA := a.(*TypeParam_); isTPA {
				b.(*TypeVar).Resolved = a
				return nil
			}
		}
	}

	// An interface against a type parameter bounded by it solves the
	// interface's type arguments from the bound's before the parameter binds.
	if iface, ok := a.(*InterfaceType); ok && subs != nil {
		if tp, ok := b.(*TypeParam_); ok {
			projectThroughBound(iface, tp, subs, impls, implTypeArgs)
		}
	}
	if iface, ok := b.(*InterfaceType); ok && subs != nil {
		if tp, ok := a.(*TypeParam_); ok {
			projectThroughBound(iface, tp, subs, impls, implTypeArgs)
		}
	}

	// TypeParam_ on either side: bind or check in subs map. Keyed by pointer
	// identity so distinct TypeParam_ nodes with the same name (e.g. callee T
	// vs caller T) each get their own binding.
	//
	// A type parameter of the function being checked (rigid) is a type
	// there, not something the unification solves, so where it meets
	// another parameter that one is bound to it. A function argument's
	// parameters meet the callee's the other way round (contravariant,
	// below), so a generic caller's own `E` arrives as a against the
	// callee's `T` as b: `call(item, list, fn rest, _item -> rest)` inside `fn
	// b<E>` solves T to E and is recorded at `List<E>`, the type it runs at.
	// A value of the checked function's own type parameter entering an
	// interface position conforms through the parameter's bounds; the
	// parameter is not solved to the interface (`d: Display = v` with `v:
	// T` needs `where T: Display`).
	if iface, ok := a.(*InterfaceType); ok && subs != nil {
		if tp, ok := b.(*TypeParam_); ok && rigid[tp.Name_] == tp {
			if m == unifyAssignExact {
				// An invariant type argument takes no conversion, a
				// bounded type parameter's into its bound included.
				return typeErrorf("cannot unify %s with %s", a, b)
			}
			return typeParamConforms(m, iface, tp, subs, impls, implTypeArgs, rigid)
		}
	}
	if conj, ok := a.(*ConjunctionType); ok && subs != nil {
		if tp, ok := b.(*TypeParam_); ok && rigid[tp.Name_] == tp {
			return unifyIntoConjunction(m, conj, tp, subs, impls, implTypeArgs, rigid)
		}
	}
	if tpa, ok := a.(*TypeParam_); ok && subs != nil && rigid[tpa.Name_] == tpa {
		if tpb, ok := b.(*TypeParam_); ok && rigid[tpb.Name_] != tpb {
			return bindParam(m, tpb, a, subs, impls, implTypeArgs, rigid)
		}
	}
	if tp, ok := a.(*TypeParam_); ok && subs != nil {
		if existing, bound := subs[tp]; bound {
			// A parameter solved to an embedded type, met by a value of
			// its enum, widens to the enum: `pick(circle, shape)` solves
			// T to Shape, and the circle enters it as any Circle enters a
			// Shape.
			if widened, ok := widenToEnum(m, existing, b); ok {
				subs[tp] = widened
				return nil
			}
			// Already bound — pass nil subs so TypeVar binding (via the
			// nil-subs reorder above) takes precedence when unifying the
			// existing binding against the new side.
			err := unifyIn(m.rebound(existing), existing, b, nil, impls, implTypeArgs, rigid)
			if err != nil {
				// A parameter solved to a subtype, met by a value of an
				// ancestor of it, widens to the nearest ancestor the two
				// share: `pick(c, List.length(xs), -1)` solves T to Int.
				if widened, ok := widenToSubtypeAncestor(m, existing, b, impls, implTypeArgs, rigid); ok {
					subs[tp] = widened
					return nil
				}
			}
			return err
		}
		if occursInIdent(tp, b) {
			return nil // occurs check: would create infinite type
		}
		subs[tp] = b
		return nil
	}
	if tp, ok := b.(*TypeParam_); ok && subs != nil {
		return bindParam(m, tp, a, subs, impls, implTypeArgs, rigid)
	}

	// True/False as values are members of the Bool enum: accept `True` or
	// `False` where `Bool` is expected and vice versa. This is the one
	// subtyping relation Nomi's type system admits today — `Bool` is defined
	// as `enum Bool { embeds True | embeds False }`, so a value of a variant
	// primitive type conforms to the enum type.
	if isBoolVariantVsBool(a, b) || isBoolVariantVsBool(b, a) {
		return nil
	}

	// `embeds` subtype coercion: a value of an embedded type X (struct or
	// distinct) is also a value of the enum E that embeds it. The runtime
	// already handles bare-embedded values in EnumPattern matches; this rule
	// teaches the unifier to admit the same coercion at type-check time, so
	// `id: Identifier = uid` and `[uid, Identifier.Anonymous]` typecheck
	// without explicit `Identifier.UserId(uid)` wrapping. unifySym, a join,
	// admits it either way round. Where the checker knows which side is
	// expected (unifyAssign and its nested modes) an embedded type enters its
	// enum only from the actual side, and under unifyStrict not at all.
	if et, ok := a.(*EnumType); ok {
		if isEmbeddedTypeOf(b, et) {
			// An embedded type enters its enum by the variance rule an
			// interface conversion follows: never at an invariant type
			// argument, where a `Cell<Circle>` taking Circles would be
			// handed any Shape (spec §5 *Covariant conversion*).
			if m == unifyStrict || m == unifyAssignExact {
				return typeErrorf("cannot unify %s with %s", a, b)
			}
			return nil
		}
	}
	if et, ok := b.(*EnumType); ok {
		if isEmbeddedTypeOf(a, et) {
			if m != unifySym {
				return typeErrorf("cannot unify %s with %s", a, b)
			}
			return nil
		}
	}

	// A subtype's value converts up to each of its parents and theirs
	// (subtype.go): a PositiveFloat is a NonNegativeFloat, a
	// NonZeroFloat and a Float, at the top and at every position a value
	// converts at, and enters an interface as its base does. Nothing
	// converts down or across, a join (unifySym) admits neither way, and
	// an invariant type argument compares exactly.
	//
	// A subtype with no rule of its own, an intersection of subtypes among
	// them, has exactly the values of all its parents, so a value that
	// converts to each parent converts into it: a PositiveInt is a
	// `NonNegativeInt and NonZeroInt`.
	if m.widensSubtype() && intoRulelessSubtype(b, a, func(have, parent Type) bool {
		return unifyIn(m, parent, have, subs, impls, implTypeArgs, rigid) == nil
	}) {
		return nil
	}
	if bt := subtypeOf(b); bt != nil && bt.Inner != nil && m.widensSubtype() {
		if _, isVar := a.(*TypeVar); !isVar {
			if at, same := a.(*DistinctType); !same || !sameNominalIdentity(at.Origin, at.Name, bt.Origin, bt.Name) {
				for _, parent := range SubtypeParents(bt) {
					if unifyIn(m, a, parent, subs, impls, implTypeArgs, rigid) == nil {
						return nil
					}
				}
				return typeErrorf("cannot unify %s with %s", a, b)
			}
		}
	}

	// If either side is a type variable, bind it, unless the other side
	// contains it: binding ?1 to (?1, Int) makes a type that contains itself,
	// and every later walk of it (rendering it in a diagnostic first) never
	// ends.
	if tv, ok := a.(*TypeVar); ok {
		if tv2, ok2 := b.(*TypeVar); ok2 && tv.ID == tv2.ID {
			return nil
		}
		if typeVarOccursIn(tv, b) {
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		tv.Resolved = b
		return nil
	}
	if tv, ok := b.(*TypeVar); ok {
		if typeVarOccursIn(tv, a) {
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		tv.Resolved = a
		return nil
	}

	// Any is compatible with everything.
	if a == TypeAny || b == TypeAny {
		return nil
	}

	// Infallible (bottom/never type) unifies with everything.
	// It represents divergent expressions (break, continue, return).
	if a == TypeInfallible {
		return nil
	}
	if b == TypeInfallible {
		return nil
	}

	// An interface conjunction on either side (spec §12 *Interface
	// conjunctions*).
	if conjA, ok := a.(*ConjunctionType); ok {
		return unifyIntoConjunction(m, conjA, b, subs, impls, implTypeArgs, rigid)
	}
	if conjB, ok := b.(*ConjunctionType); ok {
		if ifaceA, ok := a.(*InterfaceType); ok && m != unifyStrict && m != unifyAssignExact {
			// Widening: a conjunction is a value of each of its members.
			for _, member := range conjB.Members {
				if sameNominalIdentity(ifaceA.Origin, ifaceA.Name, member.Origin, member.Name) && len(ifaceA.TypeArgs) == len(member.TypeArgs) {
					return unifyIn(m, ifaceA, member, subs, impls, implTypeArgs, rigid)
				}
			}
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		if m == unifySym {
			return unifyIntoConjunction(m, conjB, a, subs, impls, implTypeArgs, rigid)
		}
		return typeErrorf("cannot unify %s with %s", a, b)
	}

	// Interface vs concrete: if the concrete type implements the interface,
	// unify the interface's type arguments against the element type(s) the
	// concrete type produces for that interface.
	if ifaceA, ok := a.(*InterfaceType); ok {
		if ifaceB, ok2 := b.(*InterfaceType); ok2 {
			if !sameNominalIdentity(ifaceA.Origin, ifaceA.Name, ifaceB.Origin, ifaceB.Name) || len(ifaceA.TypeArgs) != len(ifaceB.TypeArgs) {
				return typeErrorf("cannot unify %s with %s", a, b)
			}
			for i := range ifaceA.TypeArgs {
				if err := unifyIn(m.iterElem(ifaceA), ifaceA.TypeArgs[i], ifaceB.TypeArgs[i], subs, impls, implTypeArgs, rigid); err != nil {
					return err
				}
			}
			return nil
		}
		if m == unifyStrict || m == unifyAssignExact {
			// Under an invariant type argument no value enters an
			// interface, an Iter included: a Cell<Int> is not a
			// Cell<Display>, nor a Cell<List<Int>> a Cell<Iter<Int>>, when
			// Cell's fields also take a T (spec §5 *Covariant conversion*).
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		return unifyInterfaceAgainstConcrete(m, ifaceA, b, subs, impls, implTypeArgs, rigid)
	}
	if ifaceB, ok := b.(*InterfaceType); ok {
		// The actual side never narrows from an interface to a concrete
		// type: an Iter is not a List, though a List is an Iter. Only a
		// join (unifySym) admits the pair either way round.
		if m != unifySym {
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		return unifyInterfaceAgainstConcrete(m, ifaceB, a, subs, impls, implTypeArgs, rigid)
	}

	// Both are concrete — structural comparison.
	switch at := a.(type) {
	case *PrimitiveType:
		bt, ok := b.(*PrimitiveType)
		if !ok || !samePrimitive(at, bt) {
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		return nil

	case *ListType:
		bt, ok := b.(*ListType)
		if !ok {
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		return unifyIn(m.nested(), at.Elem, bt.Elem, subs, impls, implTypeArgs, rigid)

	case *MapType:
		bt, ok := b.(*MapType)
		if !ok {
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		if err := unifyIn(m.nested(), at.Key, bt.Key, subs, impls, implTypeArgs, rigid); err != nil {
			return err
		}
		return unifyIn(m.nested(), at.Val, bt.Val, subs, impls, implTypeArgs, rigid)

	case *FuncType:
		bt, ok := b.(*FuncType)
		if !ok || len(at.Params) != len(bt.Params) {
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		if m == unifyAssign || m == unifyAssignIn || m == unifyAssignCo {
			// b's function is called with a's arguments, so each of a's
			// parameters flows into b's (contravariant), and b's result
			// into a's (covariant).
			for i := range at.Params {
				if err := unifyIn(unifyAssignIn, bt.Params[i], at.Params[i], subs, impls, implTypeArgs, rigid); err != nil {
					return err
				}
			}
			return unifyIn(unifyAssignIn, normalizeReturn(at.Return), normalizeReturn(bt.Return), subs, impls, implTypeArgs, rigid)
		}
		for i := range at.Params {
			if err := unifyIn(unifyStrict, at.Params[i], bt.Params[i], subs, impls, implTypeArgs, rigid); err != nil {
				return err
			}
		}
		return unifyIn(unifyStrict, normalizeReturn(at.Return), normalizeReturn(bt.Return), subs, impls, implTypeArgs, rigid)

	case *TupleType:
		bt, ok := b.(*TupleType)
		if !ok || len(at.Elems) != len(bt.Elems) {
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		for i := range at.Elems {
			if err := unifyIn(m.field(), at.Elems[i], bt.Elems[i], subs, impls, implTypeArgs, rigid); err != nil {
				return err
			}
		}
		return nil

	case *StructType:
		bt, ok := b.(*StructType)
		if !ok || !sameNominalIdentity(at.Origin, at.Name, bt.Origin, bt.Name) || len(at.TypeArgs) != len(bt.TypeArgs) {
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		for i := range at.TypeArgs {
			if err := unifyArg(m, at, i, at.TypeArgs[i], bt.TypeArgs[i], subs, impls, implTypeArgs, rigid); err != nil {
				return err
			}
		}
		return nil

	case *AnonStructType:
		bt, ok := b.(*AnonStructType)
		if !ok || len(at.Fields) != len(bt.Fields) {
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		bByName := make(map[string]Type, len(bt.Fields))
		for _, f := range bt.Fields {
			bByName[f.Name] = f.Type
		}
		for _, f := range at.Fields {
			bTy, ok := bByName[f.Name]
			if !ok {
				return typeErrorf("cannot unify %s with %s", a, b)
			}
			if err := unifyIn(m.field(), f.Type, bTy, subs, impls, implTypeArgs, rigid); err != nil {
				return err
			}
		}
		return nil

	case *EnumType:
		bt, ok := b.(*EnumType)
		if !ok || !sameNominalIdentity(at.Origin, at.Name, bt.Origin, bt.Name) || len(at.TypeArgs) != len(bt.TypeArgs) {
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		for i := range at.TypeArgs {
			if err := unifyArg(m, at, i, at.TypeArgs[i], bt.TypeArgs[i], subs, impls, implTypeArgs, rigid); err != nil {
				return err
			}
		}
		return nil

	case *DistinctType:
		bt, ok := b.(*DistinctType)
		if !ok || !sameNominalIdentity(at.Origin, at.Name, bt.Origin, bt.Name) {
			return typeErrorf("cannot unify %s with %s", a, b)
		}
		// Recurse into TypeArgs for generic opaque externs
		// (`host type Task<T>`, `host type Channel<T>`). Non-generic
		// distinct types leave TypeArgs nil on both sides, so the loop
		// is a no-op for them.
		if len(at.TypeArgs) != len(bt.TypeArgs) {
			// One side carries instantiation, the other doesn't. Treat
			// as compatible to avoid false negatives during partial
			// inference: the shell-form Task with no TypeArgs is what
			// the extern declaration carries; concrete instantiations
			// carry TypeArgs. Unification leaves T unsolved on the
			// shell side, which is the existing nil-args behavior.
			return nil
		}
		for i := range at.TypeArgs {
			if err := unifyArg(m, at, i, at.TypeArgs[i], bt.TypeArgs[i], subs, impls, implTypeArgs, rigid); err != nil {
				return err
			}
		}
		return nil

	default:
		return typeErrorf("cannot unify %s with %s", a, b)
	}
}

// unifyInterfaceAgainstConcrete succeeds when `concrete` implements `iface`,
// unifying the interface's type arguments against the ones `concrete` produces
// for that interface. The type args are read from the general ImplTypeArgs
// registry — for each `(type, iface)` pair, a template solved at build time
// from the impl's method signatures (see recordImplTypeArgsFromBlock): the
// interface's type args expressed in the impl type's own formal params. We
// substitute the concrete receiver's type args into that template and unify
// the result against the interface's type args.
//
// This binds *any* generic interface's type parameters from a concrete
// receiver — `Iter<T>` against `List<Int>` binds `T → Int` exactly like
// before (its template's single arg `T` solves from `next`'s declared
// `Option<(T, self)>` shape), and so does a user `Chooser<T>` whose default
// returns bare `T`. Non-generic interfaces (no type args) and pairs with no
// recorded template fall through to accepting the conformance without binding
// — the same permissive fallback as the prior "unknown element" path.
func unifyInterfaceAgainstConcrete(m unifyMode, iface *InterfaceType, concrete Type, subs map[*TypeParam_]Type, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs, rigid map[string]*TypeParam_) error {
	// Universal struct interface: `Struct` is satisfied structurally by every
	// struct — named or anonymous — with no impl-table entry. Handled before
	// the impl-table lookups below, both because there is no entry to find and
	// because an anonymous struct has no nominal name to key on. `Struct`
	// declares no type args, so there is nothing further to unify. This is the
	// central conformance point: list elements, fields, returns, and existential
	// params all reach it, so `List<Struct>` / `field s: Struct` / `(): Struct`
	// accept any struct uniformly.
	if iface.Name == "Struct" {
		if isStructShaped(concrete) {
			return nil
		}
		return fmt.Errorf("%s does not implement Struct", concrete)
	}
	// Universal distinct interface: every distinct type wrapping exactly T
	// is a `Distinct<T>`, with no impl-table entry; T unifies with what the
	// type wraps (distinct_self.go).
	if isStdDistinct(iface) {
		if distinctConforms(concrete, iface, func(want, inner Type) bool {
			return unifyIn(m.declNested(), want, inner, subs, impls, implTypeArgs, rigid) == nil
		}) {
			return nil
		}
		return fmt.Errorf("%s does not implement %s", concrete, iface)
	}
	// Every type implements Debug (spec §12 *Display and Debug*), with a
	// block of it or by its shape, so a value of any type enters a `Debug`
	// position, as it meets a `where T: Debug` bound (typeImplementsInterface).
	if isStdType(iface, stdDebugType) {
		return nil
	}
	// A type parameter conforms through its bounds: inside `fn f<T>(v: T)
	// where T: Display`, `v` enters a `Display` position, and every type
	// argument a caller passes implements it (spec §12 *Bounds and dispatch
	// in generic code*).
	if tp, ok := concrete.(*TypeParam_); ok {
		return typeParamConforms(m, iface, tp, subs, impls, implTypeArgs, rigid)
	}
	// A tuple, an anonymous struct or a function has no impls of its own
	// (structural_bounds.go).
	if implements, decided := structuralConformance(concrete, iface, func(p Type, need *InterfaceType) bool {
		return containsTypeVar(p) || partMeetsInterfaceValue(p, need, impls, implTypeArgs)
	}); decided {
		if implements {
			return nil
		}
		return typeErrorf("%s does not implement %s", concrete, iface)
	}
	concreteName := interfaceImplName(concrete)
	if concreteName == "" {
		return typeErrorf("cannot unify %s with %s", iface, concrete)
	}
	if !interfaceImplemented(concrete, iface.Name, iface.Origin, impls) {
		return typeErrorf("%s does not implement %s", concrete, receiversOf(impls).shownInterfaceFor(concrete, iface, true))
	}
	cargs := concreteTypeArgs(concrete)
	// implArgs is the interface's type arguments info's impl gives at
	// concrete's own type arguments, or false when the impl gives none to
	// bind (a non-generic interface, an arity mismatch from a malformed
	// impl).
	implArgs := func(info *ImplTypeArgs) ([]Type, bool) {
		if len(iface.TypeArgs) == 0 || len(info.Args) != len(iface.TypeArgs) {
			return nil, false
		}
		args := make([]Type, len(info.Args))
		for i, a := range info.Args {
			args[i] = substituteTypeParamDefs(info.TypeParamDefs, cargs, a)
		}
		return args, true
	}
	bind := func(args []Type, into map[*TypeParam_]Type) error {
		for i := range iface.TypeArgs {
			if err := unifyIn(m.iterElem(iface), iface.TypeArgs[i], args[i], into, impls, implTypeArgs, rigid); err != nil {
				return err
			}
		}
		return nil
	}
	// Every impl of the interface the receiver has: a generic interface may
	// be implemented at several type arguments, and the interface's own
	// arguments here choose among them (impl_selection.go).
	var infos []*ImplTypeArgs
	recorded := false
	for _, info := range distinctImpls(lookupImplTypeArgSets(concreteName, iface.Name, implTypeArgs)) {
		if !sameNominalIdentity(iface.Origin, iface.Name, info.Origin, iface.Name) {
			continue
		}
		recorded = true
		// A trial: matching a receiver solves the inference variables
		// concrete holds (`None`'s `Option<?>` against `Option<String>`), and
		// only the one impl that fits may keep that solution. The
		// interface's arguments as they stand solve what they can of those
		// variables first, so the impl's bounds are checked at the types
		// the call gives them: `a in [Ok(25)]` with `a` a Result<Int,
		// String> meets List's `T: Equatable` at Result<Int, String>, where
		// the literal alone is a Result<Int, ?E> whose E no bound can be
		// checked at.
		held := append([]Type{concrete}, iface.TypeArgs...)
		for _, t := range subs {
			held = append(held, t)
		}
		saved := saveTypeVars(held...)
		if args, ok := implArgs(info); ok && bind(args, maps.Clone(subs)) != nil {
			saved.restore()
		}
		matches := implReceiverMatches(info, concrete, impls, implTypeArgs)
		saved.restore()
		if matches {
			infos = append(infos, info)
		}
	}
	if recorded && len(infos) == 0 {
		return fmt.Errorf("%s does not implement %s", concrete, receiversOf(impls).shownInterfaceFor(concrete, iface, false))
	}
	if len(infos) == 1 && containsTypeVar(concrete) {
		// One impl fits a value whose type is not yet solved: the value is
		// of that impl's receiver, as `show(None)` against `impl Opt for
		// Option<String>` is an Option<String>.
		implReceiverMatches(infos[0], concrete, impls, implTypeArgs)
	}
	if len(iface.TypeArgs) == 0 {
		return nil
	}
	var lists [][]Type
	for _, info := range infos {
		args, ok := implArgs(info)
		if !ok {
			continue
		}
		dup := false
		for _, l := range lists {
			if sameTypeArgs(l, args) {
				dup = true
				break
			}
		}
		if !dup {
			lists = append(lists, args)
		}
	}
	if len(lists) == 0 {
		// No recorded template (or an arity mismatch from a malformed impl):
		// accept the conformance without binding the interface's type args,
		// leaving them as fresh vars at the use site.
		return nil
	}
	if len(lists) == 1 {
		return bind(lists[0], subs)
	}
	var fit [][]Type
	for _, args := range lists {
		trial := make(map[*TypeParam_]Type, len(subs))
		for k, v := range subs {
			trial[k] = v
		}
		saved := saveTypeVars(append(append([]Type{}, iface.TypeArgs...), args...)...)
		err := bind(args, trial)
		saved.restore()
		if err == nil {
			fit = append(fit, args)
		}
	}
	switch len(fit) {
	case 0:
		return typeErrorf("%s does not implement %s", concrete, iface)
	case 1:
		return bind(fit[0], subs)
	}
	// Several impls admit the interface's arguments as they stand: nothing
	// here chooses, so nothing is bound.
	return nil
}

// unifyIntoConjunction admits a value of type have where the conjunction
// want is expected. Another conjunction converts when it holds every member
// of want, dropping the rest; under an invariant type argument it must be
// want. A single interface never converts: an `A` need not implement B. Any
// other type converts when it implements every member, and the error names
// the first it does not.
func unifyIntoConjunction(m unifyMode, want *ConjunctionType, have Type, subs map[*TypeParam_]Type, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs, rigid map[string]*TypeParam_) error {
	switch h := have.(type) {
	case *ConjunctionType:
		if (m == unifyStrict || m == unifyAssignExact || m == unifySym) && len(h.Members) != len(want.Members) {
			return typeErrorf("cannot unify %s with %s", want, have)
		}
		for _, w := range want.Members {
			found := false
			for _, hm := range h.Members {
				if sameNominalIdentity(w.Origin, w.Name, hm.Origin, hm.Name) && len(w.TypeArgs) == len(hm.TypeArgs) {
					if err := unifyIn(m, w, hm, subs, impls, implTypeArgs, rigid); err != nil {
						return err
					}
					found = true
					break
				}
			}
			if !found {
				return typeErrorf("cannot unify %s with %s", want, have)
			}
		}
		return nil
	case *InterfaceType:
		return typeErrorf("cannot unify %s with %s", want, have)
	}
	if m == unifyStrict || m == unifyAssignExact {
		return typeErrorf("cannot unify %s with %s", want, have)
	}
	for _, w := range want.Members {
		if tp, ok := have.(*TypeParam_); ok {
			if err := typeParamConforms(m, w, tp, subs, impls, implTypeArgs, rigid); err != nil {
				return err
			}
			continue
		}
		if err := unifyInterfaceAgainstConcrete(m, w, have, subs, impls, implTypeArgs, rigid); err != nil {
			return err
		}
	}
	return nil
}

func implReceiverMatches(info *ImplTypeArgs, concrete Type, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs) bool {
	return implReceiverMatchesSeen(info, concrete, impls, implTypeArgs, nil)
}

func implReceiverMatchesSeen(info *ImplTypeArgs, concrete Type, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs, seen map[string]bool) bool {
	if info == nil || info.Receiver == nil || concrete == nil {
		return true
	}
	subs := map[*TypeParam_]Type{}
	if unifyFull(info.Receiver, concrete, subs, impls, implTypeArgs) != nil {
		return false
	}
	for tp, boundConcrete := range subs {
		for _, bound := range tp.Bounds {
			if interfaceReadsSubtype(bound) && ReadsSubtype([]*InterfaceType{bound}, boundConcrete) && !blockReadsSubtype(info, bound) {
				// A block lowered once for its receiver's kind would read
				// the subtype as its base (subtype_reads.go).
				return false
			}
			if !typeSatisfiesInterfaceForImplMatch(boundConcrete, bound, impls, implTypeArgs, seen) {
				return false
			}
		}
	}
	return true
}

func typeSatisfiesInterfaceForImplMatch(concrete Type, iface *InterfaceType, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs, seen map[string]bool) bool {
	if iface == nil {
		return true
	}
	if dt := subtypeOf(concrete); dt != nil && dt.Inner != nil {
		// A subtype has its parent's impls, save one that makes a
		// value of its type (subtype_impls.go).
		if subtypeLacksImpl(dt, iface) {
			return false
		}
		return typeSatisfiesInterfaceForImplMatch(DistinctInner(dt), iface, impls, implTypeArgs, seen)
	}
	if tp, ok := concrete.(*TypeParam_); ok {
		for _, bound := range tp.Bounds {
			if bound != nil && sameNominalIdentity(bound.Origin, bound.Name, iface.Origin, iface.Name) {
				return true
			}
		}
		return false
	}
	if concreteIface, ok := concrete.(*InterfaceType); ok {
		// A default's `self` meets its own interface. An interface value
		// meets a bound by the one rule for an interface type at a bound
		// (existentialMeets).
		if concreteIface.DefaultSelf || iface.Name == "Debug" {
			return sameNominalIdentity(concreteIface.Origin, concreteIface.Name, iface.Origin, iface.Name)
		}
		return existentialMeets(concreteIface, iface)
	}
	if conj, ok := concrete.(*ConjunctionType); ok {
		// A conjunction value meets a bound by the same rule, through
		// each of its members.
		return existentialMeets(conj, iface)
	}
	if iface.Name == "Struct" {
		return isStructShaped(concrete)
	}
	if isStdDistinct(iface) {
		return distinctConforms(concrete, iface, func(want, inner Type) bool {
			return ContainsTypeParam(want) || containsTypeVar(want) || TypesEqual(want, inner)
		})
	}
	if iface.Name == "Display" {
		implements, decided := structuralDisplay(concrete, func(p Type) bool {
			return typeSatisfiesInterfaceForImplMatch(p, iface, impls, implTypeArgs, seen)
		})
		if decided {
			return implements
		}
	}
	if iface.Name == "Comparable" {
		implements, decided := structuralComparable(concrete, func(p Type) bool {
			return typeSatisfiesInterfaceForImplMatch(p, iface, impls, implTypeArgs, seen)
		})
		if decided {
			return implements
		}
	}
	if implements, decided := structuralConformance(concrete, iface, func(p Type, need *InterfaceType) bool {
		return typeSatisfiesInterfaceForImplMatch(p, need, impls, implTypeArgs, seen)
	}); decided {
		return implements
	}
	if implements, decided := structuralEqualityConformance(concrete, iface, ownEqualityIn(impls, implTypeArgs), func(p Type) bool {
		return typeSatisfiesInterfaceForImplMatch(p, iface, impls, implTypeArgs, seen)
	}); decided {
		return implements
	}
	concreteName := interfaceImplName(concrete)
	if concreteName == "" || !interfaceImplemented(concrete, iface.Name, iface.Origin, impls) {
		return false
	}
	key := concrete.String() + "|" + iface.Name
	if seen == nil {
		seen = map[string]bool{}
	}
	if seen[key] {
		return true
	}
	seen[key] = true
	defer delete(seen, key)

	info := implOfReceiver(concrete, iface.Name, impls, implTypeArgs)
	if info != nil && !implReceiverMatchesSeen(info, concrete, impls, implTypeArgs, seen) {
		return false
	}
	return true
}

// interfaceImplName returns the lookup key for impl-table queries.
func interfaceImplName(t Type) string {
	switch ty := t.(type) {
	case *PrimitiveType:
		return ty.Name_
	case *StructType:
		return ty.Name
	case *EnumType:
		return ty.Name
	case *DistinctType:
		return ty.Name
	case *ListType:
		return "List"
	case *MapType:
		return "Map"
	}
	return ""
}

// interfaceImplemented reports whether concrete, a type of the declaration
// its own origin names, implements the interface `ifaceName` DECLARED BY
// `ifaceOrigin`.
//
// The origins are what make this a nominal question rather than a spelling
// one, on both sides. Two sibling files may each declare `interface
// Renderer`, and an impl written against one of them does not satisfy a
// bound naming the other — measured, it used to, and the program then ran
// and dispatched into the wrong interface's method. And a program's `type
// Name String` does not implement Display because std/xml writes `impl
// Display for Name` for its own Name. See interface_identity.go and
// missing_impl_identity.go, including why an unknown origin on either side
// accepts.
func interfaceImplemented(concrete Type, ifaceName, ifaceOrigin string, impls []ImplTables) bool {
	concreteName := interfaceImplName(concrete)
	if concreteName == "" || !interfaceImplementedByName(concreteName, ifaceName, ifaceOrigin, impls) {
		return false
	}
	for _, table := range impls {
		if table.Receivers != nil {
			return table.Receivers.suppliesReceiver(concrete, concreteName, ifaceOrigin, ifaceName, table.Unindexed)
		}
	}
	return true
}

// receiversOf is the impl identity index the first of impls that has one
// carries, nil for none.
func receiversOf(impls []ImplTables) *ProjectImplIndex {
	for _, table := range impls {
		if table.Receivers != nil {
			return table.Receivers
		}
	}
	return nil
}

// interfaceImplementedByName is interfaceImplemented for a receiver known
// only by its base name: some type of that name implements the interface.
func interfaceImplementedByName(concreteName, ifaceName, ifaceOrigin string, impls []ImplTables) bool {
	for _, table := range impls {
		if table.Impls == nil {
			continue
		}
		ifaces, ok := table.Impls[concreteName]
		if !ok || !ifaces[ifaceName] {
			continue
		}
		if table.namesInterface(concreteName, ifaceName, ifaceOrigin) {
			return true
		}
	}
	return false
}

// implOfReceiver is the impl of the interface named ifaceName that
// concrete's own declaration has. The tables key impls by the receiver's
// name (lookupImplTypeArgSets, the file's table first, then the project's
// union), and two files may each declare a type of one name with an impl
// of the interface, so the answer is the first impl whose receiver concrete
// unifies with: lib's `impl From<Error> for Error` for lib's Error beside a
// program's `impl From<lib.Error> for Error`. Where none does, the first of
// the name answers, whose receiver the caller finds concrete does not
// match. Nil where the tables record no impl of the interface for
// concrete's name. A caller that may face several impls of one receiver
// asks lookupImplTypeArgSets.
func implOfReceiver(concrete Type, ifaceName string, impls []ImplTables, tables []map[string]map[string][]*ImplTypeArgs) *ImplTypeArgs {
	var first *ImplTypeArgs
	for _, info := range lookupImplTypeArgSets(interfaceImplName(concrete), ifaceName, tables) {
		if info == nil {
			continue
		}
		if first == nil {
			first = info
		}
		if isReceiverOf(info, concrete, impls, tables) {
			return info
		}
	}
	return first
}

// isReceiverOf reports whether concrete is of info's receiver, the
// receiver alone, its impl's bounds aside. The inference variables concrete
// holds are left as they were.
func isReceiverOf(info *ImplTypeArgs, concrete Type, impls []ImplTables, tables []map[string]map[string][]*ImplTypeArgs) bool {
	if info.Receiver == nil {
		return true
	}
	saved := saveTypeVars(concrete)
	defer saved.restore()
	return unifyFull(info.Receiver, concrete, map[*TypeParam_]Type{}, impls, tables) == nil
}

func lookupImplTypeArgSets(typeName, ifaceName string, tables []map[string]map[string][]*ImplTypeArgs) []*ImplTypeArgs {
	var out []*ImplTypeArgs
	for _, table := range tables {
		if table == nil {
			continue
		}
		if byIface, ok := table[typeName]; ok {
			out = append(out, byIface[ifaceName]...)
		}
	}
	return out
}

// concreteTypeArgs returns the type-argument list of a concrete type, in the
// order the ImplTypeArgs template's TypeParamDefs were recorded against (the
// impl type's formal params): List<T> → [T], Map<K, V> → [K, V], and a generic
// struct/enum/distinct → its TypeArgs. Non-generic types (scalars, String,
// Range, a bare distinct) return nil — substituteTypeParamDefs then returns the
// template unchanged, which is correct because those templates carry no formal
// params to substitute.
func concreteTypeArgs(t Type) []Type {
	switch ty := t.(type) {
	case *ListType:
		return []Type{ty.Elem}
	case *MapType:
		return []Type{ty.Key, ty.Val}
	case *StructType:
		return ty.TypeArgs
	case *EnumType:
		return ty.TypeArgs
	case *DistinctType:
		return ty.TypeArgs
	}
	return nil
}

// substituteTypeParamDefs applies the substitution typeParamDefs[i] -> args[i]
// to template, matching by *TypeParam_ pointer identity. If args is empty
// (use site has no concrete type args), the template is returned unchanged so
// any TypeParam_ leaks are visible to the caller (which will typically fail
// to unify — a clearer signal than a wrong answer).
func substituteTypeParamDefs(typeParamDefs []*TypeParam_, args []Type, template Type) Type {
	if len(typeParamDefs) == 0 || len(args) == 0 {
		return template
	}
	n := len(typeParamDefs)
	if len(args) < n {
		n = len(args)
	}
	subs := make(map[*TypeParam_]Type, n)
	for i := 0; i < n; i++ {
		subs[typeParamDefs[i]] = args[i]
	}
	return Substitute(template, subs)
}

// occursInIdent checks whether the exact TypeParam_ pointer `p` appears
// inside `t`. Pointer identity (not name) matters because multiple distinct
// TypeParam_ nodes can carry the same name across different scopes (e.g. a
// function's T and an enum's T); treating them as equal would wrongly refuse
// valid bindings. A true infinite type only arises when the bound TypeParam_
// literally points back at itself within the structure.
func occursInIdent(p *TypeParam_, t Type) bool {
	if p == nil {
		return false
	}
	return typeHoldsOutsideVars(t, func(part Type) bool { return part == Type(p) })
}

// typeVarOccursIn reports whether the unsolved variable tv appears inside t,
// following solved variables.
func typeVarOccursIn(tv *TypeVar, t Type) bool {
	return typeHolds(t, func(p Type) bool { return p == Type(tv) && tv.Resolved == nil })
}

// Substitute replaces TypeParam_ nodes in a type with their bindings from subs.
// Subs is keyed by *TypeParam_ pointer identity — not by name — because two
// distinct generic scopes (e.g. Option<T> and Result<T, E>) can each have a
// type parameter named "T" without meaning the same thing. Keying by pointer
// keeps each scope's substitution self-contained so nested instantiations
// don't wrongly replace an inner scope's T with the outer scope's binding.
// TypeParam_ bindings are followed transitively (with cycle detection) so
// that chains like T_a → T_b → Int fully resolve to Int at the TypeParam_
// leaf; structural containers aren't re-walked, only the leaf resolution
// follows the chain.
// Returns a new type; the original is not mutated.
func Substitute(t Type, subs map[*TypeParam_]Type) Type {
	if t == nil || len(subs) == 0 {
		return t
	}
	return substituteWith(t, subs, nil)
}

func substituteWith(t Type, subs map[*TypeParam_]Type, visiting map[*TypeParam_]bool) Type {
	return substituteWithNominals(t, subs, visiting, nil)
}

// substituteWithNominals is the cycle-safe core of substitution. The
// `nominals` set tracks Enum/Struct pointers we've entered along the
// current walk; recursive types (`enum Json { Arr List<Json>
// | Obj Map<String, Json> | ... }`) cycle back through their own
// EnumType pointer via List/Map carriers, and without this guard the
// recursive descent through variant DataTypes blows the Go stack.
// When a nominal is re-entered the function returns it unchanged —
// substitution into a recursive position can't change the pointer
// identity (the inner reference is literally the same node we came
// from), so returning t preserves correctness.
//
// Known limitation — generic-recursive corner: substituting a generic
// recursive nominal like `Tree<T>` with `T → Int` returns a freshly-
// built `Tree<Int>` at the outer entry (TypeArgs are walked and
// re-substituted), but the inner self-reference reached via a carrier
// (e.g. inside `List<Tree<T>>`) hits the cycle-break and returns the
// original `Tree<T>` pointer unchanged — its TypeArgs are stale
// (still hold the un-substituted `T`). A "fully-substitute every nested
// generic instantiation" pass would need to additionally rewrite the
// inner reference's TypeArgs. In practice this hasn't surfaced because the
// outer entry's substituted TypeArgs are what callers observe; the
// stale inner pointer is only reachable by destructuring the variant
// payload, which currently re-runs substitution at the use site.
func substituteWithNominals(t Type, subs map[*TypeParam_]Type, visiting map[*TypeParam_]bool, nominals map[any]bool) Type {
	if t == nil {
		return t
	}
	switch t := t.(type) {
	case *TypeParam_:
		resolved, ok := subs[t]
		if !ok {
			return t
		}
		// Follow bindings transitively so chains like T_a → T_b → Int, or
		// T_a → StructX<T_b> where T_b → Int, fully resolve. Guard against
		// cycles (direct or indirect) by marking each TypeParam_ we've
		// entered along the resolution path.
		if visiting == nil {
			visiting = map[*TypeParam_]bool{}
		}
		if visiting[t] {
			return resolved
		}
		visiting[t] = true
		defer delete(visiting, t)
		return substituteWithNominals(resolved, subs, visiting, nominals)
	case *ListType:
		elem := substituteWithNominals(t.Elem, subs, visiting, nominals)
		if elem == t.Elem {
			return t
		}
		return &ListType{Elem: elem}
	case *MapType:
		key := substituteWithNominals(t.Key, subs, visiting, nominals)
		val := substituteWithNominals(t.Val, subs, visiting, nominals)
		if key == t.Key && val == t.Val {
			return t
		}
		return &MapType{Key: key, Val: val}
	case *PartialType:
		inner := substituteWithNominals(t.Inner, subs, visiting, nominals)
		if inner == t.Inner {
			return t
		}
		return &PartialType{Inner: inner}
	case *FuncType:
		params := make([]Type, len(t.Params))
		changed := false
		for i, p := range t.Params {
			params[i] = substituteWithNominals(p, subs, visiting, nominals)
			if params[i] != p {
				changed = true
			}
		}
		ret := substituteWithNominals(t.Return, subs, visiting, nominals)
		if ret != t.Return {
			changed = true
		}
		if !changed {
			return t
		}
		return &FuncType{Params: params, Return: ret, DefaultCount: t.DefaultCount}
	case *TupleType:
		elems := make([]Type, len(t.Elems))
		changed := false
		for i, e := range t.Elems {
			elems[i] = substituteWithNominals(e, subs, visiting, nominals)
			if elems[i] != e {
				changed = true
			}
		}
		if !changed {
			return t
		}
		return &TupleType{Elems: elems}
	case *EnumType:
		// Cycle break: if we've already entered THIS enum pointer during
		// the current walk, return it unchanged. The recursive position
		// can only refer back to the same pointer, and any substitution
		// of type args applicable here will have been performed at the
		// outer entry — descending again would just repeat the work
		// forever for recursive carriers like List<Json>.
		if nominals != nil && nominals[t] {
			return t
		}
		if nominals == nil {
			nominals = map[any]bool{}
		}
		nominals[t] = true
		defer delete(nominals, t)
		args := make([]Type, len(t.TypeArgs))
		changed := false
		for i, a := range t.TypeArgs {
			args[i] = substituteWithNominals(a, subs, visiting, nominals)
			if args[i] != a {
				changed = true
			}
		}
		// Variants speak the enum's own type params; where TypeArgs already
		// bind them, they are not free for an outer substitution to touch.
		inner := maskBoundParams(subs, t.TypeParamDefs, t.TypeArgs)
		variants := make([]VariantDef, len(t.Variants))
		for i, v := range t.Variants {
			dt := substituteWithNominals(v.DataType, inner, visiting, nominals)
			fields := substituteFieldsWithNominals(v.Fields, inner, visiting, nominals)
			emb := substituteWithNominals(v.Embedded, inner, visiting, nominals)
			if dt != v.DataType || emb != v.Embedded || !fieldsSamePointers(fields, v.Fields) {
				changed = true
			}
			variants[i] = VariantDef{Name: v.Name, Kind: v.Kind, DataType: dt, Fields: fields, Embedded: emb, WrittenAsParts: v.WrittenAsParts}
		}
		if !changed {
			return t
		}
		out := &EnumType{
			Origin:        t.Origin,
			Name:          t.Name,
			TypeArgs:      args,
			Variants:      variants,
			TypeParams:    t.TypeParams,
			TypeParamDefs: t.TypeParamDefs,
		}
		out.unbuilt = t.unbuilt.recordInstance(out)
		return out
	case *StructType:
		// Cycle break — same rationale as EnumType above; recursive
		// structs (a struct field referencing the struct via List<Self>,
		// say) would otherwise recurse forever.
		if nominals != nil && nominals[t] {
			return t
		}
		if nominals == nil {
			nominals = map[any]bool{}
		}
		nominals[t] = true
		defer delete(nominals, t)
		args := make([]Type, len(t.TypeArgs))
		changed := false
		for i, a := range t.TypeArgs {
			args[i] = substituteWithNominals(a, subs, visiting, nominals)
			if args[i] != a {
				changed = true
			}
		}
		// Same capture rule as EnumType above: fields are written in terms of
		// the struct's own params, and TypeArgs already bind them.
		inner := maskBoundParams(subs, t.TypeParamDefs, t.TypeArgs)
		fields := substituteFieldsWithNominals(t.Fields, inner, visiting, nominals)
		if !fieldsSamePointers(fields, t.Fields) {
			changed = true
		}
		if !changed {
			return t
		}
		out := &StructType{
			Origin:        t.Origin,
			Name:          t.Name,
			TypeArgs:      args,
			Fields:        fields,
			TypeParams:    t.TypeParams,
			TypeParamDefs: t.TypeParamDefs,
		}
		out.unbuilt = t.unbuilt.recordInstance(out)
		return out
	case *AnonStructType:
		fields := substituteFieldsWithNominals(t.Fields, subs, visiting, nominals)
		if fieldsSamePointers(fields, t.Fields) {
			return t
		}
		return &AnonStructType{Fields: fields}
	case *InterfaceType:
		if len(t.TypeArgs) == 0 {
			return t
		}
		args := make([]Type, len(t.TypeArgs))
		changed := false
		for i, a := range t.TypeArgs {
			args[i] = substituteWithNominals(a, subs, visiting, nominals)
			if args[i] != a {
				changed = true
			}
		}
		if !changed {
			return t
		}
		out := &InterfaceType{
			Origin:        t.Origin,
			Name:          t.Name,
			Methods:       t.Methods,
			TypeParams:    t.TypeParams,
			TypeParamDefs: t.TypeParamDefs,
			TypeArgs:      args,
			SelfParam:     t.SelfParam,
			DefaultSelf:   t.DefaultSelf,
		}
		out.unbuilt = t.unbuilt.recordInstance(out)
		return out
	case *ConjunctionType:
		members := make([]*InterfaceType, len(t.Members))
		changed := false
		for i, mem := range t.Members {
			s, ok := substituteWithNominals(mem, subs, visiting, nominals).(*InterfaceType)
			if !ok {
				return t
			}
			members[i] = s
			if s != mem {
				changed = true
			}
		}
		if !changed {
			return t
		}
		return NewConjunction(members)
	case *DistinctType:
		// Generic opaque externs (`host type Task<T>`,
		// `host type Channel<T>`) carry TypeArgs at use sites. Recurse
		// into them so substitution at call sites (`await<T>` solving
		// T=Int from `Task<T>` vs `Task<Int>`) flows through the
		// wrapper. Non-generic distinct types leave TypeArgs nil and
		// the loop is a no-op.
		if len(t.TypeArgs) == 0 {
			return t
		}
		args := make([]Type, len(t.TypeArgs))
		changed := false
		for i, a := range t.TypeArgs {
			args[i] = substituteWithNominals(a, subs, visiting, nominals)
			if args[i] != a {
				changed = true
			}
		}
		if !changed {
			return t
		}
		if t.Intersection {
			return NewSubtypeIntersection(args)
		}
		return &DistinctType{
			Origin:           t.Origin,
			Name:             t.Name,
			Inner:            t.Inner,
			InnerOfNoType:    t.InnerOfNoType,
			WrittenAsParts:   t.WrittenAsParts,
			Rule:             t.Rule,
			MoreParents:      t.MoreParents,
			Subtype:          t.Subtype,
			Opaque:           t.Opaque,
			OwningSourceFile: t.OwningSourceFile,
			TypeParams:       t.TypeParams,
			TypeParamDefs:    t.TypeParamDefs,
			TypeArgs:         args,
		}
	default:
		return t
	}
}

// maskBoundParams drops from subs any of the nominal's own type params that
// its TypeArgs already bind, and returns the reduced map for use when
// descending into fields or variants.
//
// A nominal node carrying both TypeParamDefs and TypeArgs means the
// instantiation defs↦args; its fields stay written in terms of the defs and
// are read through the args at the use site. Those defs are bound, so an
// outer substitution that happens to key on the same *TypeParam_ pointer must
// not reach them — otherwise `Chan<Int>` nested inside a value being
// substituted comes back as `Chan<Int>{sender: Channel<Whatever>}`, its args
// and its fields disagreeing about the same parameter. That is variable
// capture, and it is reachable: substituting a param whose binding is a
// nominal re-walks that whole nominal with the same subs.
//
// A def that still appears in the args is not bound (the partially-applied
// form a generic recursive type takes when it references itself), so it stays
// substitutable.
func maskBoundParams(subs map[*TypeParam_]Type, defs []*TypeParam_, args []Type) map[*TypeParam_]Type {
	if len(subs) == 0 || len(defs) == 0 || len(defs) != len(args) {
		return subs
	}
	var reduced map[*TypeParam_]Type
	for _, d := range defs {
		if _, shadowed := subs[d]; !shadowed {
			continue
		}
		if anyMentionsParam(args, d) {
			continue
		}
		if reduced == nil {
			reduced = make(map[*TypeParam_]Type, len(subs))
			for k, v := range subs {
				reduced[k] = v
			}
		}
		delete(reduced, d)
	}
	if reduced == nil {
		return subs
	}
	return reduced
}

func anyMentionsParam(args []Type, p *TypeParam_) bool {
	for _, a := range args {
		if mentionsTypeParamDeep(a, p) {
			return true
		}
	}
	return false
}

// fieldsSamePointers reports whether two field slices have the same types by
// pointer identity — used to skip allocating a fresh slice when substitution
// produced no change.
func fieldsSamePointers(a, b []FieldDef) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i].Type != b[i].Type {
			return false
		}
	}
	return true
}

func substituteFieldsWithNominals(fields []FieldDef, subs map[*TypeParam_]Type, visiting map[*TypeParam_]bool, nominals map[any]bool) []FieldDef {
	if len(fields) == 0 {
		return fields
	}
	result := make([]FieldDef, len(fields))
	for i, f := range fields {
		result[i] = f
		result[i].Type = substituteWithNominals(f.Type, subs, visiting, nominals)
	}
	return result
}

// isBoolVariantVsBool reports whether a is the primitive True/False and b is
// the Bool enum. Used as a one-off subtyping check in unifyFull: Nomi treats
// True and False as members of the Bool enum (`enum Bool { embeds True | embeds False }`),
// so a value of a variant primitive conforms to the enum type.
func isBoolVariantVsBool(a, b Type) bool {
	if a != TypeTrue && a != TypeFalse {
		return false
	}
	return isStdType(b, stdBoolType)
}

func isBoolVariantPair(a, b Type) bool {
	return (a == TypeTrue || a == TypeFalse) && (b == TypeTrue || b == TypeFalse)
}

// embedsJoin is the type of a join (two branches, two literal elements) whose
// sides have types have and next, the two being equal up to `embeds`: the
// side whose type takes the other's values. A Circle enters a Shape and a
// Shape may hold another variant, so Circle beside Shape joins to Shape, at
// the top or nested (`(1, circle)` beside `(2, shape)` is an `(Int, Shape)`).
// ok is false when neither side takes the other's values (`(Circle, Shape)`
// beside `(Shape, Circle)`); the answer is then have.
func embedsJoin(have, next Type) (Type, bool) {
	if TypeAssignable(have, next) {
		return have, true
	}
	if TypeAssignable(next, have) {
		return next, true
	}
	return have, false
}

// bindParam binds tp, a type parameter subs solves, to other, or checks other
// against tp's binding when it has one.
func bindParam(m unifyMode, tp *TypeParam_, other Type, subs map[*TypeParam_]Type, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs, rigid map[string]*TypeParam_) error {
	if existing, bound := subs[tp]; bound {
		return unifyIn(m.rebound(existing), other, existing, nil, impls, implTypeArgs, rigid)
	}
	if occursInIdent(tp, other) {
		return nil // occurs check: would create infinite type
	}
	subs[tp] = other
	return nil
}

// widenToEnum reports the enum a type parameter's binding widens to when a
// directed unification meets a value of that enum after binding the
// parameter to one of its embedded types.
func widenToEnum(m unifyMode, existing, have Type) (Type, bool) {
	if m != unifyAssign && m != unifyAssignCo {
		return nil, false
	}
	et, ok := resolveTypeVar(have).(*EnumType)
	if !ok || !isEmbeddedTypeOf(resolveTypeVar(existing), et) {
		return nil, false
	}
	return et, true
}

// widenToSubtypeAncestor reports the type a type parameter's binding
// widens to when a directed unification meets a value that differs from
// existing only where a subtype meets an ancestor of it: the nearest
// ancestor the two share there (subtypeJoinShape), when both convert to
// it in this mode. Inside a function type the expected side's parameter
// widens too, where a function argument's result meets it: with number a
// PositiveInt and next an `(Int) -> Int`, `Iter.iterate(number, next)`
// solves T to Int. At an invariant type argument, which takes no
// conversion, the parameter widens only to the type met there itself:
// with p a PositiveInt, `Int.clamp(p, -5..=5)` meets Int inside
// `ClosedRange<self>` and solves self to Int, which p converts to. The
// caller holds every earlier argument to the widened type
// (argSolving.widenedPast).
func widenToSubtypeAncestor(m unifyMode, existing, have Type, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs, rigid map[string]*TypeParam_) (Type, bool) {
	if m != unifyAssign && m != unifyAssignCo && m != unifyAssignIn && m != unifyAssignExact {
		return nil, false
	}
	joined, ok := subtypeJoinShape(existing, have, 0)
	// A type parameter of the body being checked is a type there like any
	// other: `Option.with_default(Map.get(groups, k), [])` with groups a
	// `Map<K, NonEmptyList<T>>` solves to `List<T>`. One the unification
	// solves is not.
	if !ok || joined == nil || containsTypeVar(joined) || typeHolds(joined, func(t Type) bool {
		tp, isParam := t.(*TypeParam_)
		return isParam && rigid[tp.Name_] != tp
	}) {
		return nil, false
	}
	if m == unifyAssignExact {
		if !TypesIdentical(joined, have) || unifyIn(unifyAssign, joined, existing, nil, impls, implTypeArgs, rigid) != nil {
			return nil, false
		}
		return joined, true
	}
	if unifyIn(m, joined, existing, nil, impls, implTypeArgs, rigid) != nil || unifyIn(m, joined, have, nil, impls, implTypeArgs, rigid) != nil {
		return nil, false
	}
	return joined, true
}

// isEmbeddedTypeOf reports whether t is the data type of one of et's `embeds`
// variants. Used by unifyFull to admit subtype coercion from an embedded type
// to its containing enum (e.g. UserId is an Identifier; Circle is a Shape).
// Only embedded variants qualify — positional/struct/bare variants always
// require explicit qualified construction at the use site.
//
// For embedded variants the variant's Name equals the embedded type's name
// (by construction), so we compare against `v.Name` rather than reading the
// payload type. This decouples the subtype rule from the variant's payload
// shape — wrapping-distinct embeds carry the inner type as their payload
// (e.g. (String) -> Identifier) but still admit `UserId ≤ Identifier`.
func isEmbeddedTypeOf(t Type, et *EnumType) bool {
	name := embeddableTypeName(t)
	if name == "" {
		return false
	}
	for _, v := range et.Variants {
		if v.Kind != VariantEmbedded {
			continue
		}
		if v.Name == name {
			return true
		}
	}
	return false
}

// embeddableTypeName returns the name of a type that can appear on the
// right-hand side of `embeds` (struct or distinct), or "" for anything else.
func embeddableTypeName(t Type) string {
	switch tt := t.(type) {
	case *StructType:
		return tt.Name
	case *DistinctType:
		return tt.Name
	}
	return ""
}

// projectThroughBound solves an interface's type arguments from a type
// parameter bounded by that interface: `Iter<T>` against `I` where
// `I: Iter<Elem>` binds T to Elem. The parameter is the caller's, so its
// bound is the one fact about I's elements the call can use; without it the
// callee's T stayed unsolved and a lambda over the elements saw it rigid.
// Errors are ignored: the binding of the parameter itself, which follows,
// decides whether the unification succeeds.
func projectThroughBound(iface *InterfaceType, tp *TypeParam_, subs map[*TypeParam_]Type, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs) {
	if len(iface.TypeArgs) == 0 {
		return
	}
	for _, bound := range tp.Bounds {
		if bound == nil || len(bound.TypeArgs) != len(iface.TypeArgs) ||
			!sameNominalIdentity(bound.Origin, bound.Name, iface.Origin, iface.Name) {
			continue
		}
		for i := range iface.TypeArgs {
			_ = unifyFull(iface.TypeArgs[i], bound.TypeArgs[i], subs, impls, implTypeArgs)
		}
		return
	}
}

// typeParamConforms admits a value of type parameter tp where iface is
// expected when one of tp's bounds is iface: the same interface declaration,
// at type arguments that unify with iface's. Debug needs no bound, since
// every type implements it. A bound of a generic interface solves iface's
// type arguments, as `where T: Into<String>` makes a `T` an `Into<String>`.
func typeParamConforms(m unifyMode, iface *InterfaceType, tp *TypeParam_, subs map[*TypeParam_]Type, impls []ImplTables, implTypeArgs []map[string]map[string][]*ImplTypeArgs, rigid map[string]*TypeParam_) error {
	if iface.Name == "Debug" {
		return nil
	}
	bind := func(bound *InterfaceType, into map[*TypeParam_]Type) error {
		for i := range iface.TypeArgs {
			if err := unifyIn(m.iterElem(iface), iface.TypeArgs[i], bound.TypeArgs[i], into, impls, implTypeArgs, rigid); err != nil {
				return err
			}
		}
		return nil
	}
	for _, bound := range tp.Bounds {
		if bound == nil || len(bound.TypeArgs) != len(iface.TypeArgs) ||
			!sameNominalIdentity(bound.Origin, bound.Name, iface.Origin, iface.Name) {
			continue
		}
		if len(iface.TypeArgs) == 0 {
			return nil
		}
		var trial map[*TypeParam_]Type
		if subs != nil {
			trial = make(map[*TypeParam_]Type, len(subs))
			for k, v := range subs {
				trial[k] = v
			}
		}
		saved := saveTypeVars(append(append([]Type{}, iface.TypeArgs...), bound.TypeArgs...)...)
		err := bind(bound, trial)
		saved.restore()
		if err == nil {
			return bind(bound, subs)
		}
	}
	return typeErrorf("%s does not implement %s", tp, iface)
}
