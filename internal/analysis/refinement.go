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
		t = dt.Inner
	}
	return t
}

// RefinementParents answers a distinct refinement's parents in the order
// they are written, Inner first, and nil for a type that is none.
func RefinementParents(t Type) []Type {
	dt := refinementOf(t)
	if dt == nil || dt.Inner == nil {
		return nil
	}
	return append([]Type{dt.Inner}, dt.MoreParents...)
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
	seen := map[*DistinctType]bool{}
	var visit func(t Type, depth int)
	visit = func(t Type, depth int) {
		dt := refinementOf(t)
		if dt == nil || seen[dt] || depth > maxRefinementChain {
			return
		}
		seen[dt] = true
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
			return &AnonStructType{Fields: tt.Fields}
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
