package analysis

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// Literals and patterns that name a type built on a built-in shape.
//
// A type built on a shape is named in front of the shape's literal:
// `Path[1, 2]` is a distinct type over a vector, `.Items[1]` a variant whose
// payload is one, `Tags["a"]` a distinct type over a set, `Pair(1, "x")` a
// distinct type over a tuple. The struct and map forms (`Point{...}`,
// `Kvs{...}`) are checkStructLit's and checkNamedMapLit's. Which collection a
// bracket literal's name is built on comes from its declaration
// (bracket_literals.go); this file resolves the name and checks the
// elements against what the shape holds there. Every named list, vector,
// set and map literal resolves its name through literalHead and builds
// what it names through variantTarget or distinctTarget, which refuses an
// opaque type outside its file and builds the instance of a generic type
// its position expects: the list and map literals of checker.go
// (checkNamedListLit, checkNamedMapLit) as the vector, set and empty-map
// literals here. Each keeps its own wording for a name of another shape.

// shapeTarget is what a literal naming a type built on its shape builds: a
// variant of enum, whose payload is inner, or the distinct type over inner.
type shapeTarget struct {
	name     string
	enum     *EnumType
	subs     map[*TypeParam_]Type
	canInfer bool
	distinct *DistinctType
	inner    Type
}

// resolveShapeTarget resolves te, the name in front of a literal, to a
// variant whose payload has the shape or a distinct type over the shape.
// spelled is the literal as its head reads (`Path[...]`), shape names the
// shape in messages, form is the type the shape is written as (`Vector<T>`)
// and fits reports whether a type has the shape. expected is the type the
// literal's position expects, nil for none (distinctTarget). ok is false
// after an error is reported.
func (c *checker) resolveShapeTarget(te ast.TypeExpr, line, col int, spelled, shape, form string, fits func(Type) bool, expected Type) (shapeTarget, bool) {
	name := te.TypeString()
	et, payload, named, ok := c.literalHead(te, line, col)
	if !ok {
		return shapeTarget{}, false
	}
	if et != nil {
		if !fits(payload) {
			c.addError(line, col, fmt.Sprintf(
				"variant %s does not take a %s payload; `%s` requires a variant whose payload is `%s`",
				name, shape, spelled, form))
			return shapeTarget{}, false
		}
		return c.variantTarget(name, et, payload), true
	}
	dt, ok := named.(*DistinctType)
	if !ok || !fits(literalShapeOf(dt)) {
		what := ""
		if ok && dt.Inner != nil {
			what = fmt.Sprintf(" (it wraps %s)", dt.Inner)
		}
		c.addError(line, col, fmt.Sprintf(
			"%s is not a type over a %s%s; `%s` requires `type %s %s`",
			name, shape, what, spelled, name, form))
		return shapeTarget{}, false
	}
	return c.distinctTarget(name, dt, line, col, expected)
}

// literalHead resolves te, the name in front of a literal at line:col, to
// what it names: a variant, enum its enum and payload its payload, or a
// declared type, named. ok is false after an error is reported: a variant
// its position does not let be named bare
// (resolveVariantPrefixInValuePos), or a name that names nothing. Every
// named literal's check starts here, and namedHead reads it with its
// errors dropped.
func (c *checker) literalHead(te ast.TypeExpr, line, col int) (enum *EnumType, payload, named Type, ok bool) {
	enum, payload, variant, ok := c.resolveVariantPrefixInValuePos(te, line, col)
	if ok && c.refuseOpaqueVariant(line, col, enum, variant) {
		return nil, nil, nil, false
	}
	if !ok || enum != nil {
		return enum, payload, nil, ok
	}
	name := te.TypeString()
	named = c.reg.Lookup(name)
	if named == nil {
		c.report(TypeError{Line: line, Col: col, Message: fmt.Sprintf("undefined type %s", name)}.WithHint(didYouMean(name, c.typeNamesAt(line, col))))
		return nil, nil, nil, false
	}
	return nil, nil, named, true
}

// variantTarget is the target of a literal named for the variant name of
// et, whose payload has the literal's shape.
func (c *checker) variantTarget(name string, et *EnumType, payload Type) shapeTarget {
	et = enumAsDeclared(et)
	subs, canInfer := c.seedVariantTypeArgs(et)
	return shapeTarget{name: name, enum: et, subs: subs, canInfer: canInfer, inner: payload}
}

// distinctTarget is the target of a literal named for the distinct type
// dt, whose literal has the shape the caller checked: the instance of dt
// its position expects, as the call form builds (freshDistinct: `w:
// Ids<PositiveInt> = Ids[1, 2]` builds an Ids<PositiveInt>, its elements
// checked as PositiveInts), else dt at fresh type arguments, over the
// shape its literal is written as (literalShapeOf). expected is the type
// the position expects, nil for none. ok is false after the construction
// is refused outside an opaque type's file, which for a subtype of a
// `type` is the file of the type its literal builds (distinctBaseOf).
func (c *checker) distinctTarget(name string, dt *DistinctType, line, col int, expected Type) (shapeTarget, bool) {
	if c.refuseOpaqueConstruction(line, col, dt, "") || c.refuseOpaqueBase(dt, line, col) {
		return shapeTarget{}, false
	}
	dt = c.freshDistinct(dt, expected)
	return shapeTarget{name: name, distinct: dt, inner: literalShapeOf(dt)}, true
}

// result is the type a literal builds once its elements are checked.
func (c *checker) shapeTargetResult(t shapeTarget) Type {
	if t.enum != nil {
		return c.instantiateVariantLit(t.enum, t.subs)
	}
	return t.distinct
}

// checkShapeElem checks one element of a named literal against elem, the
// type the shape holds there.
func (c *checker) checkShapeElem(t shapeTarget, item ast.Node, elem Type, what string) {
	if t.enum != nil {
		c.checkVariantPayloadValue(item, elem, t.subs, t.canInfer, what)
		return
	}
	ty := c.checkNodeExpecting(item, elem)
	if ty == nil {
		return
	}
	line, col := nodeLineCol(item)
	if !c.argMatchesParam(ty, elem, c.site(line, col, RecordingKindCallSite)) {
		c.addMismatch(line, col, elem, ty, c.typef("%s: expected %s, got %s", what, elem, ty))
	}
}

func isVectorType(t Type) bool { _, ok := vectorElemType(t); return ok }
func isSetType(t Type) bool    { _, ok := setElemType(t); return ok }

// checkNamedVectorLit types `Path[1, 2]` and `.Items[1, 2]`, where
// expected is the type its position expects, nil for none.
func (c *checker) checkNamedVectorLit(n *ast.ListLit, expected Type) Type {
	spelled := n.TypeName.TypeString() + "[...]"
	t, ok := c.resolveShapeTarget(n.TypeName, n.Line, n.Col, spelled, "vector", "Vector<T>", isVectorType, expected)
	if !ok {
		for _, item := range n.Items {
			c.checkNode(item)
		}
		return nil
	}
	elem, _ := vectorElemType(t.inner)
	for _, item := range n.Items {
		c.checkShapeElem(t, item, elem, t.name+" element type")
	}
	return c.shapeTargetResult(t)
}

// checkNamedSetLit types `Tags["a", "b"]`, where expected is the type its
// position expects, nil for none.
func (c *checker) checkNamedSetLit(n *ast.ListLit, expected Type) Type {
	spelled := n.TypeName.TypeString() + "[...]"
	t, ok := c.resolveShapeTarget(n.TypeName, n.Line, n.Col, spelled, "set", "Set<T>", isSetType, expected)
	if !ok {
		for _, item := range n.Items {
			c.checkNode(item)
		}
		return nil
	}
	elem, _ := setElemType(t.inner)
	for _, item := range n.Items {
		c.checkShapeElem(t, item, elem, t.name+" element type")
	}
	return c.shapeTargetResult(t)
}

// listPatternKind is the collection a bracket pattern takes apart: the
// one its subject is, through a distinct type built on it (subtypeBaseOf)
// or, for a pattern naming a variant (`.Items[x]`), that variant's
// payload. A List where the subject says nothing, whose check reports why.
func (c *checker) listPatternKind(n *ast.ListPattern, subject Type) ast.SeqKind {
	t := resolveTypeVar(subject)
	switch {
	case isVectorType(t):
		return ast.SeqVector
	case isSetType(t):
		return ast.SeqSet
	}
	switch t := t.(type) {
	case *EnumType:
		if typeName := c.patternShapeName(n, n.TypeName); typeName != nil {
			mark, undeterminedMark := len(c.errors), len(c.undetermined)
			_, payload, _ := c.resolveVariantPrefixOrDot(typeName, t)
			c.errors, c.undetermined = c.errors[:mark], c.undetermined[:undeterminedMark]
			return seqKindOf(substituteScrutineeArgs(payload, t))
		}
	case *DistinctType:
		return seqKindOf(subtypeBaseOf(t))
	}
	return ast.SeqList
}

// shapePatternTarget is the type n, a vector or set pattern, takes apart
// at expectedTy: the vector or set itself, the one a distinct type is built
// on (subtypeBaseOf), or a variant's payload when the pattern names the variant, which
// it records (PatternVariants). shape is "vector" or "set", and fits
// reports a type of the shape. It is nil after an error is reported.
func (c *checker) shapePatternTarget(n *ast.ListPattern, expectedTy Type, shape string, fits func(Type) bool) Type {
	typeName, line, col := c.patternShapeName(n, n.TypeName), n.Line, n.Col
	if fits(expectedTy) && typeName == nil {
		return expectedTy
	}
	if et, ok := expectedTy.(*EnumType); ok && typeName != nil {
		pet, payload, vname := c.resolveVariantPrefixOrDot(typeName, et)
		if pet == nil || vname == "" {
			c.addError(line, col, fmt.Sprintf(
				"%s pattern `%s[...]` names no variant of %s",
				shape, typeName.TypeString(), et.Name))
			return nil
		}
		if st, ok := typeName.(*ast.SimpleType); ok && !c.allowsBareVariantPattern(st.Name, Pos{Line: st.Line, Col: st.Col}) {
			c.addError(st.Line, st.Col, bareVariantPatternMessage(st.Name, et.Name))
		}
		if pet.Name != et.Name {
			c.addError(line, col, fmt.Sprintf("variant %s belongs to %s, not scrutinee type %s", vname, pet.Name, et.Name))
		}
		c.fa.recordPatternVariant(typeName, vname)
		if c.refuseOpaqueVariantPattern(line, col, findVariant(et, vname), true) {
			return nil
		}
		payload = substituteScrutineeArgs(payload, et)
		if !fits(payload) {
			c.addError(line, col, fmt.Sprintf(
				"variant %s does not take a %s payload; a `%s[...]` pattern requires a variant whose payload is one",
				vname, shape, typeName.TypeString()))
			return nil
		}
		return payload
	}
	if dt, ok := expectedTy.(*DistinctType); ok && !fits(dt) && fits(subtypeBaseOf(dt)) {
		if typeName != nil {
			c.patternNamesDistinct(typeName, dt, line, col)
		}
		if name, home := c.opaqueOutside(dt); name != "" {
			c.addError(line, col, opaqueDestructureMessage(name, home))
			return nil
		}
		return resolveTypeVar(subtypeBaseOf(dt))
	}
	if typeName != nil {
		c.addError(line, col, fmt.Sprintf(
			"%s pattern `%s[...]` requires a type over a %s, got %s",
			shape, typeName.TypeString(), shape, expectedTy))
		return nil
	}
	c.addError(line, col, fmt.Sprintf("%s pattern requires a %s, got %s", shape, shape, expectedTy))
	return nil
}

// vectorRestMessage is the error at a `..` of a vector or set pattern that
// a pattern other than a name follows.
const vectorRestMessage = "the rest of a %s pattern is a name or nothing: `..rest` or `..`"

// checkSpreadRest reports a rest after the `..` of a vector or set pattern
// that is not a name or `_`.
func (c *checker) checkSpreadRest(n *ast.ListPattern, shape string) {
	switch n.TailSpread.(type) {
	case nil, *ast.IdentPattern, *ast.WildcardPattern:
		return
	}
	c.addError(n.SpreadLine, n.SpreadCol, fmt.Sprintf(vectorRestMessage, shape))
}

// checkVectorPattern checks `[first, ..rest]`, `[.., last]` and the rest
// over a vector: each element pattern against the element type, and the
// rest, a name or `_`, against the vector type, since it binds a vector of
// the elements in between.
func (c *checker) checkVectorPattern(n *ast.ListPattern, expectedTy Type) {
	c.checkSpreadRest(n, "vector")
	check := func(elem, vec Type) {
		for _, h := range n.Heads {
			c.checkPattern(h, elem)
		}
		if rest := n.Rest(); rest != nil {
			c.checkPattern(rest, vec)
		} else if n.BareRest {
			// A bare `..` matches the elements between, and binds nothing.
			c.recordPattern(n.TailSpread, vec)
		}
		for _, t := range n.Tails {
			c.checkPattern(t, elem)
		}
	}
	if expectedTy == nil {
		check(nil, nil)
		return
	}
	vec := c.shapePatternTarget(n, expectedTy, "vector", isVectorType)
	if vec == nil {
		check(nil, nil)
		return
	}
	elem, _ := vectorElemType(vec)
	check(elem, vec)
}

// setPatternElementMessage is the error for something written in a set
// pattern's element place that is not a constant: an element is a value
// the set must contain.
const setPatternElementMessage = "an element of a set pattern is a constant the set contains, not a place to bind: %s"

// setPatternElement reports whether e may be an element of a set pattern:
// a number, string or codepoint literal, which is the value to look up.
func setPatternElement(e ast.Node) bool {
	switch e.(type) {
	case *ast.IntLit, *ast.FloatLit, *ast.DecimalLit, *ast.PercentLit, *ast.StringLit, *ast.CodepointLit:
		return true
	}
	return false
}

// checkSetPattern checks `["admin", ..rest]` over a set: each element is a
// constant the set must contain, checked against the element type, and the
// rest, a name or `_` after a last `..`, binds the set of the other
// elements.
func (c *checker) checkSetPattern(n *ast.ListPattern, expectedTy Type) {
	c.checkSpreadRest(n, "set")
	if len(n.Tails) > 0 {
		c.addError(n.SpreadLine, n.SpreadCol, "set pattern `..` must be the last element")
	}
	var set, elem Type
	if expectedTy != nil {
		set = c.shapePatternTarget(n, expectedTy, "set", isSetType)
		elem, _ = setElemType(set)
	}
	for _, e := range n.Heads {
		switch v := e.(type) {
		case *ast.WildcardPattern:
			c.addError(v.Line, v.Col, fmt.Sprintf(setPatternElementMessage, "`_` names no value; `..` matches the other elements"))
			continue
		case *ast.IdentPattern:
			c.addError(v.Line, v.Col, fmt.Sprintf(setPatternElementMessage, fmt.Sprintf("`%s` would bind a name; `..%s` binds the other elements, and a guard tests a value in scope (`when Set.contains?(s, %s)`)", v.Name, v.Name, v.Name)))
			continue
		}
		if !setPatternElement(e) {
			line, col := nodeLineCol(e)
			c.addError(line, col, fmt.Sprintf(setPatternElementMessage, "write a number, string or codepoint"))
			continue
		}
		if elem == nil {
			c.checkNode(e)
			continue
		}
		ty := c.checkNodeExpecting(e, elem)
		if ty != nil && !c.litOpenElemFits(elem, ty) {
			c.report(errAt(e, c.typef("set pattern element type mismatch: expected %s, got %s", elem, ty)).WithHint(c.mismatchHint(elem, ty)))
		}
	}
	if rest := n.Rest(); rest != nil {
		c.checkPattern(rest, set)
	} else if n.BareRest {
		// A bare `..` matches the other elements, and binds nothing.
		c.recordPattern(n.TailSpread, set)
	}
}
