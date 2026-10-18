package analysis

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// Literals and patterns that name a type built on a built-in shape.
//
// Every literal of a built-in shape starts with that shape's symbol, and a
// type built on the shape writes its name right after it: `#Path[1, 2]` is a
// distinct type over a vector, `#.Items[1]` a variant whose payload is one,
// `%Tags["a"]` a distinct type over a set, `#Pair(1, "x")` a distinct type
// over a tuple. The struct and map forms (`#Point{...}`, `%Kvs{...}`) are
// checkStructLit's and checkMapLit's. The parser knows the shape from the
// token after the name; this file resolves the name and checks the elements
// against what the shape holds there.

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

// resolveShapeTarget resolves te, the name after a literal's symbol, to a
// variant whose payload has the shape or a distinct type over the shape.
// spelled is the literal as its head reads (`#Path[...]`), shape names the
// shape in messages, form is the type the shape is written as (`Vector<T>`)
// and fits reports whether a type has the shape. variants says whether a
// variant may be named: a tuple-payload variant is a call, `.V(#(a, b))`.
// ok is false after an error is reported.
func (c *checker) resolveShapeTarget(te ast.TypeExpr, line, col int, spelled, shape, form string, fits func(Type) bool, variants bool) (shapeTarget, bool) {
	name := te.TypeString()
	if variants {
		et, payload, _, posOK := c.resolveVariantPrefixInValuePos(te, line, col)
		if !posOK {
			return shapeTarget{}, false
		}
		if et != nil {
			if !fits(payload) {
				c.addError(line, col, fmt.Sprintf(
					"variant %s does not take a %s payload; `%s` requires a variant whose payload is `%s`",
					name, shape, spelled, form))
				return shapeTarget{}, false
			}
			et = enumAsDeclared(et)
			subs, canInfer := c.seedVariantTypeArgs(et)
			return shapeTarget{name: name, enum: et, subs: subs, canInfer: canInfer, inner: payload}, true
		}
	} else if dvt, ok := te.(*ast.DotVariantType); ok {
		c.addError(line, col, fmt.Sprintf(
			"a variant takes its tuple as one value: write `.%s(#(...))`", dvt.Name))
		return shapeTarget{}, false
	}
	named := c.reg.Lookup(name)
	if named == nil {
		c.report(TypeError{Line: line, Col: col, Message: fmt.Sprintf("undefined type %s", name)}.WithHint(didYouMean(name, c.typeNamesAt(line, col))))
		return shapeTarget{}, false
	}
	dt, ok := named.(*DistinctType)
	if !ok || !fits(dt.Inner) {
		what := ""
		if ok && dt.Inner != nil {
			what = fmt.Sprintf(" (it wraps %s)", dt.Inner)
		}
		c.addError(line, col, fmt.Sprintf(
			"%s is not a type over a %s%s; `%s` requires `type %s %s`",
			name, shape, what, spelled, name, form))
		return shapeTarget{}, false
	}
	if dt.Opaque && (c.fa == nil || c.fa.FilePath != dt.OwningSourceFile) {
		c.addError(line, col, fmt.Sprintf(
			"constructor of opaque type '%s' is private to its defining module — use an exported constructor function", dt.Name))
		return shapeTarget{}, false
	}
	return shapeTarget{name: name, distinct: dt, inner: dt.Inner}, true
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
	if !c.argMatchesParam(ty, elem, c.recPos(line, col), RecordingKindCallSite) {
		c.addMismatch(line, col, elem, ty, c.typef("%s: expected %s, got %s", what, elem, ty))
	}
}

func isVectorType(t Type) bool { _, ok := vectorElemType(t); return ok }
func isSetType(t Type) bool    { _, ok := setElemType(t); return ok }
func isTupleType(t Type) bool  { _, ok := resolveTypeVar(t).(*TupleType); return ok }

// checkNamedVectorLit types `#Path[1, 2]` and `#.Items[1, 2]`.
func (c *checker) checkNamedVectorLit(n *ast.VectorLit) Type {
	spelled := "#" + n.TypeName.TypeString() + "[...]"
	t, ok := c.resolveShapeTarget(n.TypeName, n.Line, n.Col, spelled, "vector", "Vector<T>", isVectorType, true)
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

// checkNamedSetLit types `%Tags["a", "b"]`.
func (c *checker) checkNamedSetLit(n *ast.SetLit) Type {
	spelled := "%" + n.TypeName.TypeString() + "[...]"
	t, ok := c.resolveShapeTarget(n.TypeName, n.Line, n.Col, spelled, "set", "Set<T>", isSetType, true)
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

// checkNamedTupleLit types `#Pair(1, "x")`: a distinct type over a tuple,
// built from the tuple's elements.
func (c *checker) checkNamedTupleLit(n *ast.TupleLit) Type {
	spelled := "#" + n.TypeName.TypeString() + "(...)"
	t, ok := c.resolveShapeTarget(n.TypeName, n.Line, n.Col, spelled, "tuple", "#(...)", isTupleType, false)
	if !ok {
		for _, item := range n.Items {
			c.checkNode(item)
		}
		return nil
	}
	tt := resolveTypeVar(t.inner).(*TupleType)
	if len(tt.Elems) != len(n.Items) {
		for _, item := range n.Items {
			c.checkNode(item)
		}
		c.addError(n.Line, n.Col, fmt.Sprintf(
			"%s wraps %s, a tuple of %d elements; `#%s(...)` has %d",
			t.name, tt, len(tt.Elems), t.name, len(n.Items)))
		return t.distinct
	}
	for i, item := range n.Items {
		c.checkShapeElem(t, item, tt.Elems[i], fmt.Sprintf("element %d of %s", i+1, t.name))
	}
	return t.distinct
}

// checkNamedTuplePattern checks `#Pair(a, b)`, which takes a distinct type
// over a tuple apart along with its tuple.
func (c *checker) checkNamedTuplePattern(n *ast.TuplePattern, expectedTy Type) {
	untyped := func() {
		for _, sub := range n.Patterns {
			c.checkPattern(sub, nil)
		}
	}
	if expectedTy == nil {
		untyped()
		return
	}
	name := n.TypeName.TypeString()
	dt, ok := expectedTy.(*DistinctType)
	if !ok {
		c.addError(n.Line, n.Col, fmt.Sprintf(
			"tuple pattern `#%s(...)` takes apart a distinct type over a tuple, but the value is %s %s",
			name, articleFor(expectedTy.String()), expectedTy))
		untyped()
		return
	}
	if !distinctTypeNameMatches(name, dt.Name) {
		c.addError(n.Line, n.Col, fmt.Sprintf("distinct type pattern %s does not match type %s", name, dt.Name))
		untyped()
		return
	}
	if dt.Opaque && (c.fa == nil || c.fa.FilePath != dt.OwningSourceFile) {
		c.addError(n.Line, n.Col, fmt.Sprintf(
			"cannot destructure opaque type '%s' outside its defining module", dt.Name))
		untyped()
		return
	}
	tt, ok := resolveTypeVar(dt.Inner).(*TupleType)
	if !ok {
		c.addError(n.Line, n.Col, fmt.Sprintf(
			"%s wraps %s, not a tuple; take it apart with `%s(x)`", dt.Name, dt.Inner, name))
		untyped()
		return
	}
	if len(n.Patterns) != len(tt.Elems) {
		c.addError(n.Line, n.Col, fmt.Sprintf("tuple pattern has %d elements but expected %d", len(n.Patterns), len(tt.Elems)))
		untyped()
		return
	}
	for i, sub := range n.Patterns {
		c.checkPattern(sub, tt.Elems[i])
	}
}
