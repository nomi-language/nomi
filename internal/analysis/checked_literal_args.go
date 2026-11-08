package analysis

import (
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
)

// A checked literal's type may have type arguments its handler leaves open:
// `impl CheckedLiteral<String, Route<P>> for Route<P>`. Each literal gets
// fresh ones (freshHandlerSignature), which the type the literal's position
// expects solves; the compiler then hands the literal's `check_type` each
// argument's spelling (spec §18 *Checked literals*), so the text can be held
// to them.
//
// std/http's `Route<P>` is the one checked literal whose type follows from its
// text when nothing else gives it, as a Regex literal's captures do
// (regex_literal.go): a route with no expected type has a `String` field per
// wildcard, `Route<#{id: String}>`, and `Route<Unit>` with none.

// freshHandlerSignature is ft with each type parameter it mentions replaced
// by a fresh type variable, so two literals of one generic handler are typed
// apart. A signature with none is ft itself.
func (c *checker) freshHandlerSignature(ft *FuncType) *FuncType {
	params := map[*TypeParam_]bool{}
	collectTypeParamPtrs(ft, params)
	if len(params) == 0 {
		return ft
	}
	subs := make(map[*TypeParam_]Type, len(params))
	for p := range params {
		subs[p] = c.freshTypeVar()
	}
	fresh, ok := substituteWith(ft, subs, nil).(*FuncType)
	if !ok {
		return ft
	}
	return fresh
}

// checkedLiteralTypeArgs solves the type arguments of ret, a checked
// literal's type, that its handler left open: from the expected type when it
// is the same type, and for a Route from its wildcards.
func (c *checker) checkedLiteralTypeArgs(n *ast.TaggedString, ret Type) Type {
	dt, isDistinct := resolveTypeVar(ret).(*DistinctType)
	if !isDistinct || len(dt.TypeArgs) == 0 {
		return ret
	}
	if exp, ok := resolveTypeVar(c.expectedAt).(*DistinctType); ok && exp.Name == dt.Name && exp.Origin == dt.Origin && len(exp.TypeArgs) == len(dt.TypeArgs) {
		_ = c.unify(exp, dt, nil)
	}
	if dt.Origin == "std/http" && dt.Name == "Route" && len(dt.TypeArgs) == 1 {
		if tv, open := dt.TypeArgs[0].(*TypeVar); open && resolveTypeVar(tv) == Type(tv) {
			_ = c.unify(tv, routeParamsType(literalStatics(n)), nil)
		}
	}
	return ret
}

// literalStatics is a typed literal's static text, slots left out.
func literalStatics(n *ast.TaggedString) string {
	var b strings.Builder
	for _, p := range n.Parts {
		if t, ok := p.(ast.StringText); ok {
			b.WriteString(t.Value)
		}
	}
	return b.String()
}

// routeParamsType is the parameters type a route pattern with no expected
// type has: an anonymous struct with a String field per wildcard, `{id}` and
// `{rest...}` alike, or Unit when it has none.
func routeParamsType(pattern string) Type {
	var fields []FieldDef
	for _, name := range RouteWildcards(pattern) {
		fields = append(fields, FieldDef{Name: name, Type: TypeString})
	}
	if len(fields) == 0 {
		return TypeUnit
	}
	slices.SortFunc(fields, func(a, b FieldDef) int { return strings.Compare(a.Name, b.Name) })
	return &AnonStructType{Fields: fields}
}

// RouteWildcards is the names of a route pattern's wildcards, in order: each
// path segment `{name}` or `{name...}`; `{$}` names none.
func RouteWildcards(pattern string) []string {
	path := pattern
	if i := strings.IndexByte(path, '/'); i >= 0 {
		path = path[i:]
	} else {
		return nil
	}
	var names []string
	for _, seg := range strings.Split(path, "/") {
		if !strings.HasPrefix(seg, "{") || !strings.HasSuffix(seg, "}") {
			continue
		}
		name := strings.TrimSuffix(seg[1:len(seg)-1], "...")
		if name == "" || name == "$" {
			continue
		}
		names = append(names, name)
	}
	return names
}
