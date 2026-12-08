package analysis

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
	"github.com/nomi-language/nomi/internal/parser"
)

// Bracket literals.
//
// `[...]` names no collection in its tokens. A literal that names a type
// (`Ids[1]`, `Path[1]`, `.Items[1]`) is the collection that type is built
// on; one that names std's `Vector` or `Set` (`Vector[1]`, `Set[1]`) is
// that collection; and an unnamed one is the List, Vector or Set its
// position expects, a distinct type over one of them included, which it
// then builds, and a List where nothing fixes it. The decision is
// recorded on the node (ast.ListLit.Kind) for the IR builder. A brace
// literal is a map or a struct by its first entry, which the parser reads;
// `Name{}` is decided here, by what Name declares (checkEmptyNamedMap).
// The collection a type is built on is the base at the end of what it
// wraps (subtypeBaseOf): a List for `type Ids NonEmptyList<Int>`. A
// literal that builds a subtype, or a type with a rule in its chain, is
// checked against the rules when the program is compiled
// (checkCollectionSubtypeLit).
//
// A list and a map literal have no named form, since the unnamed literal
// is one already: `List[1]`, `Map{"a" => 1}` and `Map{}` are each an error
// whose fix removes the name (reportNamedLit), and each is checked as the
// unnamed literal it would be.
//
// A subtype of a collection takes the named form too, and adds no type to
// build: its value is its base's. `Short[1, 2]` and `Scores{"a" => 1}` with
// `Short` and `Scores` subtypes of a list and a map are each the unnamed
// literal where the subtype is expected (subtypeHead), and `Scores{}` is
// the empty map as a Scores, each checked against the subtype's rules as
// the unnamed literal is there. A subtype of a `type` over a collection
// is written the same ways and builds that type's value, since its value
// is the type's (literalShapeOf, buildsDistinct). A subtype of a struct
// takes the struct's brace literal the same way, `Right{x: 1}`
// (checkStructLit).

// stdShapeHeadName reports whether te is written as one of the std
// collections a literal may name: `List`, `Vector`, `Set` or `Map`.
func stdShapeHeadName(te ast.TypeExpr) bool {
	st, ok := te.(*ast.SimpleType)
	if !ok {
		return false
	}
	switch st.Name {
	case "List", "Vector", "Set", "Map":
		return true
	}
	return false
}

// stdShapeHead reports whether te names a std collection in this file:
// `List`, `Vector`, `Set` or `Map` bound to std's declaration.
func (c *checker) stdShapeHead(te ast.TypeExpr) bool {
	if !stdShapeHeadName(te) {
		return false
	}
	switch t := c.reg.Lookup(te.(*ast.SimpleType).Name).(type) {
	case nil, *ListType, *MapType:
		return true
	case *DistinctType:
		return strings.HasPrefix(t.Origin, "std/")
	case *StructType:
		return strings.HasPrefix(t.Origin, "std/")
	}
	return false
}

// seqKindOf is the bracket kind of t: a Vector's, a Set's, or a List's for
// anything else.
func seqKindOf(t Type) ast.SeqKind {
	switch {
	case isVectorType(t):
		return ast.SeqVector
	case isSetType(t):
		return ast.SeqSet
	}
	return ast.SeqList
}

func isListType(t Type) bool { _, ok := resolveTypeVar(t).(*ListType); return ok }

// seqKindExpected is the kind an unnamed bracket literal takes from
// expected and the type it is checked against. When expected is a distinct
// type over a list, vector or set that this file may build, target is that
// type, which the literal builds, and inner the collection it wraps.
func (c *checker) seqKindExpected(expected Type) (kind ast.SeqKind, target *DistinctType, inner Type) {
	t := resolveTypeVar(expected)
	switch {
	case isVectorType(t):
		return ast.SeqVector, nil, t
	case isSetType(t):
		return ast.SeqSet, nil, t
	}
	if dt, ok := t.(*DistinctType); ok && c.buildsDistinct(dt) {
		if in := resolveTypeVar(literalShapeOf(dt)); isVectorType(in) || isSetType(in) || isListType(in) {
			return seqKindOf(in), dt, in
		}
	}
	return ast.SeqList, nil, expected
}

// distinctLiteralType is the type of a literal that builds the distinct
// type target over the collection inner, ty its type as that collection: a
// generic target at the arguments the literal solves, so `[1, 2]` where a
// `NonEmptyList<T>` is expected, its T still open (a generic call's
// parameter), is a NonEmptyList<Int>. A literal that does not fit an open
// inner is ty, the collection it is, which the position it is given to
// refuses: `[(n, "x")]` with n an Int where a `NonEmptyList<(Float, T)>` is
// expected.
func (c *checker) distinctLiteralType(target Type, inner, ty Type) Type {
	if containsTypeVar(inner) {
		_ = c.unifyInto(inner, ty, nil)
		return resolveSolvedVars(target)
	}
	if ContainsTypeParam(inner) {
		subs := map[*TypeParam_]Type{}
		err := c.unify(inner, ty, subs)
		if err == nil && len(subs) > 0 {
			return Substitute(target, subs)
		}
		if err != nil {
			return ty
		}
	}
	return target
}

// shapeHeadSubtype is the subtype a literal headed by a std collection's
// name (`Vector[x]`) builds where expected is one, or nil.
// The head names the base the literal builds; a subtype of it is that
// base with a rule, so the literal is one as the unnamed literal is. A
// distinct type that is no subtype is not: its values are not its inner
// type's.
func (c *checker) shapeHeadSubtype(expected Type) *DistinctType {
	dt, ok := resolveTypeVar(expected).(*DistinctType)
	if !ok || subtypeOf(dt) == nil || !c.buildsDistinct(dt) {
		return nil
	}
	return dt
}

// buildsDistinct reports whether an unnamed literal here may build dt:
// it is not opaque, or this is its defining file. A literal of a subtype
// of a `type` builds that type (distinctBaseOf), so the type decides.
func (c *checker) buildsDistinct(dt *DistinctType) bool {
	if base := distinctBaseOf(dt); base != nil {
		dt = base
	}
	return !dt.Opaque || c.fa != nil && c.fa.inside(dt.OwningSourceFile)
}

// namedHead is what te, the name in front of a literal at line:col, heads,
// without reporting anything about it: built is the shape the literal's
// elements build, a variant's payload, or what a literal of a distinct
// type or a subtype is written as (literalShapeOf), and subtype is the
// subtype te names, nil for any other name. built is nil when te names
// none of them.
func (c *checker) namedHead(te ast.TypeExpr, line, col int) (built Type, subtype *DistinctType) {
	payload, dt := c.headNames(te, line, col)
	if dt == nil {
		return payload, nil
	}
	return literalShapeOf(dt), subtypeOf(dt)
}

// headNames is what te, the name in front of a literal at line:col,
// names, without reporting anything about it: a variant, payload its
// payload, or a distinct type or subtype with a value, named. Both are nil
// for any other name.
func (c *checker) headNames(te ast.TypeExpr, line, col int) (payload Type, named *DistinctType) {
	mark, undeterminedMark := len(c.errors), len(c.undetermined)
	defer func() { c.errors, c.undetermined = c.errors[:mark], c.undetermined[:undeterminedMark] }()
	et, payload, head, ok := c.literalHead(te, line, col)
	if !ok {
		return nil, nil
	}
	if et != nil {
		return payload, nil
	}
	dt, ok := head.(*DistinctType)
	if !ok || dt.Inner == nil {
		return nil, nil
	}
	return nil, dt
}

// namedSeqKind is the kind of the collection the type or variant a named
// bracket literal heads is built on, a List when the name says nothing
// (its check reports why).
func (c *checker) namedSeqKind(n *ast.ListLit) ast.SeqKind {
	if built, _ := c.namedHead(n.TypeName, n.Line, n.Col); built != nil {
		return seqKindOf(built)
	}
	return ast.SeqList
}

func isMapType(t Type) bool { _, ok := resolveTypeVar(t).(*MapType); return ok }

// isSeqType reports whether t is a List, a Vector or a Set.
func isSeqType(t Type) bool { return isListType(t) || isVectorType(t) || isSetType(t) }

// namedIsMap reports whether te, the name of an empty brace literal
// `Name{}`, names std's `Map`, a distinct type over a map, a subtype of
// one or a variant whose payload is one, without reporting anything about
// it.
func (c *checker) namedIsMap(te ast.TypeExpr, line, col int) bool {
	if c.stdShapeHead(te) {
		return te.TypeString() == "Map"
	}
	built, _ := c.namedHead(te, line, col)
	return built != nil && isMapType(built)
}

// subtypeHead is the subtype te, the name in front of a literal at
// line:col, names when the subtype's base has the literal's shape (fits),
// or nil. Such a literal is the unnamed one where that subtype is
// expected. A subtype of another shape is reported as any type the literal
// does not fit.
func (c *checker) subtypeHead(te ast.TypeExpr, line, col int, fits func(Type) bool) *DistinctType {
	if built, dt := c.namedHead(te, line, col); dt != nil && fits(built) {
		return dt
	}
	return nil
}

// refuseOpaqueBase reports, at line:col, a literal headed by the subtype
// dt's name when it would build an opaque `type` this file may not build:
// a subtype of a `type` is written as that type's literal, which builds
// the type's value (distinctBaseOf). It answers whether it did.
func (c *checker) refuseOpaqueBase(dt *DistinctType, line, col int) bool {
	base := distinctBaseOf(dt)
	return base != nil && c.refuseOpaqueConstruction(line, col, base, "")
}

// spreadHeadTarget is the type a literal named te at line:col builds when
// it has spreads and te names a `type` over a collection of the literal's
// shape (fits): the instance its position expects (distinctTarget), which
// the unnamed literal builds where it is expected, so `Ids[..xs, 3]` is
// `[..xs, 3]` where an Ids is expected. ok is false for a literal with no
// spread and for any other name. target is nil after distinctTarget
// refused the literal, outside an opaque type's file.
func (c *checker) spreadHeadTarget(te ast.TypeExpr, line, col int, spreads []ast.Spread, fits func(Type) bool, expected Type) (target *DistinctType, ok bool) {
	if len(spreads) == 0 {
		return nil, false
	}
	_, dt := c.headNames(te, line, col)
	if dt == nil || dt.Subtype || !fits(resolveTypeVar(SubtypeBase(DistinctInner(dt)))) {
		return nil, false
	}
	t, built := c.distinctTarget(te.TypeString(), dt, line, col, expected)
	if !built {
		return nil, true
	}
	return t.distinct, true
}

// refuseNamedSpreads reports the first of spreads in a literal named te at
// line:col whose name spreadHeadTarget does not take but whose literal
// fits (a variant whose payload is of the literal's shape, a type over a
// type over one), at the spread: its call form takes the unnamed literal,
// form (`[..base, item]`), spreads and all. A name the literal does not
// fit is the named literal's own error. The spreads' heads are checked
// either way.
func (c *checker) refuseNamedSpreads(te ast.TypeExpr, line, col int, spreads []ast.Spread, fits func(Type) bool, form string) {
	if len(spreads) == 0 {
		return
	}
	if built, _ := c.namedHead(te, line, col); built != nil && fits(built) {
		name := te.TypeString()
		spelled := name + form[:1] + "..." + form[len(form)-1:]
		c.report(spreadErr(spreads[0], fmt.Sprintf("`%s` takes no spread `..`: a named literal takes one only for a type over a list, vector, set or map", spelled)).
			WithHint(fmt.Sprintf("write the spread in the literal its call form takes: `%s(%s)`", name, form)))
	}
	for _, sp := range spreads {
		if _, bare := sp.Head.(*ast.CurrentValue); !bare {
			c.checkNode(sp.Head)
		}
	}
}

// checkEmptyNamedMap types `Name{}` when Name is a type over a map: the
// declaration, not the tokens, says that the braces hold no fields of a
// struct but the entries of an empty map. expected is the type the
// literal's position expects, nil for none. ok is false for any other
// literal, which is a struct's.
func (c *checker) checkEmptyNamedMap(n *ast.StructLit, expected Type) (Type, bool) {
	if n.TypeName == nil || len(n.Fields) > 0 || len(n.Positional) > 0 || n.Spread != nil || !c.namedIsMap(n.TypeName, n.Line, n.Col) {
		return nil, false
	}
	n.EmptyMap = true
	if c.stdShapeHead(n.TypeName) {
		c.reportNamedLit(n.TypeName, "map", &ast.MapLit{})
		return &MapType{Key: c.freshTypeVar(), Val: c.freshTypeVar()}, true
	}
	// The instance its position expects, as any named literal builds
	// (distinctTarget): an empty map has no entry to solve an argument.
	t, ok := c.resolveShapeTarget(n.TypeName, n.Line, n.Col, n.TypeName.TypeString()+"{}", "map", "Map<K, V>", isMapType, expected)
	if !ok {
		return nil, true
	}
	// The empty map of a type with a rule in its chain is a literal of
	// it, checked as `Kvs{"a" => 1}` is.
	return c.checkCollectionSubtypeLit(n, c.shapeTargetResult(t)), true
}

// checkBracketLit types a bracket literal where expected is the type its
// position expects, nil for none, and records its kind.
func (c *checker) checkBracketLit(n *ast.ListLit, expected Type) Type {
	ty := c.checkCollectionSubtypeLit(n, c.checkBracketLitAs(n, expected))
	c.checkLoneSpread(n, ty)
	return ty
}

// checkLoneSpread reports a list, vector or set literal n of one spread
// and nothing else whose spread already has the literal's type ty:
// values are immutable, so the literal is the spread's own value, and is
// written as it (reportEmptySpread). A spread of a subtype of ty is one
// too, since widening a value changes nothing. A literal that converts
// its spread is not: a List spread where a Vector is expected, elements
// of a subtype widened to their base (`[..ps]` with `ps` a
// `List<PositiveInt>` as a `List<Int>`), or a value of a distinct type's
// inner type, which the literal builds the distinct type from.
func (c *checker) checkLoneSpread(n *ast.ListLit, ty Type) {
	if len(n.Items) != 0 || len(n.Spreads) != 1 || ty == nil {
		return
	}
	sp := n.Spreads[0]
	spreadTy := resolveTypeVar(c.fa.ExprTypes[sp.Head])
	if spreadTy == nil {
		return
	}
	lit := resolveTypeVar(ty)
	if TypesIdentical(spreadTy, lit) || subtypeWidensTo(spreadTy, lit) {
		c.reportEmptySpread(sp, "a "+n.Kind.String()+" spread with no elements")
	}
}

// checkBracketLitAs is checkBracketLit before a subtype it builds is
// checked.
func (c *checker) checkBracketLitAs(n *ast.ListLit, expected Type) Type {
	if n.TypeName != nil {
		if name := n.TypeName.TypeString(); name != "Map" && c.stdShapeHead(n.TypeName) {
			// `Vector[1, 2]` is the vector `[1, 2]` is where one is
			// expected, whatever is.
			n.ShapeHead = true
			if name == "List" {
				bare := *n
				bare.TypeName = nil
				c.reportNamedLit(n.TypeName, "list", &bare)
			}
			n.Kind = map[string]ast.SeqKind{"List": ast.SeqList, "Vector": ast.SeqVector, "Set": ast.SeqSet}[name]
			if dt := c.shapeHeadSubtype(expected); dt != nil {
				// `Vector[x]` where a NonEmptyVector is expected builds it,
				// as `[x]` does: a subtype's value is one of its base.
				if in := resolveTypeVar(subtypeBaseOf(dt)); seqKindOf(in) == n.Kind && (isListType(in) || isVectorType(in) || isSetType(in)) {
					ty := c.checkSeqLit(n, n.Kind, in, nil)
					if ty == nil {
						return nil
					}
					return c.distinctLiteralType(dt, in, ty)
				}
			}
			return c.checkSeqLit(n, n.Kind, expected, nil)
		}
		if dt := c.subtypeHead(n.TypeName, n.Line, n.Col, isSeqType); dt != nil {
			// `Short[1, 2]` is `[1, 2]` where a Short is expected.
			n.ShapeHead = true
			if c.refuseOpaqueBase(dt, n.Line, n.Col) {
				c.checkSeqLit(n, ast.SeqList, nil, nil)
				return nil
			}
			expected = c.freshDistinct(dt, expected)
		} else if target, ok := c.spreadHeadTarget(n.TypeName, n.Line, n.Col, n.Spreads, isSeqType, expected); ok {
			// `Ids[..xs, 3]` is `[..xs, 3]` where an Ids is expected.
			n.ShapeHead = true
			if target == nil {
				c.checkSeqLit(n, ast.SeqList, nil, nil)
				return nil
			}
			expected = target
		} else {
			n.Kind = c.namedSeqKind(n)
			c.refuseNamedSpreads(n.TypeName, n.Line, n.Col, n.Spreads, isSeqType, "[..base, item]")
			switch n.Kind {
			case ast.SeqVector:
				return c.checkNamedVectorLit(n, expected)
			case ast.SeqSet:
				return c.checkNamedSetLit(n, expected)
			}
			return c.checkNamedListLit(n, expected)
		}
	}
	kind, target, inner := c.seqKindExpected(expected)
	if kind == ast.SeqList && target == nil && len(n.Spreads) > 0 && !isListType(expected) {
		if _, iter := iterElemType(expected); !iter {
			kind = c.spreadKind(n)
		}
	}
	n.Kind = kind
	ty := c.checkSeqLit(n, kind, inner, target)
	if target != nil && ty != nil {
		return c.distinctLiteralType(target, inner, ty)
	}
	return ty
}

// NamedLitCode tags the error for a list or map literal with std's
// `List` or `Map` in front.
const NamedLitCode = "named-collection-literal"

// reportNamedLit reports a literal of kind ("list", "map") written with
// the std collection's name in front, `List[...]` or `Map{...}`, at the
// name. bare is the literal without the name: the help shows it when it
// fits on a line, and the fix removes the name.
func (c *checker) reportNamedLit(name ast.TypeExpr, kind string, bare ast.Node) {
	e := errAt(name, "a "+kind+" literal has no name in front")
	e.Code = NamedLitCode
	head := "`" + name.TypeString() + "`"
	hint := "write the literal without " + head
	if text := format.RenderNode(bare); !strings.Contains(text, "\n") {
		hint = "write `" + text + "`"
	}
	if st, ok := name.(*ast.SimpleType); ok {
		e.Line, e.Col, e.EndLine, e.EndCol = st.Line, st.Col, st.Line, st.Col+len(st.Name)
		e.Fix = parser.Replace("Remove "+head, st.Line, st.Col, st.Line, st.Col+len(st.Name), "")
	}
	c.report(e.WithHint(hint))
}

// spreadKind is the kind of an unnamed bracket literal with spreads whose
// position expects no collection: the collection its first spread with a
// type of its own is, when that is a Vector or a Set (`[..v, x]` with `v`
// a vector is one), else a List. The spread is checked again with the
// literal, so what this check reports is dropped.
func (c *checker) spreadKind(n *ast.ListLit) ast.SeqKind {
	for _, sp := range n.Spreads {
		if _, bare := sp.Head.(*ast.CurrentValue); bare || needsExpectedType(sp.Head) {
			continue
		}
		mark, undeterminedMark := len(c.errors), len(c.undetermined)
		t := c.checkNode(sp.Head)
		c.errors, c.undetermined = c.errors[:mark], c.undetermined[:undeterminedMark]
		return seqKindOf(t)
	}
	return ast.SeqList
}

// checkSeqLit types the literal n as a collection of kind, where expected
// is the type its position expects, nil for none. Only an expected type of
// that collection, or an `Iter`, gives its elements a type. A literal with
// spreads is checked the same way for the three kinds (checkSeqSpreadLit),
// where builds is the distinct type the literal builds over the
// collection, nil for none, whose values its spreads may be
// (ownTypeSpread).
func (c *checker) checkSeqLit(n *ast.ListLit, kind ast.SeqKind, expected Type, builds *DistinctType) Type {
	switch kind {
	case ast.SeqVector:
		elemTy, ok := vectorElemType(expected)
		if !ok {
			elemTy, ok = iterElemType(expected)
		}
		if len(n.Spreads) > 0 {
			if !ok {
				elemTy = nil
			}
			return c.checkSeqSpreadLit(n, vectorSpreads.building(builds), elemTy)
		}
		if ok {
			return c.checkVectorLitExpecting(n, elemTy)
		}
		return c.checkVectorLit(n)
	case ast.SeqSet:
		elemTy, ok := setElemType(expected)
		if !ok {
			elemTy, ok = iterElemType(expected)
		}
		if len(n.Spreads) > 0 {
			if !ok {
				elemTy = nil
			}
			return c.checkSeqSpreadLit(n, setSpreads.building(builds), elemTy)
		}
		if ok {
			return c.checkSetLitExpecting(n, elemTy)
		}
		return c.checkSetLit(n)
	}
	var elemTy Type
	if lt, ok := resolveTypeVar(expected).(*ListType); ok {
		elemTy = lt.Elem
	} else if e, ok := iterElemType(expected); ok {
		// A collection literal is an `Iter` of its element type, so an
		// expected `Iter<T>` pushes T into the items as `List<T>` would:
		// `Iter.to_map([(.North, .Cave)])` expected to be
		// `Map<Direction, Place>` checks each tuple against
		// `(Direction, Place)`.
		elemTy = e
	}
	if len(n.Spreads) > 0 {
		// The heads of `[h, ..rest]` are elements and the tail a list of
		// them, so an expected list pushes its element type into each head
		// (`[.Red, ..rest]` against `List<Color>`) and the whole into the
		// tail.
		return c.checkSeqSpreadLit(n, listSpreads.building(builds), elemTy)
	}
	if elemTy != nil {
		// Heterogeneous list literals need the expected element type pushed
		// down so `embeds` subtype coercion works at element granularity:
		// `[circle, rectangle, Shape.Point]: List<Shape>` accepts each
		// element where Shape is the unifying enum.
		return c.checkListLitExpecting(n, elemTy)
	}
	return c.checkListLit(n)
}
