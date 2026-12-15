package analysis

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
)

// A generic function NAMED as a value: `Iter.each(io.print)`,
// `Iter.map(xs, ident)`, `f: (Int) -> Int = ident`.
//
// A call instantiates a generic function from its arguments. A reference has
// no arguments, so it is instantiated from the function type the position
// expects instead: the function's own type parameters are solved by unifying
// its signature against that type, its interface bounds are checked at the
// solved types, and the instantiated signature is recorded on the reference
// (attachCallType) as a call's is, which is what the IR builder reads to pick
// the instance.
//
// When the expected type leaves a type parameter unsolved, or there is no
// expected type at all (`f = ident`), the reference is rejected and asks for
// an annotation. Nothing else could pick the instance.
//
// A variant of a generic enum named as a value (`Iter.map(xs, Some)`,
// `Result.map_err(r, Err)`) is a generic constructor and is instantiated the
// same way: `Some` is `(T) -> Option<T>`, and the position solves T.
//
// An interface function named as a value (`Iter.map(xs, Display.to_string)`)
// is instantiated the same way: its `self` is a type parameter of its own, so
// the expected type solves it, and the instantiated signature names the
// receiver type whose impl the value calls. With nothing to solve `self`
// from (`f = Display.to_string`), it is rejected as a generic function is.

// genericFuncRef reports whether node, in value position, names a function
// with type parameters of its own, and returns its signature and those
// parameters. A type parameter of the enclosing declaration is an answer, not
// a hole, so a generic body naming itself is not generic here. An interface
// function (`Display.to_string`) has its `self` as such a type parameter.
func (c *checker) genericFuncRef(node ast.Node, ty Type) (*FuncType, []*TypeParam_, string, bool) {
	ft, isFunc := ty.(*FuncType)
	if !isFunc || node == c.calleeNode || c.fa == nil {
		return nil, nil, "", false
	}
	var pos Pos
	name, qualified := "", ""
	switch n := node.(type) {
	case *ast.Ident:
		pos, name = Pos{Line: n.Line, Col: n.Col}, n.Name
	case *ast.TypeIdent:
		pos, name = Pos{Line: n.Line, Col: n.Col}, n.Name
	case *ast.FieldAccess:
		if n.Field == nil {
			return nil, nil, "", false
		}
		pos, name = Pos{Line: n.Field.Line, Col: n.Field.Col}, n.Field.Name
		switch owner := n.Object.(type) {
		case *ast.TypeIdent:
			qualified = owner.Name + "." + n.Field.Name
		case *ast.FieldAccess:
			// `display.Display.to_string`: an interface named through its
			// module.
			if module, isIdent := ast.QualifierIdent(owner.Object); isIdent && owner.Field != nil {
				qualified = module.Name + "." + owner.Field.Name + "." + n.Field.Name
			}
		}
	default:
		return nil, nil, "", false
	}
	sym := c.fa.References[pos]
	if sym == nil {
		return nil, nil, "", false
	}
	for sym.Resolved != nil {
		sym = sym.Resolved
	}
	iface := qualified != "" && sym.Kind == SymbolInterfaceMethod
	if sym.Kind != SymbolFunction && sym.Kind != SymbolEnumVariant && !iface {
		return nil, nil, "", false
	}
	if iface || (sym.Kind == SymbolEnumVariant && qualified != "") {
		// The message names it as written: `to_string` alone names nothing.
		name = qualified
	}
	var own []*TypeParam_
	for _, tp := range collectOrderedTypeParams(ft) {
		if c.fnTypeParams[tp.Name_] != tp {
			own = append(own, tp)
		}
	}
	for _, wb := range ft.WhereBounds {
		if wb.Param != nil && c.fnTypeParams[wb.Param.Name_] != wb.Param && !containsParam(own, wb.Param) {
			own = append(own, wb.Param)
		}
	}
	if len(own) == 0 {
		return nil, nil, "", false
	}
	return ft, own, name, true
}

func containsParam(ps []*TypeParam_, p *TypeParam_) bool {
	for _, q := range ps {
		if q == p {
			return true
		}
	}
	return false
}

// UninstantiatedFuncRefCode tags the error for a generic function, a
// generic constructor or an interface function named as a value where
// nothing solves one of its type parameters (`f = Shape.area`).
const UninstantiatedFuncRefCode = "uninstantiated-function-value"

// rejectUninstantiatedFuncRef reports a generic function named in a position
// with no expected function type to instantiate it against.
func (c *checker) rejectUninstantiatedFuncRef(node ast.Node, ty Type) Type {
	_, own, name, ok := c.genericFuncRef(node, ty)
	if !ok {
		return ty
	}
	c.reportUninstantiatedFuncRef(node, name, own)
	return nil
}

// reportUninstantiatedFuncRef reports node, the function name named as a
// value, whose type parameters unsolved nothing solves.
func (c *checker) reportUninstantiatedFuncRef(node ast.Node, name string, unsolved []*TypeParam_) {
	line, col := nodeLineCol(node)
	c.report(TypeError{Line: line, Col: col, Message: uninstantiatedRefMessage(name, unsolved), Code: UninstantiatedFuncRefCode})
}

// uninstantiatedRefMessage says a generic function or constructor used as a
// value has a type parameter nothing solves. A name that starts upper-case
// is a variant (`Some`, `Result.Ok`): the message calls it a constructor.
func uninstantiatedRefMessage(name string, own []*TypeParam_) string {
	names := make([]string, len(own))
	for i, tp := range own {
		names[i] = tp.Name_
	}
	last := name[strings.LastIndexByte(name, '.')+1:]
	if last != "" && last[0] >= 'A' && last[0] <= 'Z' {
		return fmt.Sprintf(
			"cannot infer type parameter %s of generic constructor '%s' used as a value: "+
				"nothing here gives it a function type; annotate the binding its results flow into "+
				"(`xs: List<Option<Int>> = Iter.map(ns, Some) |> Iter.to_list()`) or the function (`f: (Int) -> Option<Int> = Some`)",
			strings.Join(names, ", "), name)
	}
	return fmt.Sprintf(
		"cannot infer type parameter %s of generic function '%s' used as a value: "+
			"nothing here gives it a function type; annotate one (`f: (Int) -> Int = %s`) or pass it where a function type is expected",
		strings.Join(names, ", "), name, name)
}

// instantiateFuncRef instantiates a generic function reference against the
// function type the position expects. Anything else is returned unchanged.
func (c *checker) instantiateFuncRef(node ast.Node, ty, expected Type) Type {
	ft, own, name, ok := c.genericFuncRef(node, ty)
	if !ok {
		return ty
	}
	line, col := nodeLineCol(node)
	want, isFunc := resolveTypeVar(expected).(*FuncType)
	if !isFunc {
		c.reportUninstantiatedFuncRef(node, name, own)
		return nil
	}
	// The expected type may still hold the enclosing call's own unsolved
	// parameters (`Iter.map`'s result `B`). They are holes here, not types, so
	// they become fresh inference variables before the unify; the enclosing
	// call solves them from the instance this returns.
	want = instantiateUnboundCalleeParams(want, c.fnTypeParams, c).(*FuncType)
	subs := map[*TypeParam_]Type{}
	unifyErr := c.unifyInto(want, ft, subs)
	if unifyErr == nil {
		c.solveInterfaceArgs(c.calleeInterface(node), subs)
	}
	var unsolved []*TypeParam_
	for _, tp := range own {
		got, bound := subs[tp]
		if !bound || containsTypeVar(got) || c.containsForeignTypeParam(got) {
			unsolved = append(unsolved, tp)
		}
	}
	if len(unsolved) > 0 {
		if unifyErr == nil {
			c.reportUninstantiatedFuncRef(node, name, unsolved)
			return nil
		}
		// A shape the expected type cannot take: the enclosing check reports
		// the mismatch against the signature as written.
		return ty
	}
	for _, tp := range own {
		subs[tp] = resolveTypeVar(subs[tp])
	}
	// The reference is called with values of the expected parameters, so a
	// parameter they solve to a subtype under a bound of an interface
	// that makes a value is solved to its base, as a call's arguments solve
	// it (widenPastMadeSelf): `Iter.map(xss, Iter.sum)` with xss a
	// `List<List<NonNegativeInt>>` sums Ints, as `Iter.sum(xs)` does.
	values := make([][2]Type, 0, len(ft.Params))
	for i, p := range ft.Params {
		if i < len(want.Params) {
			values = append(values, [2]Type{p, want.Params[i]})
		}
	}
	subs = c.widenPastMadeSelf(ft, subs, nil, c.calleeInterface(node), values)
	for _, tp := range own {
		concrete := subs[tp]
		for _, bound := range tp.Bounds {
			if !typeImplementsInterface(c, concrete, bound, c.site(line, col, RecordingKindGenericBoundCheck)) {
				c.boundError(line, col, concrete, bound, tp.Name_)
				continue
			}
			c.recordBoundConformance(concrete, bound.Name, bound.Origin, c.site(line, col, RecordingKindGenericBoundCheck))
		}
	}
	c.recordWhereBoundDemands(ft, subs, line, col, col)
	params := make([]Type, len(ft.Params))
	for i, p := range ft.Params {
		params[i] = Substitute(p, subs)
	}
	if len(params) == 1 && c.fa.stdFuncNamed(node) == StdTestingCheck {
		// std/testing's check judges its subject as `assert` does, which
		// its signature's `T` does not say: named as a value at a subject
		// `assert` cannot take, it is refused as its call is.
		if _, ok := c.assertionSuccessType(params[0], false, line, col); !ok {
			c.report(errAt(node, testingCheckSubjectError(params[0])).
				WithHint("pass a function that checks a Bool, as in `fn n -> testing.check(n > 0)`"))
		}
	}
	inst := &FuncType{Params: params, Return: Substitute(ft.Return, subs), DefaultCount: ft.DefaultCount}
	c.attachCallTypeArgs(node, inst, subs)
	return inst
}
