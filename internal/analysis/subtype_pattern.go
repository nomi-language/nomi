package analysis

import "github.com/nomi-language/nomi/internal/ast"

// A subtype as a pattern (spec §4 *Subtype patterns*). `S(p)` names the
// subtype S, and matches `p` against the same value as an S with what its
// type already said: the meet of the value's type and S (subtypeMeet,
// checkSubtypePattern). Over a value that is an S already, S's own type or
// a subtype below it, the meet is the value's type and the pattern always
// matches. Over any other value of S's base, the base itself or another
// subtype of it, the pattern tests S's rules, every ancestor's and its own,
// and matches a value that satisfies them.
//
// checkPattern asks subtypePatternOf of every pattern whose head could name
// a type and records the answer (FileAnalysis.SubtypePatterns). The coverage
// matrix reads the record (patternTestsSubtype), since a pattern that tests
// covers only the values that pass; patternFacts reads it for what the
// pattern proves of a binding it is matched against; and the IR builder
// reads it to run the test through the subtype's `try_from`
// (SubtypeCheckCalls), the one place a rule is evaluated.

// A SubtypePattern is what the checker knows of a pattern whose head names a
// subtype.
type SubtypePattern struct {
	// Subtype is the subtype the head names, at the type arguments of the
	// value it is matched against: `NonEmptyList(xs)` over a List<Int> names
	// NonEmptyList<Int>.
	Subtype Type
	// Tests is set when the value may be no Subtype, so the pattern matches
	// only a value that satisfies Subtype's rules. Unset, the value's type
	// is Subtype or below it, and the pattern always matches.
	Tests bool
}

// SubtypePattern is the record of pattern as one whose head names a
// subtype (SubtypePatterns). ok is false for any other pattern.
func (fa *FileAnalysis) SubtypePattern(pattern *ast.EnumPattern) (sp SubtypePattern, ok bool) {
	if fa == nil {
		return SubtypePattern{}, false
	}
	sp, ok = fa.SubtypePatterns[pattern]
	return sp, ok
}

func (fa *FileAnalysis) recordSubtypePattern(pattern *ast.EnumPattern, sp SubtypePattern) {
	if fa == nil || pattern == nil || sp.Subtype == nil {
		return
	}
	if fa.SubtypePatterns == nil {
		fa.SubtypePatterns = map[*ast.EnumPattern]SubtypePattern{}
	}
	fa.SubtypePatterns[pattern] = sp
}

// subtypePatternOf answers n as a pattern whose head names a subtype of the
// base of valueTy, the type of the value it is matched against. ok is false
// for a head that names a variant of valueTy, no type, a type that is no
// subtype, an intersection (which no declaration names: its members are
// tested one by one), a subtype of another base, or one its file declares
// no `try_from` for, each of which the other arms of checkPattern read. It
// reports nothing.
func (c *checker) subtypePatternOf(n *ast.EnumPattern, valueTy Type) (SubtypePattern, bool) {
	valueTy = resolveTypeVar(valueTy)
	if valueTy == nil {
		return SubtypePattern{}, false
	}
	switch n.Variant.(type) {
	case *ast.SimpleType, *ast.QualifiedType:
	default:
		return SubtypePattern{}, false
	}
	if et, isEnum := valueTy.(*EnumType); isEnum && findVariant(et, c.patternHeadVariant(n.Variant)) != nil {
		return SubtypePattern{}, false
	}
	named, err := c.patternPrefixType(n.Variant)
	if err != nil {
		return SubtypePattern{}, false
	}
	st := subtypeOf(named)
	if st == nil || st.Intersection || st.Inner == nil {
		return SubtypePattern{}, false
	}
	inst := c.subtypeAt(st, SubtypeBase(valueTy))
	if inst == nil {
		return SubtypePattern{}, false
	}
	is := TypesIdentical(valueTy, inst) || subtypeWidensTo(valueTy, inst)
	if home := c.fa.fileOfOrigin(inst.Origin); !is && home != nil && home.LookupTypeMethod(inst.Name, "try_from") == nil {
		// No `try_from` to test the rules with.
		return SubtypePattern{}, false
	}
	return SubtypePattern{Subtype: inst, Tests: !is}, true
}

// subtypeAt is st, a subtype's declaration or an instance of it, at the
// type arguments that make base its base: a generic subtype named with no
// type arguments is at the value's, so `NonEmptyList` over a List<Int> is
// NonEmptyList<Int>. Nil when base is not st's base at any arguments, or is
// not yet known.
func (c *checker) subtypeAt(st *DistinctType, base Type) *DistinctType {
	base = resolveTypeVar(base)
	if _, open := base.(*TypeVar); open || base == nil {
		return nil
	}
	inst := c.freshDistinct(st, nil)
	if containsTypeVar(inst) {
		if c.unify(SubtypeBase(inst), base, nil) != nil {
			return nil
		}
		inst, _ = resolveSolvedVars(inst).(*DistinctType)
		if inst == nil || containsTypeVar(inst) {
			return nil
		}
	}
	if !TypesIdentical(SubtypeBase(inst), base) {
		return nil
	}
	return inst
}

// checkSubtypePattern checks n, a pattern whose head names the subtype sp
// says, against a value of type valueTy, and records sp for it. Its payload
// is matched against the same value as that subtype, with what valueTy
// already says (subtypeMeet): the subtype over its base, valueTy over a
// value that is one already, and the intersection of the two over another
// subtype of the base. This is the one place that types the payload,
// whether or not the pattern tests. Where it does not, the payload is
// matched at the value's own type, which is how the coverage matrix and
// the parameter rule read it (firstColumn, checkParamPatternRefutable).
func (c *checker) checkSubtypePattern(n *ast.EnumPattern, sp SubtypePattern, valueTy Type) {
	c.fa.recordSubtypePattern(n, sp)
	c.checkDistinctPayload(n, subtypeOf(sp.Subtype), subtypeMeet(valueTy, sp.Subtype))
}

// subtypeMeet is the type of a value of type t that is also an s, a subtype
// of t's base: s when t is the base or an ancestor of s, t when it is an s
// already, and otherwise the intersection of the two.
func subtypeMeet(t, s Type) Type {
	return NewSubtypeIntersection([]Type{resolveTypeVar(t), s})
}

// patternTestsSubtype reports whether p, a pattern in a column of type t,
// tests a subtype's rules, so that it covers only the values that pass: the
// record checkPattern wrote for it, and before the pattern is checked, as a
// `case`'s coverage is, what subtypePatternOf answers of it over t.
func (c *checker) patternTestsSubtype(p ast.Node, t Type) bool {
	sp, ok := c.columnSubtypePattern(p, t)
	return ok && sp.Tests
}

// columnSubtypePattern is p as a pattern whose head names a subtype, in a
// column of type t (patternTestsSubtype).
func (c *checker) columnSubtypePattern(p ast.Node, t Type) (SubtypePattern, bool) {
	ep, isEnum := p.(*ast.EnumPattern)
	if !isEnum || c.fa == nil {
		return SubtypePattern{}, false
	}
	if sp, ok := c.fa.SubtypePatterns[ep]; ok {
		return sp, true
	}
	if _, checked := c.fa.IrrefutablePatterns[ep]; checked {
		// checkPattern finished with it and recorded no subtype.
		return SubtypePattern{}, false
	}
	return c.subtypePatternOf(ep, t)
}
