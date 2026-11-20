package irbuild

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// irrefutableSite is a place the builder decides by itself whether a
// pattern can fail, from its node and the subject's kind, where the
// checker records the answer (analysis.FileAnalysis.IrrefutablePatterns,
// BindingFallbacks).
type irrefutableSite string

const (
	// irrefutableAtArm: caseArmTest's irrefutable flag, which leaves an
	// arm's test out and ends the arms after it.
	irrefutableAtArm irrefutableSite = "caseArmTest"
	// irrefutableAtTuple: tupleCaseIrrefutable, where a tuple pattern of
	// names is bound without a test.
	irrefutableAtTuple irrefutableSite = "tupleCaseIrrefutable"
	// irrefutableAtSingleton: irSingletonPattern, where `Unit` or a
	// marker's name is matched as `_`.
	irrefutableAtSingleton irrefutableSite = "irSingletonPattern"
	// irrefutableAtAlways: irPatternAlwaysMatches, where a binding's
	// `else` falls back to a payload whose pattern always matches.
	irrefutableAtAlways irrefutableSite = "irPatternAlwaysMatches"
	// irrefutableAtAssert: irBlockTargeted after `assert P = v`'s test,
	// which leaves the assertion out when nothing jumps to its block.
	irrefutableAtAssert irrefutableSite = "irBlockTargeted in patternAssert"
	// irrefutableAtOr: irBlockTargeted after an `or` alternative's test,
	// which tests no later alternative when nothing jumps to its block.
	irrefutableAtOr irrefutableSite = "irBlockTargeted in orPatternTest"
	// irrefutableAtFallback: elseFallback, the shape of a binding's
	// `else`.
	irrefutableAtFallback irrefutableSite = "elseFallback"
)

// The verdicts of one decision against the record.
const (
	irrefutableAgrees = "agrees with the record"
	// irrefutableTests: the builder tests a pattern the record says
	// always matches. The test's failure edge is dead code.
	irrefutableTests = "tests a pattern the record says always matches"
	// irrefutableSkips: the builder leaves out the test of a pattern the
	// record says can fail, which runs a value the pattern does not
	// match as if it did.
	irrefutableSkips = "leaves out the test of a pattern the record says can fail"
	// irrefutableUnrecorded: a pattern the builder made, which the
	// checker never saw.
	irrefutableUnrecorded = "a pattern with no record"
	// irrefutableFallsBack: elseFallback lowers the fallback shape where
	// the record has no payload to fall back to.
	irrefutableFallsBack = "falls back where the record has no payload"
	// irrefutableLeaves: elseFallback lowers the leaving shape where the
	// record has a payload to fall back to.
	irrefutableLeaves = "leaves where the record has a payload"
)

// irrefutableClasses is every class a decision is counted under, its site
// and its verdict, with whether it is held to a maximum
// (maxIrrefutableSites). A class it does not list fails the lowering.
var irrefutableClasses = map[string]bool{}

func init() {
	for _, site := range []irrefutableSite{irrefutableAtArm, irrefutableAtTuple, irrefutableAtSingleton,
		irrefutableAtAlways, irrefutableAtAssert, irrefutableAtOr} {
		irrefutableClasses[irrefutableClass(site, irrefutableAgrees)] = false
	}
	irrefutableClasses[irrefutableClass(irrefutableAtFallback, irrefutableAgrees)] = false
	for _, held := range []string{
		irrefutableClass(irrefutableAtArm, irrefutableTests),
		irrefutableClass(irrefutableAtTuple, irrefutableTests),
		irrefutableClass(irrefutableAtSingleton, irrefutableTests),
		irrefutableClass(irrefutableAtAlways, irrefutableTests),
		irrefutableClass(irrefutableAtAlways, irrefutableUnrecorded),
		irrefutableClass(irrefutableAtArm, irrefutableUnrecorded),
		irrefutableClass(irrefutableAtTuple, irrefutableUnrecorded),
		irrefutableClass(irrefutableAtSingleton, irrefutableUnrecorded),
		irrefutableClass(irrefutableAtAssert, irrefutableUnrecorded),
		irrefutableClass(irrefutableAtOr, irrefutableUnrecorded),
		irrefutableClass(irrefutableAtAssert, irrefutableTests),
		irrefutableClass(irrefutableAtOr, irrefutableTests),
		irrefutableClass(irrefutableAtFallback, irrefutableLeaves),
	} {
		irrefutableClasses[held] = true
	}
}

func irrefutableClass(site irrefutableSite, verdict string) string {
	return string(site) + ": " + verdict
}

// noteIrrefutable counts, under substVerify, the builder's answer always to
// whether p matches every value of its subject, decided at site, against
// the checker's record of p, in the irrefutable pattern census. A class
// irrefutableClasses does not list fails the lowering.
func (g *gen) noteIrrefutable(site irrefutableSite, p ast.Node, always bool) {
	if !substVerify || isNilNode(p) || g.srcFA() == nil {
		return
	}
	verdict := irrefutableAgrees
	recorded, ok := g.srcFA().PatternIrrefutable(p)
	switch {
	case !ok:
		verdict = irrefutableUnrecorded
	case recorded && !always:
		verdict = irrefutableTests
	case !recorded && always:
		verdict = irrefutableSkips
	}
	g.noteIrrefutableClass(p, irrefutableClass(site, verdict))
}

// noteBindingFallback counts elseFallback's answer, whether t's `else`
// falls back to its pattern's payload, against the checker's record
// (BindingFallbacks).
func (g *gen) noteBindingFallback(t *ast.PatternBinding, fallsBack bool) {
	if !substVerify || g.srcFA() == nil {
		return
	}
	verdict := irrefutableAgrees
	payload, ok := g.srcFA().BindingFallback(t)
	switch {
	case !ok:
		verdict = irrefutableUnrecorded
	case payload != nil && !fallsBack:
		verdict = irrefutableLeaves
	case payload == nil && fallsBack:
		verdict = irrefutableFallsBack
	}
	g.noteIrrefutableClass(t, irrefutableClass(irrefutableAtFallback, verdict))
}

func (g *gen) noteIrrefutableClass(at ast.Node, class string) {
	line, col := nodePos(at)
	if _, listed := irrefutableClasses[class]; !listed {
		g.calleeMismatch(line, col, fmt.Sprintf("whether a pattern always matches is decided %q, which no class lists", class))
		return
	}
	irrefutableCensus.note(g, class, line, col)
}
