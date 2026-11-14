package analysis

import (
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
)

// RuleText renders a refinement's rule on one line, as diagnostics and
// hovers quote it: `fn port -> port >= 1`. Empty for no rule.
func RuleText(rule ast.Node) string {
	if rule == nil {
		return ""
	}
	return strings.Join(strings.Fields(format.RenderNode(rule)), " ")
}

// refinementOf answers t as a distinct refinement, or nil when it is none.
func refinementOf(t Type) *DistinctType {
	dt, ok := resolveTypeVar(t).(*DistinctType)
	if !ok || dt.Rule == "" {
		return nil
	}
	return dt
}

// IsRefinement reports whether t is a refinement: a distinct type or a
// struct that declares a `when` rule.
func IsRefinement(t Type) bool {
	switch tt := resolveTypeVar(t).(type) {
	case *DistinctType:
		return tt.Rule != ""
	case *StructType:
		return tt.Rule != ""
	}
	return false
}

// RefinementRule answers t's rule as written, and "" for a type with none.
func RefinementRule(t Type) string {
	switch tt := resolveTypeVar(t).(type) {
	case *DistinctType:
		return tt.Rule
	case *StructType:
		return tt.Rule
	}
	return ""
}

// RefinementBase answers the type at the end of t's chain of parents: Float
// for `PositiveFloat` over `NonNegativeFloat` over `Float`. A type that is
// no distinct refinement is its own base. Every parent of a refinement
// reaches the same base (checkRefinementParents), so the walk follows the
// first.
func RefinementBase(t Type) Type {
	for i := 0; i < maxRefinementChain; i++ {
		dt := refinementOf(t)
		if dt == nil || dt.Inner == nil {
			return t
		}
		t = DistinctInner(dt)
	}
	return t
}

// RefinementParents answers a distinct refinement's parents in the order
// they are written, Inner first, and nil for a type that is none. A generic
// refinement's parents are at its type arguments: NonEmptyList<Int>'s is
// List<Int>.
func RefinementParents(t Type) []Type {
	dt := refinementOf(t)
	if dt == nil || dt.Inner == nil {
		return nil
	}
	out := []Type{DistinctInner(dt)}
	subs := refinementSubs(dt)
	for _, p := range dt.MoreParents {
		if subs != nil {
			p = Substitute(p, subs)
		}
		out = append(out, p)
	}
	return out
}

// refinementSubs maps a generic refinement's type parameters to its type
// arguments, nil for one that is not generic or not instantiated.
func refinementSubs(dt *DistinctType) map[*TypeParam_]Type {
	if len(dt.TypeParamDefs) == 0 || len(dt.TypeArgs) != len(dt.TypeParamDefs) {
		return nil
	}
	subs := make(map[*TypeParam_]Type, len(dt.TypeParamDefs))
	for i, def := range dt.TypeParamDefs {
		subs[def] = dt.TypeArgs[i]
	}
	return subs
}

// RefinementChecks answers the refinements whose rules a value of t
// satisfies, in the order `try_from` and the compile-time check of a
// literal evaluate them: each parent's, in the order the parents are
// written, then t's own. A refinement two parents share is listed once, at
// its first place: for `PositiveInt` over `NonNegativeInt and NonZeroInt`,
// [NonNegativeInt, NonZeroInt, PositiveInt]. A struct refinement is its own
// one check; a type that is no refinement has none.
func RefinementChecks(t Type) []Type {
	if _, isStruct := resolveTypeVar(t).(*StructType); isStruct && IsRefinement(t) {
		return []Type{t}
	}
	var out []Type
	var seen []Type
	var visit func(t Type, depth int)
	visit = func(t Type, depth int) {
		dt := refinementOf(t)
		if dt == nil || depth > maxRefinementChain {
			return
		}
		for _, s := range seen {
			if s == Type(dt) || TypesIdentical(s, dt) {
				return
			}
		}
		seen = append(seen, dt)
		for _, p := range RefinementParents(dt) {
			visit(p, depth+1)
		}
		out = append(out, dt)
	}
	visit(t, 0)
	return out
}

// RefinementAncestors answers every type a value of t converts up to: the
// refinements whose rules it satisfies other than t itself, nearest first,
// then the base. A type that is no distinct refinement has none.
func RefinementAncestors(t Type) []Type {
	checks := RefinementChecks(t)
	if len(checks) == 0 || refinementOf(t) == nil {
		return nil
	}
	var out []Type
	for i := len(checks) - 2; i >= 0; i-- {
		out = append(out, checks[i])
	}
	if base := RefinementBase(t); refinementOf(base) == nil {
		out = append(out, base)
	}
	return out
}

// maxRefinementChain bounds a walk up a refinement's parents. A parent that
// reaches the refinement itself is a declaration cycle the type builder
// reports (distinctCycle) and leaves out.
const maxRefinementChain = 64

// refinesInto reports whether a value of have converts up to want: want
// is one of have's ancestors or its base, by type identity.
func refinesInto(have, want Type) bool {
	for _, anc := range RefinementAncestors(have) {
		if TypesIdentical(anc, want) {
			return true
		}
	}
	return false
}

// refinementParentsText spells a refinement's parents as its declaration
// writes them: `NonNegativeInt and NonZeroInt`.
func refinementParentsText(dt *DistinctType) string {
	var parts []string
	for _, p := range RefinementParents(dt) {
		parts = append(parts, formatTypeForError(p))
	}
	return strings.Join(parts, " and ")
}

// refinementBaseOf answers what a refinement's values are built from: the
// base at the end of a distinct refinement's chain, or the record of a
// struct refinement's fields. Nil for a type that is no refinement.
func refinementBaseOf(t Type) Type {
	switch tt := t.(type) {
	case *DistinctType:
		if tt.Rule != "" && tt.Inner != nil {
			return RefinementBase(tt)
		}
	case *StructType:
		if tt.Rule != "" {
			fields := tt.Fields
			if len(tt.TypeParamDefs) > 0 && len(tt.TypeArgs) == len(tt.TypeParamDefs) {
				// A generic struct refinement's fields at its arguments.
				subs := make(map[*TypeParam_]Type, len(tt.TypeParamDefs))
				for i, def := range tt.TypeParamDefs {
					subs[def] = tt.TypeArgs[i]
				}
				fields = make([]FieldDef, len(tt.Fields))
				for i, f := range tt.Fields {
					f.Type = Substitute(f.Type, subs)
					fields[i] = f
				}
			}
			return &AnonStructType{Fields: fields}
		}
	}
	return nil
}

// IsDistinctRefinement reports whether t is a distinct refinement, whose
// values are its base's at run time.
func IsDistinctRefinement(t Type) bool {
	return refinementOf(t) != nil
}

// eraseRefinements is t with each distinct refinement in it replaced by its
// base: the type a value of t is at run time, which a comparison compares
// it as.
func eraseRefinements(t Type, depth int) Type {
	if t == nil || depth > 16 {
		return t
	}
	t = resolveTypeVar(t)
	each := func(ts []Type) ([]Type, bool) {
		var out []Type
		for i, a := range ts {
			e := eraseRefinements(a, depth+1)
			if e != a && out == nil {
				out = append([]Type(nil), ts...)
			}
			if out != nil {
				out[i] = e
			}
		}
		return out, out != nil
	}
	switch tt := t.(type) {
	case *DistinctType:
		if tt.Rule != "" && tt.Inner != nil {
			return eraseRefinements(RefinementBase(tt), depth+1)
		}
		if args, changed := each(tt.TypeArgs); changed {
			c := *tt
			c.TypeArgs = args
			return &c
		}
	case *ListType:
		if e := eraseRefinements(tt.Elem, depth+1); e != tt.Elem {
			return &ListType{Elem: e}
		}
	case *MapType:
		k, v := eraseRefinements(tt.Key, depth+1), eraseRefinements(tt.Val, depth+1)
		if k != tt.Key || v != tt.Val {
			return &MapType{Key: k, Val: v}
		}
	case *TupleType:
		if elems, changed := each(tt.Elems); changed {
			return &TupleType{Elems: elems}
		}
	case *EnumType:
		if args, changed := each(tt.TypeArgs); changed {
			c := *tt
			c.TypeArgs = args
			return &c
		}
	case *StructType:
		if args, changed := each(tt.TypeArgs); changed {
			c := *tt
			c.TypeArgs = args
			return &c
		}
	}
	return t
}

// refinementJoin is the type of a join whose sides have types have and
// next, two types that do not unify, when they differ only where a
// refinement meets an ancestor of it, or two refinements meet that share
// an ancestor (spec §4 *Chains and conversion*): the nearest ancestor the
// two share there (nearestSharedAncestor), at the top or nested at a
// position a value converts at (`List<NonNegativeInt>` beside `List<Int>`
// is a `List<Int>`). Each side must convert to the answer as an assignment
// would convert it, so an invariant position, where nothing converts,
// joins nothing. Nil when the two do not join this way.
func (c *checker) refinementJoin(have, next Type) Type {
	if have == nil || next == nil {
		return nil
	}
	joined, ok := refinementJoinShape(have, next, 0)
	if !ok || joined == nil || containsTypeVar(joined) {
		return nil
	}
	if c.unifyInto(joined, have, nil) != nil || c.unifyInto(joined, next, nil) != nil {
		return nil
	}
	return joined
}

// refinementJoinShape walks a and b in step and answers the type each
// position joins to: the type itself where the two are equal, the nearest
// shared ancestor where a refinement is on either side, and the same
// shape over the joined parts for lists, maps, tuples, functions' results
// and generic nominals. ok is false where the two differ any other way.
func refinementJoinShape(a, b Type, depth int) (Type, bool) {
	if depth > 16 || a == nil || b == nil {
		return nil, false
	}
	a, b = resolveTypeVar(a), resolveTypeVar(b)
	if TypesEqual(a, b) {
		return embedsJoin(a, b)
	}
	if refinementOf(a) != nil || refinementOf(b) != nil {
		j := nearestSharedAncestor(a, b)
		return j, j != nil
	}
	each := func(as, bs []Type) ([]Type, bool) {
		if len(as) != len(bs) {
			return nil, false
		}
		out := make([]Type, len(as))
		for i := range as {
			j, ok := refinementJoinShape(as[i], bs[i], depth+1)
			if !ok {
				return nil, false
			}
			out[i] = j
		}
		return out, true
	}
	switch at := a.(type) {
	case *ListType:
		if bt, ok := b.(*ListType); ok {
			if e, ok := refinementJoinShape(at.Elem, bt.Elem, depth+1); ok {
				return &ListType{Elem: e}, true
			}
		}
	case *MapType:
		if bt, ok := b.(*MapType); ok {
			k, kok := refinementJoinShape(at.Key, bt.Key, depth+1)
			v, vok := refinementJoinShape(at.Val, bt.Val, depth+1)
			if kok && vok {
				return &MapType{Key: k, Val: v}, true
			}
		}
	case *TupleType:
		if bt, ok := b.(*TupleType); ok {
			if elems, ok := each(at.Elems, bt.Elems); ok {
				return &TupleType{Elems: elems}, true
			}
		}
	case *FuncType:
		bt, ok := b.(*FuncType)
		if !ok || len(at.Params) != len(bt.Params) || at.DefaultCount != bt.DefaultCount {
			return nil, false
		}
		for i := range at.Params {
			if !TypesIdentical(at.Params[i], bt.Params[i]) {
				return nil, false
			}
		}
		if r, ok := refinementJoinShape(at.Return, bt.Return, depth+1); ok {
			ft := *at
			ft.Return = r
			return &ft, true
		}
	case *EnumType:
		if bt, ok := b.(*EnumType); ok && sameNominalIdentity(at.Origin, at.Name, bt.Origin, bt.Name) {
			if args, ok := each(at.TypeArgs, bt.TypeArgs); ok {
				return instantiateNominal(at, args), true
			}
		}
	case *StructType:
		if bt, ok := b.(*StructType); ok && at.Rule == "" && sameNominalIdentity(at.Origin, at.Name, bt.Origin, bt.Name) {
			if args, ok := each(at.TypeArgs, bt.TypeArgs); ok {
				return instantiateNominal(at, args), true
			}
		}
	case *InterfaceType:
		if bt, ok := b.(*InterfaceType); ok && sameNominalIdentity(at.Origin, at.Name, bt.Origin, bt.Name) {
			if args, ok := each(at.TypeArgs, bt.TypeArgs); ok {
				return instantiateNominal(at, args), true
			}
		}
	}
	return nil, false
}

// nearestSharedAncestor answers the nearest type a value of a and a value
// of b both convert up to: one of them when it is an ancestor of the other
// (PositiveInt and NonZeroInt meet at NonZeroInt), else the shared ancestor
// no other shared ancestor refines, and where several are that near
// (two refinements each of NonNegativeInt and NonZeroInt), the nearest
// ancestor those share, so the walk ends at the base at the latest
// (NonNegativeInt and NonZeroInt meet at Int). Nil when the two share
// nothing: refinements of different bases, or a refinement and an
// unrelated type.
func nearestSharedAncestor(a, b Type) Type {
	up := func(t Type) []Type {
		return append([]Type{t}, RefinementAncestors(t)...)
	}
	var shared []Type
	for _, x := range up(a) {
		for _, y := range up(b) {
			if TypesIdentical(x, y) {
				shared = append(shared, x)
				break
			}
		}
	}
	for len(shared) > 0 {
		var nearest []Type
		for _, x := range shared {
			below := false
			for _, y := range shared {
				if y != x && refinesInto(y, x) {
					below = true
					break
				}
			}
			if !below {
				nearest = append(nearest, x)
			}
		}
		if len(nearest) == 1 {
			return nearest[0]
		}
		if len(nearest) == 0 {
			return nil
		}
		// Several shared ancestors equally near: keep those every one of
		// them converts up to.
		var above []Type
		for _, x := range shared {
			all := true
			for _, n := range nearest {
				if !refinesInto(n, x) {
					all = false
					break
				}
			}
			if all {
				above = append(above, x)
			}
		}
		shared = above
	}
	return nil
}
