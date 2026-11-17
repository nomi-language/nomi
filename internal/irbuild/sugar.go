package irbuild

import (
	"github.com/nomi-language/nomi/internal/ast"
)

// Parameter-shape sugar: default values, destructuring parameters, and the slot
// an argument actually fills.
//
// All three are places where one Nomi parameter is not one lowered parameter.
// They are together because they share one rule: a parameter list is resolved
// in the CALLEE's environment, and by SLOT rather than by position.
//
// # Where a default is evaluated, and why it is not the call site
//
// It reads like call-site sugar — Go has no default arguments, so something at
// the call has to supply the value — but Nomi does not evaluate it there. For
// each parameter the call left out, the default is evaluated in the callee's
// scope: a fresh environment off the FUNCTION'S OWN CLOSURE, after parameters
// 0..i-1 have been bound into it. Three consequences, and each one is
// observable:
//
//  1. A default may name an earlier PARAMETER. `fn f(a: Int, b: Int = a + 1)`
//     works, because `a` is already bound when `b`'s default runs, and so
//     does `c: Int = b * 10` after it.
//  2. A default may NOT name a caller local, and a default that names a
//     module-level binding sees the MODULE's, even where the caller shadows
//     that name. Emitting the expression in the caller's scope would resolve it
//     the other way round — which is the whole reason fillDefaults swaps the
//     scope stack instead of pushing onto it.
//  3. It is evaluated once per activation that omits it, and NOT at all when
//     the argument is supplied — so a default with a side effect fires exactly
//     as often as the call omits it. testdata/defaults.nomi prints from inside
//     a default and calls the function both ways, which is what distinguishes
//     this from a lowering that hoisted the default to a constant.
//
// That scope is also an assertion-trace boundary, so nothing a default computes
// reaches an enclosing assertion's report. Same seam as a lambda body.
//
// # Why no wrapper function per arity
//
// The obvious encoding is one function per callable arity, forwarding to the
// full one. It is correct and it is not needed: this builder already knows every
// call site, so the arity is a compile-time fact and the expansion can be
// inlined at the call with the callee's scope reconstructed. A wrapper would add
// a function and a call per arity for no semantic gain, and the interesting
// property — that an activation allocates nothing — is preserved either way,
// which BenchmarkDefaultedCall measures rather than assumes.
//
// # A destructuring parameter
//
// One value, several names. Go has no destructuring, so the value arrives in
// one anonymous Go parameter and each name the pattern introduces becomes an
// ordinary local read out of it. lambda.go already does this for a lambda; a
// `fn` parameter routes through the same destructure(). The pattern is
// IRREFUTABLE — the checker rejects a
// refutable one with a "use a `case` in the body" diagnostic — so there is no
// mismatch branch, and destructureEnum's single-variant guard is the enforceable
// half of that claim.

// paramKind is a parameter's kind, resolved without emitting a refusal.
//
// signature() runs before any body, for every declaration in the module
// including ones no call reaches, so it must not blame a position — funcDecl
// names the reason for the parameters it actually emits. The two must agree on
// WHICH parameters resolve, which is why this is the one implementation and
// patternParamKind is its reporting counterpart.
func (g *gen) paramKind(p ast.Param) kind {
	if p.TypeAnnotation != nil {
		return g.typeOf(p.TypeAnnotation)
	}
	if p.Destructure == nil {
		// No annotation and no pattern: a parameter written `limit = 10`
		// has the type the checker gave it from its default, on its
		// symbol (inferredParamKind); any other has none.
		if p.Default != nil {
			_, k := g.inferredParamKind(p)
			return k
		}
		return kindInvalid
	}
	// The self-typing rule: a pattern whose head NAMES a type is its own
	// annotation. See patternParamKind for the reporting version.
	var head ast.TypeExpr
	switch pat := ast.WithoutAs(p.Destructure).(type) {
	case *ast.StructPattern:
		head = pat.TypeName
	case *ast.EnumPattern:
		head = pat.Variant
	}
	if head == nil {
		return kindInvalid
	}
	if d := g.selfHeadDef(head); d != nil {
		return named(d)
	}
	owner, member, ok := g.patternHead(head)
	if !ok {
		return kindInvalid
	}
	name := owner
	if name == "" {
		name = member
	}
	if d, found := g.types[name]; found && d.lowerable {
		return named(d)
	}
	return kindInvalid
}

// --- call-site argument placement ------------------------------------------

// argExpr is the expression an argument contributes. For a named argument that
// is its VALUE; the name is placement, not a value.
func argExpr(a ast.Node) ast.Node {
	if na, ok := a.(*ast.NamedArg); ok {
		return na.Value
	}
	return a
}

// sigParamNames is the callee's parameter names positionally, or nil when the
// signature has no declaration behind it.
//
// A synthesized signature records parameter kinds only.
func sigParamNames(sig *fnSig) []string {
	if sig == nil || sig.decl == nil || len(sig.decl.Params) != len(sig.params) {
		return nil
	}
	names := make([]string, len(sig.decl.Params))
	for i, p := range sig.decl.Params {
		names[i] = p.Name
	}
	return names
}
