package analysis

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// Construction of a distinct type through its call form: `Id(5)` for
// `type Id Int`, piped `5 |> Id()`, and the embedded spelling `Shape.Id(5)`
// (variant_construction.go). The one argument is the value the distinct
// wraps, so it is checked against the inner type. A zero-sized type
// (`type Expired`) has no call form: it is its own value, written bare.
//
// A type over a tuple also takes the tuple's elements, `Pair(1, "x")`
// (checkTupleDistinctArgs), and one with no rule in its chain is checked
// there whatever it is given. The one argument of a subtype, or of a type
// with a rule in its chain, is checked here, over a tuple as over anything
// else, so its rule is. A call form with an open argument, the body of
// the capture `&Id(&1)`, is the constructor made a function
// (distinctCtorOfCall), and the path every partial call takes types it.

// distinctCtorLabel is how a diagnostic spells the constructor: the callee as
// written (`Id`, `ids.Id`).
func distinctCtorLabel(callee ast.Node, dt *DistinctType) string {
	switch fn := callee.(type) {
	case *ast.TypeIdent:
		return fn.Name
	case *ast.FieldAccess:
		if fn.Field != nil {
			switch obj := fn.Object.(type) {
			case *ast.Ident:
				return obj.Name + "." + fn.Field.Name
			case *ast.TypeIdent:
				return obj.Name + "." + fn.Field.Name
			}
			return fn.Field.Name
		}
	}
	return dt.Name
}

// distinctCtorOfCall is the function the call form n of dt is when one of
// its arguments is open, the body of the capture `&Id(&1)`: the
// constructor the type's name alone is (distinctCtorValue), `(Int) -> Id`,
// and for a type over a tuple written from its elements, `&Pair(&1, 0)`,
// a function of the elements. It is recorded on the callee's reference
// (attachCallType), where the IR builder reads a partial call's
// parameters. ok is false for a subtype and a type with a rule in its
// chain, whose call form takes a literal and is no function: the error is
// the one the type's name as a function value draws
// (checkedCtorFunctionError). Outside an opaque type's file the call form is
// refused where it is checked (checkOpaqueConstructor), and the refusal
// ends the form's check (endRefused), so what is said or typed here goes
// with it.
func (c *checker) distinctCtorOfCall(n *ast.Call, dt *DistinctType) (*FuncType, bool) {
	if dt.Subtype || checkedDistinctOf(dt) != nil {
		line, col := startOf(n.Func)
		c.report(checkedCtorFunctionError(line, col, distinctCtorLabel(n.Func, dt), dt))
		return nil, false
	}
	dt = c.freshDistinct(dt, nil)
	params := []Type{distinctInnerOf(dt)}
	if tup, ok := resolveTypeVar(subtypeBaseOf(dt)).(*TupleType); ok && len(tup.Elems) >= 2 && len(n.Args) == len(tup.Elems) {
		params = tup.Elems
	}
	ft := &FuncType{Params: params, Return: dt}
	c.attachCallType(n.Func, ft)
	return ft, true
}

// checkDistinctCtorCall checks `D(args)` for a distinct D called by its type
// name. The caller routes a type over a tuple to checkTupleDistinctArgs,
// except the one argument of one with a rule in its chain.
func (c *checker) checkDistinctCtorCall(n *ast.Call, dt *DistinctType) Type {
	c.recordPositional(n, false)
	dt = c.freshDistinct(dt, nil)
	label := distinctCtorLabel(n.Func, dt)
	line, col := nodeLineCol(n.Func)
	if line == 0 {
		line, col = n.Line, 1
	}
	if dt.Inner == nil {
		// A type whose inner type has none takes what it is given: the
		// error at its declaration is the one error.
		c.checkArgs(n.Args)
		if !dt.InnerOfNoType {
			c.addError(line, col, zeroSizedTypeCallMessage(label))
		}
		return dt
	}
	if len(n.Args) != 1 || isNamedArg(n.Args[0]) {
		c.checkArgs(n.Args)
		is, over := declaredOver(dt, formatTypeForError(dt.Inner))
		c.addError(line, col, fmt.Sprintf(
			"%s %s %s, so %s(...) takes one argument, %s %s; got %d",
			label, is, over, label,
			ArticleFor(formatTypeForError(dt.Inner)), formatTypeForError(dt.Inner), len(n.Args)))
		return dt
	}
	if ruleCallForm(dt) {
		c.callFormArg(n.Args[0], dt, callSpelling{label: label, call: "(...)"})
		return dt
	}
	argTy := c.checkNodeExpecting(n.Args[0], distinctInnerOf(dt))
	c.checkDistinctInner(n.Args[0], argTy, label, dt)
	return dt
}

// freshDistinct is a generic distinct's declaration instantiated for a
// construction. Where expected, the type the construction is expected to
// have, is an instance of the declaration with every argument decided, it
// is that instance, as an unnamed literal there builds the type expected
// (seqKindExpected): `Short([1, 2])` where a `Short<PositiveInt>` is
// expected is one, its elements checked as PositiveInts. An argument is
// decided when it holds no inference variable and names no type parameter
// but the enclosing declaration's own (containsForeignTypeParam), which is
// one type inside that declaration's body: `s: Ids<T> = Ids[None]` in `fn
// f<T>` builds an `Ids<T>`. A callee's parameter is still to be solved, so
// an argument checked against `Ids<U>` solves `U`. Anywhere else,
// and for a nil expected, it is the declaration at a fresh type variable
// per type parameter, which the constructor's argument then solves:
// `Tagged(("n", 1))` is a `Tagged<Int>`. A non-generic or already
// instantiated one is itself.
func (c *checker) freshDistinct(dt *DistinctType, expected Type) *DistinctType {
	if len(dt.TypeParamDefs) == 0 || len(dt.TypeArgs) == len(dt.TypeParamDefs) {
		return dt
	}
	if want, ok := resolveTypeVar(expected).(*DistinctType); ok && sameNominalIdentity(want.Origin, want.Name, dt.Origin, dt.Name) &&
		len(want.TypeArgs) == len(want.TypeParamDefs) && !containsTypeVar(want) && !c.containsForeignTypeParam(want) {
		return want
	}
	args := make([]Type, len(dt.TypeParamDefs))
	for i := range args {
		args[i] = c.freshTypeVar()
	}
	return &DistinctType{
		Origin:           dt.Origin,
		Name:             dt.Name,
		Inner:            dt.Inner,
		InnerOfNoType:    dt.InnerOfNoType,
		WrittenAsParts:   dt.WrittenAsParts,
		Rule:             dt.Rule,
		MoreParents:      dt.MoreParents,
		Subtype:          dt.Subtype,
		Opaque:           dt.Opaque,
		OwningSourceFile: dt.OwningSourceFile,
		TypeParams:       dt.TypeParams,
		TypeParamDefs:    dt.TypeParamDefs,
		TypeArgs:         args,
	}
}

// checkPipedDistinctCtor checks `value |> D()`: the piped value is the
// construction's one argument, of type pipedTy. For a D whose call form
// checks its own argument (ruleCallForm) the pipe left the value unchecked
// (stageChecksHead): callFormArg checks it as the prefix call's argument,
// and a path that does not reach that check checks the value as itself.
func (c *checker) checkPipedDistinctCtor(call *ast.Call, piped ast.Node, pipedTy Type, dt *DistinctType) Type {
	c.recordPositional(call, true)
	unchecked := ruleCallForm(dt)
	inst, failed := c.constructorInstance(call, dt)
	if failed {
		if unchecked {
			c.checkNode(piped)
		}
		c.checkArgs(call.Args)
		return nil
	}
	dt = c.freshDistinct(inst.(*DistinctType), nil)
	label := distinctCtorLabel(call.Func, dt)
	line, col := nodeLineCol(call.Func)
	if line == 0 {
		line, col = call.Line, 1
	}
	if dt.Inner == nil {
		c.checkArgs(call.Args)
		if !dt.InnerOfNoType {
			c.addError(line, col, zeroSizedTypeCallMessage(label))
		}
		return dt
	}
	c.checkOpaqueConstructor(call.Func, dt)
	// A tuple-distinct takes the piped tuple whole, as a variant over a
	// tuple does: `(1, 2) |> Pair()`. The flat form is a prefix call only.
	if len(call.Args) != 0 {
		if unchecked {
			c.checkNode(piped)
		}
		c.checkArgs(call.Args)
		c.addError(line, col, fmt.Sprintf(
			"%s takes the piped value as its only argument, got %d more", label, len(call.Args)))
		return dt
	}
	if unchecked {
		c.callFormArg(piped, dt, callSpelling{label: label, call: "()"})
		return dt
	}
	c.checkDistinctInner(piped, pipedTy, label, dt)
	return dt
}

// checkDistinctInner checks one already-typed argument against the type the
// distinct wraps. ctor is how the constructor was spelled (`Id`,
// `Shape.Id`), which the message names beside the distinct itself. The
// error stands on the argument's extent (callFormRefusal).
func (c *checker) checkDistinctInner(at ast.Node, argTy Type, ctor string, dt *DistinctType) {
	if argTy == nil {
		return
	}
	line, col := startOf(at)
	inner := distinctInnerOf(dt)
	if ContainsTypeParam(inner) || containsTypeVar(inner) {
		if err := c.unify(inner, argTy, map[*TypeParam_]Type{}); err != nil {
			c.addErrorAt(at, distinctArgMessage(ctor, dt, argTy))
		}
		return
	}
	if !c.argMatchesParam(argTy, inner, c.site(line, col, RecordingKindCallSite)) {
		c.addErrorAt(at, distinctArgMessage(ctor, dt, argTy))
	}
}

func distinctArgMessage(ctor string, dt *DistinctType, argTy Type) string {
	inner := formatTypeForError(distinctInnerOf(dt))
	if ctor == dt.Name {
		return fmt.Sprintf("%s wraps %s, so %s(...) takes %s %s; got %s",
			dt.Name, inner, ctor, ArticleFor(inner), inner, formatTypeForError(argTy))
	}
	return fmt.Sprintf("%s builds %s %s, which wraps %s, so %s(...) takes %s %s; got %s",
		ctor, ArticleFor(dt.Name), dt.Name, inner, ctor, ArticleFor(inner), inner, formatTypeForError(argTy))
}

// A `type` over a struct is written with the struct's braces as well as its
// call form: with `type Admin User`, `Admin{name: "Ada"}` is
// `Admin(User{name: "Ada"})`, the pattern `Admin{name:, ..}` is
// `Admin(User{name:, ..})`, and the update `{..admin, name: "x"}` is the
// update of the User inside, an Admin again. The struct is the one its
// literal is written as (literalShapeOf), through a type with a rule or over
// a subtype of the struct. A literal of such a type is checked against its
// rules as `Ids[1, 2]` is (checkCollectionSubtypeLit).

// DistinctStructOf is the struct whose braces write a value of dt, a
// `type` over a struct (literalShapeOf), or nil.
func DistinctStructOf(dt *DistinctType) *StructType {
	if dt == nil || dt.Subtype || dt.Inner == nil {
		return nil
	}
	st, _ := resolveTypeVar(literalShapeOf(dt)).(*StructType)
	return st
}

// checkDistinctStructLit checks `Admin{name: "Ada"}`, a brace literal headed
// by dt, whose literal is a struct's (literalShapeOf): a `type` over a
// struct, or a subtype of one, whose value is that type's. It is the
// struct's literal, its fields checked and the struct recorded as the one it
// builds (checkStructLitBuilding), and its value is dt's, as
// `Admin(User{name: "Ada"})` builds it. Its messages name dt. A literal of a
// type with a rule in its chain is checked against the rules
// (checkCollectionSubtypeLit). expected is the type the literal's position
// expects, nil for none.
func (c *checker) checkDistinctStructLit(n *ast.StructLit, dt *DistinctType, expected Type) Type {
	line, col := structLitHeadAt(n)
	t, ok := c.distinctTarget(n.TypeName.TypeString(), dt, line, col, expected)
	var want, canon *StructType
	if ok {
		want, _ = resolveTypeVar(t.inner).(*StructType)
		canon = canonicalStructForFieldAccess(c, want)
	}
	if canon == nil {
		for _, f := range n.Fields {
			c.checkNode(f.Value)
		}
		return nil
	}
	ty := c.checkStructLitBuilding(n, want, canon, dt.Name)
	if ty == nil {
		return nil
	}
	return c.checkCollectionSubtypeLit(n, c.distinctLiteralType(t.distinct, want, ty))
}

// refuseDistinctUpdate reports the update n of a value of dt, a `type`
// over a struct, when it names a field and dt is opaque outside its file,
// or has a rule in its chain, which an update would not check. It answers
// whether it did.
func (c *checker) refuseDistinctUpdate(n *ast.StructLit, dt *DistinctType) bool {
	if len(n.Fields) == 0 {
		return false
	}
	line, col := n.Fields[0].Line, n.Fields[0].Col
	if line == 0 {
		line, col = n.Line, n.Col
	}
	refused := false
	if name, home := c.opaqueOutside(dt); name != "" {
		c.addError(line, col, opaqueUpdateMessage(n.Fields[0].Name, name, home))
		refused = true
	} else if checkedDistinctOf(dt) != nil {
		c.report(TypeError{Line: line, Col: col, Message: fmt.Sprintf(
			"an update cannot build %s %s, which is built only through a check of its rule", ArticleFor(dt.Name), dt.Name)}.
			WithHint(fmt.Sprintf("check the updated value with `%s.option_from(...)`", dt.Name)))
		refused = true
	}
	if refused {
		for _, f := range n.Fields {
			c.checkNode(f.Value)
		}
	}
	return refused
}

func zeroSizedTypeCallMessage(label string) string {
	return fmt.Sprintf("%s is a zero-sized type and takes no arguments; write %s", label, label)
}
