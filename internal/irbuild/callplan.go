package irbuild

import (
	"fmt"
	"os"
	"slices"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// resolvedCallOf is the checker's record of call t (analysis.ResolvedCall),
// nil when it made none. The builder lowers copies of a written call (a
// pipe stage with its subject spliced in, a call requalified through its
// module's alias), which keep the written call's position, so a copy finds
// the record by it.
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
		g.resolvedCallsAt = make(map[analysis.Pos]*analysis.ResolvedCall, len(fa.Calls))
		for n, rec := range fa.Calls {
			if c, ok := n.(*ast.Call); ok {
				g.resolvedCallsAt[analysis.Pos{Line: c.Line, Col: c.Col}] = rec
			}
		}
	}
	return g.resolvedCallsAt[analysis.Pos{Line: t.Line, Col: t.Col}]
}

// recordedPlan is the checker's placement of t's arguments as an argPlan
// over args, t's own or a pipe stage's with the head spliced in first.
func (g *gen) recordedPlan(t *ast.Call, args []ast.Node) (argPlan, bool) {
	rec := g.resolvedCallOf(t)
	if rec == nil {
		return argPlan{}, false
	}
	written, shift := len(args), 0
	if rec.Piped && len(args) == len(rec.Order)+1 {
		written, shift = len(args)-1, 1
	}
	if written != len(rec.Order) {
		return argPlan{}, false
	}
	plan := argPlan{slots: make([]int, len(args)), order: make([]int, 0, len(args))}
	for i, s := range rec.ArgSlots(written) {
		plan.slots[i+shift] = s
	}
	if shift == 1 {
		plan.slots[0] = -1
		for slot, s := range rec.Slots {
			if s.Fill == analysis.SlotPiped {
				plan.slots[0] = slot
			}
		}
		plan.order = append(plan.order, 0)
	}
	for _, i := range rec.Order {
		plan.order = append(plan.order, i+shift)
	}
	return plan, true
}

// placementVerify compares, in a test binary, each placement the builder
// plans with the checker's record of the call. NOMI_PLACEMENT_LOG=<file>
// compares in any binary and writes each difference there instead of
// failing.
var placementVerify = testing.Testing() || os.Getenv("NOMI_PLACEMENT_LOG") != ""

// verifyPlacement fails when the builder's plan for t differs from the
// checker's record.
func (g *gen) verifyPlacement(t *ast.Call, args []ast.Node, plan argPlan, planned bool) {
	if !placementVerify || t == nil || g.srcFA() == nil {
		return
	}
	rec, recorded := g.recordedPlan(t, args)
	var diff string
	switch {
	case !recorded && planned:
		diff = "no record"
	case !recorded:
		return
	case !planned:
		// The builder declines a call it has no parameter names for.
		return
	case !slices.Equal(plan.slots, rec.slots):
		diff = fmt.Sprintf("the builder plans %v, the record says %v", plan.slots, rec.slots)
	default:
		return
	}
	msg := fmt.Sprintf("irbuild: %s:%d:%d: a call's placement: %s", g.srcFA().FilePath, t.Line, t.Col, diff)
	if out := os.Getenv("NOMI_PLACEMENT_LOG"); out != "" {
		f, err := os.OpenFile(out, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o644)
		if err == nil {
			fmt.Fprintln(f, msg)
			f.Close()
		}
		return
	}
	panic(msg)
}

// placedSlots is argSlotPlan over t's arguments, held under a test binary
// to the checker's record of t.
func (g *gen) placedSlots(t *ast.Call, args []ast.Node, params []kind, names []string) (argPlan, bool) {
	plan, planned := argSlotPlan(args, params, names)
	g.verifyPlacement(t, args, plan, planned)
	return plan, planned
}

// carryCall makes rec the record of call, a call the builder made, until
// done is called: the record of the stage or function value it stands for,
// or the slots the builder wrote its arguments at. A nil rec carries
// nothing.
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
