package irbuild

import (
	"fmt"
	"os"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// resolvedCallOf is the checker's record of call t (analysis.ResolvedCall),
// nil when t has none. A call the builder made carries its record
// (carryCall). A copy of a written call (a pipe stage with its head spliced
// in first, a call requalified through its module's alias) keeps the
// written call's position and arguments, and finds the record by them; a
// call at that position with other arguments is another call, and has
// none.
func (g *gen) resolvedCallOf(t *ast.Call) *analysis.ResolvedCall {
	fa := g.srcFA()
	if fa == nil || t == nil {
		return nil
	}
	if rec := g.carriedCalls[t]; rec != nil {
		return rec
	}
	if rec := fa.Calls[t]; rec != nil {
		return rec
	}
	if len(fa.Calls) == 0 {
		return nil
	}
	if g.resolvedCallsAt == nil || g.resolvedCallsFA != fa {
		g.resolvedCallsFA = fa
		g.resolvedCallsAt = make(map[analysis.Pos]*ast.Call, len(fa.Calls))
		for n := range fa.Calls {
			if c, ok := n.(*ast.Call); ok {
				g.resolvedCallsAt[analysis.Pos{Line: c.Line, Col: c.Col}] = c
			}
		}
	}
	written := g.resolvedCallsAt[analysis.Pos{Line: t.Line, Col: t.Col}]
	if written == nil {
		return nil
	}
	rec := fa.Calls[written]
	args := t.Args
	if rec.Piped && len(args) == len(written.Args)+1 {
		args = args[1:]
	}
	if !slices.Equal(args, written.Args) {
		return nil
	}
	return rec
}

// argPlan is the checker's placement of a call's written arguments, over
// the arguments the builder lowers: the call's own, or a pipe stage's with
// the head spliced in first.
type argPlan struct {
	// slots maps each argument's index to the parameter slot it fills. A
	// slot absent from it is one no argument fills, which fillCallDefaults
	// completes.
	slots []int
	// order is the arguments' indices in the order they are evaluated.
	order []int
}

// callPlan is where each of t's arguments goes and the order they are
// evaluated in, read from the checker's record of t
// (analysis.ResolvedCall): the builder decides neither. params is how many
// parameters the callee the builder is lowering t against has; ok is false
// when the record places an argument past them, so that is not the callee
// the checker placed the arguments for, which a route that tries one
// callee after another finds this way. A callee with parameters after the
// record's (a partial's entry, whose hidden slots follow the partial's
// own) leaves them to their defaults.
//
// Every call the checker accepted has a record (TestElaborationGate), and a
// call the builder makes carries one (carryCall), so a call with none, or
// with other arguments than its record's, is the builder's own error.
func (g *gen) callPlan(t *ast.Call, params int) (argPlan, bool) {
	rec := g.resolvedCallOf(t)
	if rec == nil {
		panic(fmt.Sprintf("irbuild: %s:%d:%d: a call with no placement record", g.srcFA().FilePath, t.Line, t.Col))
	}
	// A pipe stage is lowered as a copy with its head spliced in first.
	written, shift := len(t.Args), 0
	if rec.Piped && len(t.Args) == len(rec.Order)+1 {
		written, shift = len(t.Args)-1, 1
	}
	if written != len(rec.Order) {
		panic(fmt.Sprintf("irbuild: %s:%d:%d: a call of %d arguments whose placement record has %d", g.srcFA().FilePath, t.Line, t.Col, written, len(rec.Order)))
	}
	if len(rec.Slots) > params {
		return argPlan{}, false
	}
	plan := argPlan{slots: make([]int, len(t.Args)), order: make([]int, 0, len(t.Args))}
	for i, slot := range rec.ArgSlots(written) {
		if slot < 0 {
			return argPlan{}, false
		}
		plan.slots[i+shift] = slot
	}
	if shift == 1 {
		plan.slots[0] = -1
		for slot, s := range rec.Slots {
			if s.Fill == analysis.SlotPiped {
				plan.slots[0] = slot
			}
		}
		if plan.slots[0] < 0 {
			return argPlan{}, false
		}
		plan.order = append(plan.order, 0)
	}
	for _, i := range rec.Order {
		plan.order = append(plan.order, i+shift)
	}
	return plan, true
}

// carryCall makes rec the record of call, a call the builder made, until
// done is called: the record of the stage or function value it stands for,
// or the slots the builder wrote its arguments at. A call that lives as
// long as the body it is in never calls done. A nil rec carries nothing.
func (g *gen) carryCall(call *ast.Call, rec *analysis.ResolvedCall) (done func()) {
	if rec == nil {
		return func() {}
	}
	if g.carriedCalls == nil {
		g.carriedCalls = map[*ast.Call]*analysis.ResolvedCall{}
	}
	g.carriedCalls[call] = rec
	return func() { delete(g.carriedCalls, call) }
}

// callsProgramFunc reports whether the checker resolved call t to a `fn` one
// of the program's files declares (analysis.Callee.InProgram), which the
// routes for a std type's own functions do not lower: `Range.describe(r)`
// for a program's `impl Describe for Range<Int>`.
func (bl *irScalarBuilder) callsProgramFunc(t *ast.Call) bool {
	rec := bl.g.resolvedCallOf(t)
	return rec != nil && rec.Callee.InProgram
}

// calleeVerify compares, in a test binary, the function declaration each
// call route chose with the one the checker recorded for the call
// (analysis.Callee.Decl). NOMI_CALLEE_LOG=<file> compares in any binary and
// writes each difference there instead of failing.
var calleeVerify = testing.Testing() || os.Getenv("NOMI_CALLEE_LOG") != ""

// verifyCallee fails when a route lowers t, a call the checker resolved to
// a declared function, as a call of another declaration: the routes still
// choose the callee from its spelling, and this holds each choice to the
// record until the routes read it.
func (g *gen) verifyCallee(t *ast.Call, decl *ast.FuncDef) {
	if !calleeVerify || t == nil || decl == nil || g.srcFA() == nil {
		return
	}
	rec := g.resolvedCallOf(t)
	if rec == nil {
		return
	}
	want, ok := rec.Callee.Decl.(*ast.FuncDef)
	if !ok || want == decl {
		return
	}
	msg := fmt.Sprintf("irbuild: %s:%d:%d: a call the checker resolved to `fn %s` (line %d) is lowered as a call of `fn %s` (line %d)",
		g.srcFA().FilePath, t.Line, t.Col, want.Name, want.Line, decl.Name, decl.Line)
	if out := os.Getenv("NOMI_CALLEE_LOG"); out != "" {
		if f, err := os.OpenFile(out, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o644); err == nil {
			fmt.Fprintln(f, msg)
			f.Close()
		}
		return
	}
	panic(msg)
}

// calleeOf is the callee of call t as the checker classified it
// (analysis.Callee): the record's, or the one a call the builder wrote
// carries. The zero Callee for a call with neither.
func (g *gen) calleeOf(t *ast.Call) analysis.Callee {
	if rec := g.resolvedCallOf(t); rec != nil {
		return rec.Callee
	}
	return analysis.Callee{}
}

// positionalCallOf is the record of a call the builder writes that passes
// its first args parameters of params in order, of the function ref names
// in the source (analysis.FileAnalysis.CalleeOf).
func (g *gen) positionalCallOf(ref ast.Node, args, params int) *analysis.ResolvedCall {
	rc := analysis.PositionalCall(args, params)
	rc.Callee = g.srcFA().CalleeOf(ref)
	return rc
}

// rewrittenCallOf is the record of a call the builder writes in place of
// t, with t's callee and its first args parameters of params passed in
// order.
func (g *gen) rewrittenCallOf(t *ast.Call, args, params int) *analysis.ResolvedCall {
	rc := analysis.PositionalCall(args, params)
	rc.Callee = g.calleeOf(t)
	return rc
}

// routeCallee is the callee of t as the checker classified it, for the
// routes that key on what a call is qualified with or found through
// (analysis.Callee.RouteOwner): the call's record, or for a call the
// builder writes with none, the classification of its callee.
func (g *gen) routeCallee(t *ast.Call) analysis.Callee {
	fa := g.srcFA()
	if fa == nil || t == nil {
		return analysis.Callee{}
	}
	rec := g.carriedCalls[t]
	if rec == nil {
		rec = fa.Calls[t]
	}
	if rec != nil && rec.Callee.RouteOwner().Kind != analysis.QualNone {
		return rec.Callee
	}
	// A copy of a written call (an instance's `Int.from_json` for
	// `T.from_json`) stands where the written call does, whose record
	// says what it is qualified with.
	if rec := g.resolvedCallOf(t); rec != nil && rec.Callee.Qualifier.Kind != analysis.QualNone {
		return rec.Callee
	}
	return fa.CalleeOf(t.Func)
}

// forOwnerName is the name of the owner whose function a call of an
// interface function for type is: the type's own, or under an instance,
// the type a type parameter stands for.
func (g *gen) forOwnerName(t analysis.Type) string {
	switch t := t.(type) {
	case *analysis.TypeParam_:
		if k, bound := g.genericSubstKind(t.Name_); bound {
			return irKindOwnerName(g, k)
		}
		return t.Name_
	case *analysis.StructType:
		return t.Name
	case *analysis.EnumType:
		return t.Name
	case *analysis.DistinctType:
		return t.Name
	case *analysis.InterfaceType:
		return t.Name
	case *analysis.PrimitiveType:
		return t.Name_
	case nil:
		return ""
	}
	name, _, _ := strings.Cut(t.String(), "<")
	return name
}

// verifyQualifier compares, in a test binary, the owner the head of
// qualCallLowered works out for ti (its name, and the std module where it
// says one) with what the checker recorded the call is routed by
// (analysis.Callee.RouteOwner, and For where the builder routes an
// interface's function by the type it is called for), and fails on a
// difference. NOMI_CALLEE_LOG=<file> writes each difference there
// instead. A call in code the checker never checked (markUnchecked) has
// no record and is skipped.
func (g *gen) verifyQualifier(t *ast.Call, ti *ast.TypeIdent, name, module string) {
	if !calleeVerify || t == nil || ti == nil || g.srcFA() == nil || g.isUnchecked(t) {
		return
	}
	c := g.routeCallee(t)
	q := c.RouteOwner()
	forName := ""
	if c.For != nil && (q.Kind == analysis.QualInterface || q.Kind == analysis.QualTypeParam) {
		forName = g.forOwnerName(c.For)
	}
	var class string
	switch {
	case forName != "" && name == forName && module == "":
	case q.Kind == analysis.QualNone:
		class = "no qualifier or owner"
	case q.Kind == analysis.QualTypeParam:
		if module != "" || name != ti.Name {
			class = "type parameter, helpers rename"
		}
	case q.Std.IsZero():
		if module != "" {
			class = "program's, helpers say std"
		}
	case name != q.Std.Name:
		class = "std name differs"
	case module != "" && "std/"+module != q.Std.Module:
		class = "std module differs"
	}
	if class == "" {
		return
	}
	msg := fmt.Sprintf("irbuild: %s:%d:%d: qualifier %s: written %s, helpers (%s, %s), record %+v for %q",
		g.srcFA().FilePath, t.Line, t.Col, class, ti.Name, name, module, q.Std, forName)
	if out := os.Getenv("NOMI_CALLEE_LOG"); out != "" {
		if f, err := os.OpenFile(out, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o644); err == nil {
			fmt.Fprintln(f, msg)
			f.Close()
		}
		return
	}
	panic(msg)
}

// markUnchecked marks every node of n, code the builder writes and lowers
// without the checker having checked it, so the comparisons of a call's
// route with its record (verifyQualifier) skip its calls: there is no
// record to compare. Each caller is one such site, and
// TestUncheckedSynthesizedBodiesOnlyGoDown counts them (irbuild package
// doc, "Calls").
func (g *gen) markUnchecked(n ast.Node) {
	if g.unchecked == nil {
		g.unchecked = map[ast.Node]bool{}
	}
	ast.Inspect(n, func(m ast.Node) bool {
		if m != nil {
			g.unchecked[m] = true
		}
		return true
	})
}

// isUnchecked reports whether the call t, or the field it names, is part
// of code markUnchecked marked: a copy of such a call keeps its field.
func (g *gen) isUnchecked(t *ast.Call) bool {
	if g.unchecked[t] {
		return true
	}
	if fa, ok := t.Func.(*ast.FieldAccess); ok && fa.Field != nil {
		return g.unchecked[fa.Field]
	}
	return false
}
