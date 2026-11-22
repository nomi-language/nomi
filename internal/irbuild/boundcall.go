package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// Calls through a type parameter's bound, in an abstract body.
//
// An abstract body (abstract.go) holds its type parameter as an existential
// over its bound, so a value of the type parameter is lowered as a value of
// the bound's interface is. What the checker records about a use of the
// type parameter's operations is per instance (analysis.OperatorPerInstance,
// a CalleeInterface record for `T`): each instance resolves it at its own
// types (calleeAt, operatorUseAt). An abstract body resolves it at the type
// its type parameter is held as, the bound's interface (abstractParamType,
// recordTypes), so one rule answers:
//
//   - where the checker answers the use at an interface value of the bound,
//     the use takes that answer's form, as it would over an interface value:
//     a call with one receiver is a dispatch on it (dispatchedCallPlan), and
//     a rendering is the erased one;
//   - where it answers nothing, because the function takes no value of the
//     type to select an implementation by (`T.from_sql(v)`, `T.make()`) or
//     takes two, the call is a call through the bound (ir.NewBoundCall):
//     the interface's function for some type, on dispatchedCallPlan's
//     route, since the record leaves the implementation to where it runs.
//
// The effect walk answers both by every implementation the program retains
// (vm's reach walk), so the rule chooses only the IR's form, never the
// answer. Nothing runs either: an abstract body is in a module marked
// abstract, which no machine runs and nothing encodes or links.
//
// A call through the bound names the interface's function by the symbol
// every implementation is recorded under (irIfaceMethodSym): the declaring
// unit's for a program's interface, the program's for a std interface it
// holds as a program interface (stdprogiface.go). The std interfaces
// stdiface.go's table holds (Display, Debug, Comparable) have no such
// symbol: each unit records its implementations under its own. A
// rendering reads Display and Debug bodies by type instead, so of those
// only Comparable's `compare`, and so `<`, has no form here, and an
// abstract body that orders values of its type parameter declines.

// boundParam reports whether ty, the type a per-instance record is for, is
// a type parameter of the abstract body being lowered: one the seam
// installed (g.dict) and no instance's frame binds, while the lowering
// builds abstract bodies.
func (g *gen) boundParam(ty analysis.Type) bool {
	p, ok := analysis.ResolveTypeVar(ty).(*analysis.TypeParam_)
	if !ok || g.dc == nil || !g.dc.abstract || g.dict.at(p.Name_) == nil {
		return false
	}
	_, bound := g.genericSubstKind(p.Name_)
	return !bound
}

// abstractParamType is the checker's type of the interface p, a type
// parameter of the abstract body being lowered (boundParam), is held as:
// its one bound, or the conjunction of its bounds. A per-instance record
// over p reads as the checker answers it at that type (recordTypes), as an
// instance's reads at its type argument.
func (g *gen) abstractParamType(p *analysis.TypeParam_) (analysis.Type, bool) {
	if !g.boundParam(p) || len(p.Bounds) == 0 {
		return nil, false
	}
	if len(p.Bounds) == 1 {
		return p.Bounds[0], true
	}
	return analysis.NewConjunction(p.Bounds), true
}

// boundCallPlan plans t, a call the checker records as an interface's
// function through a type parameter of the abstract body being lowered
// (boundParam), as a call through the bound: the function the record names,
// for some type, with t's operands as written. Nil for any other call, for
// one whose function takes one receiver, which is dispatched on it
// (dispatchedCallPlan, whose route this is), for one that leaves a
// defaulted parameter out, whose default the implementation that runs
// chooses, and for a function of an interface whose implementations no one
// symbol names (the file comment). It reads the call's own record, which
// names the type parameter, and not the record at the bound (calleeAt).
func (bl *irScalarBuilder) boundCallPlan(t *ast.Call, args irQualArgs) *irQualPlan {
	c := bl.g.calleeOf(t)
	if c.Kind != analysis.CalleeInterface || !args.ok || !bl.g.boundParam(c.For) {
		return nil
	}
	d := bl.g.ifaceOfQualifier(c.Owner)
	if d == nil && c.Owner.Kind == analysis.QualInterface && !c.Owner.Std.IsZero() {
		d = bl.g.stdProgIfaceAt(c.Owner.Std.Module, c.Owner.Std.Name)
	}
	m := bl.g.recordedMethod(d, c)
	if m == nil || erasedReceiverGap(m) == "" || bl.g.leavesDefaults(t, len(m.params)) {
		return nil
	}
	sym := bl.g.irIfaceMethodSym(d, m)
	result, recorded := bl.g.recordedKind(t)
	if sym == nil || !recorded || !irCallableValueKind(result) && result != kindUnit {
		return nil
	}
	return &irQualPlan{token: m, name: d.nomi + "." + m.name, result: result, bound: true, sym: sym}
}
