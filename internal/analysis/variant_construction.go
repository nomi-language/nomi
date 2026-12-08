package analysis

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// Construction through a struct-shaped or `embeds` variant.
//
// The rule: `Enum.V` followed by a construction syntax takes exactly the
// construction syntaxes the variant's shape takes.
//
//   - A struct-shaped variant, declared inline (`Rect{w: Float, h: Float}`) or
//     embedded (`embeds Circle`), takes a struct's two forms: the brace form
//     `Shape.Rect{...}` (checkStructVariantLit) and the record call form
//     `Shape.Rect({...})`, which this file checks. Omitted fields take their
//     defaults in both. A struct has no positional call form, so neither does
//     the variant.
//   - An embedded wrapping distinct takes the distinct's call form:
//     `Shape.Id(5)` is checked as `Id(5)` is and builds an `Id`.
//   - An embedded zero-sized type takes no arguments: `Shape.Expired`.
//   - A bare variant is a value and takes no construction syntax:
//     `Shape.Dot`, never `Shape.Dot()` or `Shape.Dot{}` (noDataVariantError).
//   - A variant with a payload that is not struct-shaped takes its call form
//     alone: `Shape.Seg{}` is refused (notStructShapedLitError).
//
// Passing an already-built value of the embedded type is not construction.
// `Shape.Circle(c)` with `c: Circle` is rejected with a message naming the
// forms that work; the value widens to `Shape` at any `Shape`-typed position
// on its own, which is what a caller holding one wants.

// variantCtor is a call callee that names a struct-shaped or embedded variant.
type variantCtor struct {
	et        *EnumType
	vd        *VariantDef
	label     string // `Shape.Rect`, for diagnostics
	line, col int    // the variant name's position
	// written: the call's type arguments name et's instance
	// (`Holder.Rec<Int>({value: 1})`, constructorInstance).
	written bool
}

// embeddedBuilt is the type the variant's call form builds beside its enum:
// the type an `embeds` variant embeds, whose own call form `Enum.T(...)`
// is. Nil for a variant that embeds none.
func (form variantCtor) embeddedBuilt() Type {
	if form.vd == nil || form.vd.Kind != VariantEmbedded {
		return nil
	}
	return form.vd.Embedded
}

// variantCtorCallee reports whether callee names a struct-shaped or embedded
// variant of the enum fnTy constructs. Positional and bare variants are not
// claimed: their call forms are ordinary function calls.
func (c *checker) variantCtorCallee(callee ast.Node, fnTy Type) (variantCtor, bool) {
	var et *EnumType
	switch t := fnTy.(type) {
	case *FuncType:
		et, _ = t.Return.(*EnumType)
	case *EnumType:
		et = t
	}
	if et == nil {
		return variantCtor{}, false
	}
	var name string
	var line, col int
	switch fn := callee.(type) {
	case *ast.FieldAccess:
		if fn.Field == nil || !c.isVariantQualifier(fn, et) {
			return variantCtor{}, false
		}
		name, line, col = fn.Field.Name, fn.Field.Line, fn.Field.Col
	case *ast.DotVariant:
		if fn.ResolvedEnum == "" {
			return variantCtor{}, false
		}
		name, line, col = fn.Name, fn.Line, fn.Col
	default:
		return variantCtor{}, false
	}
	vd := variantDefNamed(et, name)
	if vd == nil {
		return variantCtor{}, false
	}
	switch vd.Kind {
	case VariantStruct:
	case VariantEmbedded:
		// An embedded ENUM has no construction form of its own and does not
		// widen; its variant keeps the ordinary call path.
		switch vd.Embedded.(type) {
		case *StructType, *DistinctType:
		default:
			if !embeddedZeroSized(vd) {
				return variantCtor{}, false
			}
		}
	default:
		return variantCtor{}, false
	}
	return variantCtor{et: et, vd: vd, label: et.Name + "." + name, line: line, col: col}, true
}

// isVariantQualifier reports whether `Q.V` names a variant of et: the
// reference recorded at V is an enum variant, or Q spells the enum itself.
func (c *checker) isVariantQualifier(fa *ast.FieldAccess, et *EnumType) bool {
	if c.fa != nil {
		if sym, ok := c.fa.References[Pos{Line: fa.Field.Line, Col: fa.Field.Col}]; ok && sym != nil {
			for sym.Resolved != nil {
				sym = sym.Resolved
			}
			return sym.Kind == SymbolEnumVariant
		}
	}
	switch obj := fa.Object.(type) {
	case *ast.TypeIdent:
		return obj.Name == et.Name
	case *ast.FieldAccess:
		return obj.Field != nil && obj.Field.Name == et.Name
	}
	return false
}

// variantIsValue reports whether a variant, whose payload at the instance in
// hand is dataType, is a value rather than a constructor: it carries no
// payload, or it embeds a zero-sized type (`embeds Expired`), which is its
// one value. A positional payload of a zero-sized type (`Ping(Unit)`) is
// still a payload: `Signal.Ping(Unit)` constructs the variant.
func variantIsValue(vd *VariantDef, dataType Type) bool {
	return dataType == nil || vd.Kind == VariantEmbedded && IsZeroSized(dataType)
}

// embeddedZeroSized reports whether an embedded variant's type carries no
// value, so the variant is a value rather than a constructor.
func embeddedZeroSized(vd *VariantDef) bool {
	if dt, ok := vd.Embedded.(*DistinctType); ok {
		return dt.Inner == nil
	}
	return vd.DataType == nil || IsZeroSized(vd.DataType)
}

// checkVariantCtorCall checks `Enum.V(args)` for a struct-shaped or embedded
// variant. It returns false only for the shapes it leaves to the ordinary
// call path: a placeholder (partial application) of a distinct embed, and a
// distinct embed whose inner type mentions a type parameter. A placeholder
// of a distinct embed with a rule in its chain is refused: it would make
// the call form a function of any value (refuseCheckedEmbedFunction).
func (c *checker) checkVariantCtorCall(n *ast.Call, form variantCtor) (Type, bool) {
	c.recordPositional(n, false)
	form, failed := c.variantCtorInstance(n, form)
	if failed {
		c.checkArgs(n.Args)
		return nil, true
	}
	vd := form.vd
	if vd.Kind == VariantEmbedded {
		if embeddedZeroSized(vd) {
			c.checkArgs(n.Args)
			c.addError(form.line, form.col, zeroSizedCallMessage(form))
			return form.et, true
		}
		if dt, ok := vd.Embedded.(*DistinctType); ok {
			if c.reportNamedCtorArgs(n.Args, distinctValueNameHint) {
				return form.et, true
			}
			if callHasPlaceholder(n.Args) && c.refuseCheckedEmbedFunction(form) {
				c.checkArgs(n.Args)
				return nil, true
			}
			if callHasPlaceholder(n.Args) || ContainsTypeParam(dt.Inner) {
				return nil, false
			}
			c.checkDistinctEmbedArgs(n, form, dt)
			return form.et, true
		}
	}
	return c.checkStructShapedVariantCall(n, form), true
}

// variantCtorInstance is form at the enum instance the construction n's
// type arguments name, which are the enum's (constructorInstance), and
// whether they failed.
func (c *checker) variantCtorInstance(n *ast.Call, form variantCtor) (variantCtor, bool) {
	if n.TypeArgs == nil {
		return form, false
	}
	inst, failed := c.constructorInstance(n, form.et)
	if failed {
		return form, true
	}
	form.et, form.written = inst.(*EnumType), true
	return form, false
}

// structShapedVariantCallee reports whether callee names a struct-shaped
// variant, inline or embedded, whose construction takes a record.
func (c *checker) structShapedVariantCallee(callee ast.Node, fnTy Type) bool {
	form, ok := c.variantCtorCallee(callee, fnTy)
	if !ok {
		return false
	}
	return structShapedVariant(form.vd)
}

// structShapedVariant reports whether vd is struct-shaped: declared with
// fields in braces, or embedding a struct. Only such a variant has a brace
// form, `Shape.Rect{...}`, and a record call form, `Shape.Rect({...})`.
func structShapedVariant(vd *VariantDef) bool {
	if vd.Kind == VariantStruct {
		return true
	}
	_, isStruct := vd.Embedded.(*StructType)
	return vd.Kind == VariantEmbedded && isStruct
}

// notStructShapedLitError is the error at the brace literal n whose head,
// spelled label, names vd, a variant that is not struct-shaped. A variant
// that is a value takes no braces (noDataVariantError); one with a payload
// is built by its call form.
func notStructShapedLitError(n ast.Node, label string, vd *VariantDef) TypeError {
	if vd.Kind == VariantBare || vd.Kind == VariantEmbedded && embeddedZeroSized(vd) {
		return noDataVariantError(n, label, "braces")
	}
	return errAt(n, fmt.Sprintf("`%s` is a variant with a payload, not a struct, so a struct literal cannot build it", label)).
		WithHint(fmt.Sprintf("write `%s(...)`", label))
}

// openVariantEnum gives each of a generic enum's parameters that a variant
// construction left unsolved a fresh inference variable, as an ordinary
// variant's constructor call does: `Shape.UserId(3)` in `enum Shape<T>` is a
// `Shape<?1>` that fits a `Shape<Int>` parameter, not a `Shape<T>` that
// fits nothing.
func (c *checker) openVariantEnum(ty Type) Type {
	et, ok := ty.(*EnumType)
	if !ok || len(et.TypeParamDefs) == 0 {
		return ty
	}
	return instantiateUnboundCalleeParams(et, c.fnTypeParams, c)
}

// NoDataVariantCode tags the error for a variant with no payload written as
// a constructor is, with parentheses (`Shape.Dot()`) or braces
// (`Shape.Dot{}`) after it. Its one argument is the variant as written
// (`Shape.Dot`, `.Dot`).
const NoDataVariantCode = "variant-carries-no-data"

// noDataVariantError is the error at n for the bare variant label written
// with delims ("parentheses", "braces") after it. A bare variant is a
// value, so it takes no construction syntax (spec §4 *Construction and
// Typing*).
func noDataVariantError(n ast.Node, label, delims string) TypeError {
	return errAt(n, fmt.Sprintf("variant %s carries no data; write %s without %s", label, label, delims)).
		coded(NoDataVariantCode, label)
}

// variantLitLabel is how the head of a brace literal of et's variant name
// spells it: `Shape.Dot`, `.Dot`, or `Dot` when an owner selector imported
// it.
func variantLitLabel(head ast.TypeExpr, et *EnumType, name string) string {
	switch h := head.(type) {
	case *ast.DotVariantType:
		return "." + name
	case *ast.SimpleType:
		return name
	case *ast.QualifiedType:
		return h.Module + "." + name
	}
	return et.Name + "." + name
}

// bareVariantCallee reports how a call spells its callee when that callee is
// a variant with no payload (`Shape.Circle(0)`, `.Circle(0)`, `None(1)`,
// `Shape.Dot()`). Such a variant is a value, not a constructor, so any call
// of it is an error.
func (c *checker) bareVariantCallee(callee ast.Node, fnTy Type) (string, bool) {
	et, ok := fnTy.(*EnumType)
	if !ok {
		return "", false
	}
	var name, label string
	switch fn := callee.(type) {
	case *ast.FieldAccess:
		if fn.Field == nil || !c.isVariantQualifier(fn, et) {
			return "", false
		}
		name, label = fn.Field.Name, et.Name+"."+fn.Field.Name
	case *ast.DotVariant:
		if fn.ResolvedEnum == "" {
			return "", false
		}
		name, label = fn.Name, "."+fn.Name
	case *ast.Ident:
		if !calleeIsVariantConstructor(c, fn) {
			return "", false
		}
		name, label = fn.Name, fn.Name
	case *ast.TypeIdent:
		if !calleeIsVariantConstructor(c, fn) {
			return "", false
		}
		name, label = fn.Name, fn.Name
	default:
		return "", false
	}
	vd := variantDefNamed(et, name)
	if vd == nil || vd.Kind != VariantBare {
		return "", false
	}
	return label, true
}

// checkArgs walks call arguments so nested expressions are still checked
// when the call itself is rejected.
func (c *checker) checkArgs(args []ast.Node) {
	for _, arg := range args {
		c.checkNode(arg)
	}
}

// checkStructShapedVariantCall is the record call form `Enum.V({...})` of a
// struct-shaped variant, inline or embedded. A literal argument is checked
// exactly as `Enum.V{...}` is; an argument whose type is an anonymous record is
// checked by its field types, as a struct's call form checks one.
func (c *checker) checkStructShapedVariantCall(n *ast.Call, form variantCtor) Type {
	if len(n.Args) != 1 || isNamedArg(n.Args[0]) {
		c.checkArgs(n.Args)
		c.addError(form.line, form.col, fmt.Sprintf(
			"%s is a struct-shaped variant and has no positional form; construct it with %s{...} or %s({...})",
			form.label, form.label, form.label))
		return form.et
	}
	return c.structShapedVariantArg(n.Args[0], form)
}

// structShapedVariantArg checks arg, the one argument of the record call
// form of the struct-shaped variant form: the argument of the prefix call,
// and for a variant that embeds a validated struct the value piped into the
// stage (checkPipedVariantCtor). It checks arg itself, so its caller has
// not.
func (c *checker) structShapedVariantArg(arg ast.Node, form variantCtor) Type {
	if lit, ok := anonStructLitArg(arg); ok {
		ty := c.checkStructVariantLit(lit, form.et, form.vd.Name, form.line, form.col)
		// The literal is the variant's payload, as the pattern `.V(r)`
		// binds it: the embedded struct, or the record of an inline
		// variant's fields at the enum's instance.
		if st, ok := form.vd.Embedded.(*StructType); ok {
			c.fa.recordExprType(arg, st)
		} else if et, ok := resolveTypeVar(ty).(*EnumType); ok {
			c.fa.recordExprType(arg, variantFieldsRecord(form.vd, enumTypeArgSubs(et)))
		}
		return ty
	}
	return c.checkVariantRecordArg(arg, c.checkNode(arg), form)
}

// checkVariantRecordArg checks a NON-LITERAL argument to a struct-shaped
// variant's call form, given its type: the piped value of `rec |> Shape.V()`
// or the argument of `Shape.V(rec)`.
func (c *checker) checkVariantRecordArg(at ast.Node, argTy Type, form variantCtor) Type {
	if argTy == nil {
		// The argument has an error of its own, and no type to say anything
		// more about.
		return form.et
	}
	line, _ := startOf(at)
	if st, ok := form.vd.Embedded.(*StructType); ok && sameNominal(resolveTypeVar(argTy), st) {
		// On the argument's extent, as the embedded spelling of a type
		// with a rule says it of a value already built (callFormNotNeeded).
		c.addErrorAt(at, alreadyBuiltMessage(form.label, form.et, st.Name,
			form.label+"{...} or "+form.label+"({...})"))
		return form.et
	}
	anon, ok := resolveTypeVar(argTy).(*AnonStructType)
	if !ok {
		c.addErrorAt(at, fmt.Sprintf(
			"%s expects an anonymous struct literal {...} matching its fields, got %s",
			form.label, formatTypeForError(argTy)))
		return form.et
	}
	if st, ok := form.vd.Embedded.(*StructType); ok {
		c.checkAnonStructTypeAgainstStruct(at, anon, st)
		if st.Rule != "" && !IsSynthesizedLine(line) {
			// The embedded spelling of a validated struct's call form
			// builds the struct, whose rule is checked on a literal only,
			// as its own call form's is (checkStructCallForm).
			c.report(validatedStructNeedsLiteral(at, st, form.label))
		}
		return form.et
	}
	// An inline struct variant's fields are checked as a struct of the same
	// shape; the enum's parameters stand in for the struct's.
	shape := &StructType{
		Origin:        form.et.Origin,
		Name:          form.label,
		Fields:        form.vd.Fields,
		TypeParams:    form.et.TypeParams,
		TypeParamDefs: form.et.TypeParamDefs,
		TypeArgs:      form.et.TypeArgs,
	}
	if view := structInstanceView(shape); view != nil && form.written {
		// The type arguments named the instance: its fields are checked
		// as written there.
		c.checkAnonStructTypeAgainstStruct(at, anon, view)
		return form.et
	}
	solved, ok := c.checkAnonStructTypeAgainstStruct(at, anon, shape).(*StructType)
	if !ok || solved == shape || len(solved.TypeArgs) == 0 {
		return form.et
	}
	return &EnumType{
		Origin:           form.et.Origin,
		Name:             form.et.Name,
		Variants:         form.et.Variants,
		TypeParams:       form.et.TypeParams,
		TypeParamDefs:    form.et.TypeParamDefs,
		TypeArgs:         solved.TypeArgs,
		Opaque:           form.et.Opaque,
		OwningSourceFile: form.et.OwningSourceFile,
	}
}

// checkDistinctEmbedArgs checks `Enum.D(args)` for an embedded wrapping
// distinct D exactly as `D(args)` is checked, except that an argument that is
// already a D is named for what it is. The one argument of a D with a rule
// in its chain is checked as its call form's is (callFormArg).
func (c *checker) checkDistinctEmbedArgs(n *ast.Call, form variantCtor, dt *DistinctType) {
	checked := c.embedChecksRule(dt)
	if tup, ok := resolveTypeVar(subtypeBaseOf(dt)).(*TupleType); ok && len(tup.Elems) >= 2 && !(len(n.Args) == 1 && checked) {
		c.checkTupleDistinctArgs(n, dt, tup)
		return
	}
	if len(n.Args) != 1 || isNamedArg(n.Args[0]) {
		c.checkArgs(n.Args)
		inner := formatTypeForError(dt.Inner)
		c.addError(form.line, form.col, fmt.Sprintf(
			"%s builds %s %s, which wraps %s, so %s(...) takes one argument, %s %s; got %d",
			form.label, ArticleFor(dt.Name), dt.Name, inner, form.label, ArticleFor(inner), inner, len(n.Args)))
		return
	}
	if checked {
		c.callFormArg(n.Args[0], dt, callSpelling{label: form.label, call: "(...)", enum: form.et})
		return
	}
	c.checkDistinctEmbedArg(n.Args[0], c.checkNodeExpecting(n.Args[0], dt.Inner), form, dt)
}

// embedChecksRule reports whether the embedded spelling `Enum.D(...)`
// checks its argument as D's call form does: D has a rule in its chain
// (checkedDistinctOf) and this file may build it. Outside an opaque D's
// file the construction is refused where the variant's name is resolved
// (refuseOpaqueVariant), and the argument keeps the check against the
// inner type, which adds no second error about a value that is refused
// anyway.
func (c *checker) embedChecksRule(dt *DistinctType) bool {
	if checkedDistinctOf(dt) == nil {
		return false
	}
	name, _ := c.opaqueOutside(dt)
	return name == ""
}

// checkDistinctEmbedArg checks one argument, already typed, against an
// embedded wrapping distinct's inner type.
func (c *checker) checkDistinctEmbedArg(at ast.Node, argTy Type, form variantCtor, dt *DistinctType) {
	if argTy == nil {
		return
	}
	if sameNominal(resolveTypeVar(argTy), dt) {
		c.addErrorAt(at, alreadyBuiltMessage(form.label, form.et, dt.Name,
			fmt.Sprintf("%s(<%s>)", form.label, dt.Inner)))
		return
	}
	c.checkDistinctInner(at, argTy, form.label, dt)
}

// embeddedRuleCallForm is the distinct type whose call form the variant
// spells when that call form checks its own argument as the type's does
// (embedChecksRule), or nil.
func (c *checker) embeddedRuleCallForm(form variantCtor) *DistinctType {
	dt, ok := form.vd.Embedded.(*DistinctType)
	if !ok || form.vd.Kind != VariantEmbedded || !c.embedChecksRule(dt) {
		return nil
	}
	return dt
}

// variantChecksArg reports whether the variant spells a call form that
// checks its own argument: that of a type with a rule in its chain
// (embeddedRuleCallForm) or of a validated struct. The pipe leaves the head
// of such a stage unchecked (stageChecksHead).
func (c *checker) variantChecksArg(form variantCtor) bool {
	if c.embeddedRuleCallForm(form) != nil {
		return true
	}
	st, ok := form.vd.Embedded.(*StructType)
	return ok && form.vd.Kind == VariantEmbedded && st.Rule != ""
}

// checkPipedVariantCtor checks `value |> Enum.V()`: the piped value is the
// construction's one argument, of type pipedTy. Where the variant spells
// a call form that checks its own argument (variantChecksArg) the pipe left
// the value unchecked, as it does for the type's own name
// (checkPipedDistinctCtor, checkPipedStructCallForm), and a path that does
// not reach the argument's check checks the value as itself.
func (c *checker) checkPipedVariantCtor(call *ast.Call, piped ast.Node, pipedTy Type, form variantCtor) Type {
	c.recordPositional(call, true)
	unchecked := c.variantChecksArg(form)
	form, failed := c.variantCtorInstance(call, form)
	if failed {
		if unchecked {
			c.checkNode(piped)
		}
		c.checkArgs(call.Args)
		return nil
	}
	vd := form.vd
	if vd.Kind == VariantEmbedded && embeddedZeroSized(vd) {
		if unchecked {
			c.checkNode(piped)
		}
		c.checkArgs(call.Args)
		c.addError(form.line, form.col, zeroSizedCallMessage(form))
		return form.et
	}
	if len(call.Args) != 0 {
		if unchecked {
			c.checkNode(piped)
		}
		c.checkArgs(call.Args)
		c.addError(form.line, form.col, fmt.Sprintf(
			"%s takes the piped value as its only argument, got %d more", form.label, len(call.Args)))
		return form.et
	}
	if ruled := c.embeddedRuleCallForm(form); ruled != nil {
		c.callFormArg(piped, ruled, callSpelling{label: form.label, call: "()", enum: form.et})
		return form.et
	}
	if unchecked {
		// An embedded validated struct: the piped record is the argument
		// `Enum.V({...})` takes.
		return c.structShapedVariantArg(piped, form)
	}
	if dt, ok := vd.Embedded.(*DistinctType); ok && vd.Kind == VariantEmbedded {
		c.checkDistinctEmbedArg(piped, pipedTy, form, dt)
		return form.et
	}
	return c.checkVariantRecordArg(piped, pipedTy, form)
}

// checkCallee checks a call's callee. A struct-shaped variant is allowed there
// and nowhere else; see rejectVariantValue.
func (c *checker) checkCallee(callee ast.Node) Type {
	prev := c.calleeNode
	c.calleeNode = callee
	defer func() { c.calleeNode = prev }()
	return c.checkNode(callee)
}

// rejectVariantValue rejects a variant that is no function, named anywhere
// but a call's callee. A struct-shaped variant, inline or embedded, is
// none: `f = Shape.Rect`, `Iter.map(recs, Shape.Rect)`. A struct has no
// function value — `Circle` is not one — so neither does a variant shaped
// like one. Its record call form `Shape.Rect({...})` is a construction
// syntax, not a call of a function the variant names. An embedded distinct
// with a rule in its chain is none either, as the type's own name is none
// (refuseCheckedEmbedFunction): `Iter.map(ns, Amount.Percent)` would build
// a Percent from any Int. A positional variant (`Shape.Dot`) and any other
// embedded distinct (`Shape.Id`) are functions of their payload and stay
// first-class.
func (c *checker) rejectVariantValue(node ast.Node, ty Type) Type {
	if ty == nil || node == c.calleeNode {
		return ty
	}
	if _, isFunc := ty.(*FuncType); !isFunc {
		return ty
	}
	form, ok := c.variantCtorCallee(node, ty)
	if !ok {
		return ty
	}
	switch form.vd.Kind {
	case VariantStruct:
	case VariantEmbedded:
		if _, isStruct := form.vd.Embedded.(*StructType); !isStruct {
			// Reported or not, the name keeps its function type, so that
			// the position it stands in draws no second error.
			c.refuseCheckedEmbedFunction(form)
			return ty
		}
	default:
		return ty
	}
	c.addError(form.line, form.col, fmt.Sprintf(
		"%s is a struct-shaped variant and is not a function value; build it with %s{...} or %s({...}), inside a lambda where a function is needed",
		form.label, form.label, form.label))
	// Untyped, so a later call of the rejected value does not add a second
	// error about the arguments it was given.
	return nil
}

// refuseCheckedEmbedFunction reports form, the embedded spelling of the
// call form of a distinct type with a rule in its chain, made a function:
// named as a value (`Amount.Percent`) or called with an open `&N`
// (`&Amount.Percent(&1)`). The call form takes a literal or a value already
// checked, and as a function it would build the type from any value, so it
// is the error the type's own name draws there (checkedCtorFunctionError).
// It answers false, and reports nothing, for any other variant, and outside
// an opaque type's file, where naming the variant is refused already.
func (c *checker) refuseCheckedEmbedFunction(form variantCtor) bool {
	dt, ok := form.vd.Embedded.(*DistinctType)
	if !ok || form.vd.Kind != VariantEmbedded || !c.embedChecksRule(dt) {
		return false
	}
	c.report(checkedCtorFunctionError(form.line, form.col, form.label, dt))
	return true
}

func zeroSizedCallMessage(form variantCtor) string {
	return fmt.Sprintf("%s is a zero-sized variant and takes no arguments; write %s", form.label, form.label)
}

func alreadyBuiltMessage(label string, et *EnumType, typeName, forms string) string {
	a := ArticleFor(typeName)
	return fmt.Sprintf(
		"%s constructs %s %s with %s; this argument is already %s %s — use it where %s %s is expected and it widens",
		label, a, typeName, forms, a, typeName, ArticleFor(et.Name), et.Name)
}

// anonStructLitArg is a call-form argument as an anonymous struct literal
// when it is one. A `{}` is a block: an anonymous struct has at least one
// field.
func anonStructLitArg(arg ast.Node) (*ast.StructLit, bool) {
	switch a := arg.(type) {
	case *ast.StructLit:
		if a.TypeName == nil && a.Spread == nil {
			return a, true
		}
	}
	return nil, false
}

func isNamedArg(n ast.Node) bool {
	_, ok := n.(*ast.NamedArg)
	return ok
}

// sameNominal reports whether t is the nominal struct or distinct want.
func sameNominal(t, want Type) bool {
	switch w := want.(type) {
	case *StructType:
		s, ok := t.(*StructType)
		return ok && s.Name == w.Name && (s.Origin == "" || w.Origin == "" || s.Origin == w.Origin)
	case *DistinctType:
		d, ok := t.(*DistinctType)
		return ok && d.Name == w.Name && (d.Origin == "" || w.Origin == "" || d.Origin == w.Origin)
	}
	return false
}

// Positional construction takes no names. A positional variant's payload
// (`Some(1)`, `Shape.Sq(2)`), a distinct type's wrapped value (`Id(5)`), and
// a struct's record call form (`Point({x: 1})`) have no parameter a name
// could name, so a named argument there is an error at the name. Without it
// the name is dropped: `Some(l: 1)` checks as `Some(1)` against an expected
// type, and the IR builder declines the call.

const (
	variantPayloadNameHint = "a variant's payload is positional and has no name; pass it by position"
	distinctValueNameHint  = "a distinct type's constructor takes the value it wraps by position; pass it without a name"
	structCallFormNameHint = "a struct's call form takes one record with the fields in it; write %s({...}) or %s{...}"
)

// reportNamedCtorArgs reports each named argument of a positional
// construction at its name, with hint, checks every argument's value so
// nested expressions are still checked, and reports whether any was named.
// It reports nothing, and checks nothing, when no argument is named.
func (c *checker) reportNamedCtorArgs(args []ast.Node, hint string) bool {
	named := false
	for _, a := range args {
		if na, ok := a.(*ast.NamedArg); ok {
			c.report(TypeError{Line: na.Line, Col: na.Col, Message: "no parameter named '" + na.Name + "'"}.WithHint(hint))
			named = true
		}
	}
	if !named {
		return false
	}
	for _, a := range args {
		c.checkNode(argValue(a))
	}
	return true
}

// argValue is the value a call argument passes: a named argument's value,
// or the argument itself.
func argValue(a ast.Node) ast.Node {
	if na, ok := a.(*ast.NamedArg); ok {
		return na.Value
	}
	return a
}

// calleeIsPositionalVariant reports whether a call's callee names a variant
// whose constructor is a function of its positional payload: `Some`,
// `Shape.Sq`, `.Sq`, or an imported or aliased one. Struct-shaped, embedded
// and bare variants are claimed earlier (variantCtorCallee,
// bareVariantCallee).
func (c *checker) calleeIsPositionalVariant(callee ast.Node, fnTy Type) bool {
	if _, ok := fnTy.(*FuncType); !ok {
		return false
	}
	if dv, ok := callee.(*ast.DotVariant); ok {
		return dv.ResolvedEnum != ""
	}
	return calleeIsVariantConstructor(c, callee)
}

// rejectNamedVariantArgs reports the named arguments of a call to a
// positional variant. The call is then untyped: the rejected call says
// nothing about the enum's type arguments, and an untyped call adds no
// second error (`x = Some(l: 1)` is not also "not locally determined").
// ok is false when the callee is not a positional variant or no argument is
// named.
func (c *checker) rejectNamedVariantArgs(n *ast.Call, fnTy Type) (Type, bool) {
	if !c.calleeIsPositionalVariant(n.Func, fnTy) || !c.reportNamedCtorArgs(n.Args, variantPayloadNameHint) {
		return nil, false
	}
	return nil, true
}
