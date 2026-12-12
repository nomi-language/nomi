package analysis

import "github.com/nomi-language/nomi/internal/ast"

// A subtype as a pattern (spec §4 *Subtype patterns*). `S(p)` names the
// subtype S, and matches `p` against the same value as an S with what its
// type already said: the meet of the value's type and S (subtypeMeet,
// checkSubtypePattern). Over a value that is an S already, S's own type or
// a subtype below it, the meet is the value's type and the pattern always
// matches. Over any other value of S's base, the base itself or another
// subtype of it, the pattern tests S's rules, every ancestor's and its own,
// and matches a value that satisfies them. A subtype of a collection is
// named in front of a bracket or brace pattern too, as it is in front of
// the literal, and so is a subtype of a struct: `S[a, ..]`, `S{k => v}` and
// `S{x:, y:}` are `S(p)` with the unnamed pattern for `p`
// (subtypePatternHead, checkSubtypeHead).
//
// checkPattern asks subtypePatternOf of every pattern whose head could name
// a type and records the answer (FileAnalysis.SubtypePatterns). The coverage
// matrix reads the record (patternTestsSubtype), since a pattern that tests
// covers only the values that pass; patternFacts reads it for what the
// pattern proves of a binding it is matched against; and the IR builder
// reads it to run the test through the subtype's `option_from`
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
func (fa *FileAnalysis) SubtypePattern(pattern ast.Node) (sp SubtypePattern, ok bool) {
	if fa == nil {
		return SubtypePattern{}, false
	}
	sp, ok = fa.SubtypePatterns[pattern]
	return sp, ok
}

func (fa *FileAnalysis) recordSubtypePattern(pattern ast.Node, sp SubtypePattern) {
	if fa == nil || pattern == nil || sp.Subtype == nil {
		return
	}
	if fa.SubtypePatterns == nil {
		fa.SubtypePatterns = map[ast.Node]SubtypePattern{}
	}
	fa.SubtypePatterns[pattern] = sp
}

// subtypePatternHead is the name p, a pattern, writes where a subtype's
// may stand: the head of `S(p)`, and the name in front of `S[a, ..]`,
// `S{k => v}` and `S{x:, y:}`. Nil for any other pattern and for one with
// no name.
func subtypePatternHead(p ast.Node) ast.TypeExpr {
	switch v := p.(type) {
	case *ast.EnumPattern:
		return v.Variant
	case *ast.ListPattern:
		return v.TypeName
	case *ast.MapPattern:
		return v.TypeName
	case *ast.StructPattern:
		return v.TypeName
	}
	return nil
}

// subtypePatternPayload is what p, a pattern whose head names a subtype,
// matches against the same value: the `p` of `S(p)`, and for `S[a, ..]`,
// `S{k => v}` and `S{x:, y:}` the pattern without its name.
func subtypePatternPayload(p ast.Node) ast.Node {
	switch v := p.(type) {
	case *ast.EnumPattern:
		return payloadOfVariantPattern(v)
	case *ast.ListPattern:
		bare := *v
		bare.TypeName = nil
		return &bare
	case *ast.MapPattern:
		bare := *v
		bare.TypeName = nil
		return &bare
	case *ast.StructPattern:
		bare := *v
		bare.TypeName = nil
		return &bare
	}
	return p
}

// subtypePatternOf answers head, the name a pattern writes
// (subtypePatternHead), as one that names a subtype of the base of valueTy,
// the type of the value the pattern is matched against. ok is false for no
// head, a head that names a variant of valueTy's base, no type, a type that
// is no subtype, an intersection (which no declaration names: its members
// are tested one by one), a subtype of another base, or one its file
// declares no `option_from` for, each of which the other arms of checkPattern
// read. It reports nothing.
func (c *checker) subtypePatternOf(head ast.TypeExpr, valueTy Type) (SubtypePattern, bool) {
	valueTy = resolveTypeVar(valueTy)
	if valueTy == nil {
		return SubtypePattern{}, false
	}
	switch head.(type) {
	case *ast.SimpleType, *ast.QualifiedType:
	default:
		return SubtypePattern{}, false
	}
	if et, isEnum := resolveTypeVar(SubtypeBase(valueTy)).(*EnumType); isEnum && findVariant(et, c.patternHeadVariant(head)) != nil {
		return SubtypePattern{}, false
	}
	named, err := c.patternPrefixType(head)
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
	if home := c.fa.fileOfOrigin(inst.Origin); !is && home != nil && home.LookupTypeMethod(inst.Name, "option_from") == nil {
		// No `option_from` to test the rules with.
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

// checkSubtypeHead records n, a bracket or brace pattern over a value of
// type valueTy, as a subtype's pattern when head, the name in front of it,
// names a subtype of the value's base: `Short[a, b]` is `Short([a, b])`,
// and `Right{x:, y:}` is `Right({x:, y:})`.
// What follows the name is then checked as the unnamed pattern, which takes
// the value apart as its base (patternShapeName, checkPattern).
func (c *checker) checkSubtypeHead(n ast.Node, head ast.TypeExpr, valueTy Type) {
	if sp, ok := c.subtypePatternOf(head, valueTy); ok {
		c.fa.recordSubtypePattern(n, sp)
	}
}

// patternShapeName is name, the name in front of the bracket or brace
// pattern n, when it names the type or the variant n takes apart: nil for
// no name, and for a subtype's (checkSubtypeHead), which names what the
// value is tested as and takes nothing apart.
func (c *checker) patternShapeName(n ast.Node, name ast.TypeExpr) ast.TypeExpr {
	if _, subtype := c.fa.SubtypePatterns[n]; subtype {
		return nil
	}
	return name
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
	head := subtypePatternHead(p)
	if head == nil || c.fa == nil {
		return SubtypePattern{}, false
	}
	if sp, ok := c.fa.SubtypePatterns[p]; ok {
		return sp, true
	}
	if _, checked := c.fa.IrrefutablePatterns[p]; checked {
		// checkPattern finished with it and recorded no subtype.
		return SubtypePattern{}, false
	}
	return c.subtypePatternOf(head, t)
}
