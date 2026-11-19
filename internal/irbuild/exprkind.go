package irbuild

import (
	"fmt"
	"slices"
	"sync"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// exprKindAgreement is the record an expression's lowered kind equals:
// its own type, or the type a record of the checker says the value has
// where lowerExact answers it.
type exprKindAgreement string

const (
	// exprKindOwnType: the type the checker recorded for the expression
	// (FileAnalysis.ExprTypes). A read the checker narrowed (irnarrow.go)
	// is recorded at the narrowed type, and agrees here.
	exprKindOwnType exprKindAgreement = "its own type"
	// exprKindSettled: an expression of Infallible (`todo`,
	// `unreachable`) the builder lowers at the type its position settled
	// (ExpectedTypes), as todoCheckedKind reads it, and a lambda whose body
	// only leaves (`continue`, `break`), recorded with an Infallible result
	// and lowered at the result its position takes.
	exprKindSettled exprKindAgreement = "Infallible, at its position's type"
	// exprKindConverted: an expression the builder lowers at the type its
	// Conversion converts it to (a lambda written where a wider function
	// type is expected).
	exprKindConverted exprKindAgreement = "at the type its Conversion records"
	// exprKindCoerced: an expression the builder lowers as the interface
	// value its Coercion records.
	exprKindCoerced exprKindAgreement = "at the interface its Coercion records"
)

// exprKindClass is a known way the kind the builder lowers an expression at
// and the type the checker recorded for it differ.
type exprKindClass string

const (
	exprKindHeldConcrete      exprKindClass = "held at a concrete kind where the record is an interface"
	exprKindCallSiteDefault   exprKindClass = "an interface default's parameter read at the call site"
	exprKindOutsideBound      exprKindClass = "an impl lowered for an instance outside its where bound"
	exprKindVariantAtEnum     exprKindClass = "a Bool literal recorded at its variant's own type"
	exprKindUnprojected       exprKindClass = "a record project maps to no kind"
	exprKindBoundFuncValue    exprKindClass = "a function value's record keeps its where bound"
	exprKindCaptureView       exprKindClass = "a partial lowered at its callee's Iter parameter"
	exprKindLiteralAtPosition exprKindClass = "a literal recorded at wider element types than its items'"
	exprKindCallOfValue       exprKindClass = "a call recorded at another type than the function value it calls"
)

// knownExprKindClasses is every exprKindClass verifyExprKind lets pass,
// with its cause. verifyExprKind fails on a disagreement of no listed
// class; TestIRGolden_RecordsMatchTheVM counts each class's distinct
// sites, and maxExprKindSites holds each count to a maximum that only goes
// down.
var knownExprKindClasses = map[exprKindClass]string{
	// The checker solved a generic call's type parameter at the interface
	// its position expects (`d: Display = Iter.loop(Set[1, 2], ...)` solves
	// the state at Display), and the builder instantiates the callee at its
	// arguments' kinds and converts the result where it is used.
	exprKindHeldConcrete: "the builder instantiates a generic call at its arguments' kinds",
	// callDefaultsThrough binds the callee's parameters to the caller's
	// arguments, at the receiver's kind after dispatch, and the checker
	// types an interface default's `self` parameter as the interface.
	exprKindCallSiteDefault: "the default's parameters are bound to the caller's arguments",
	// registerInstanceImpls registers every impl block of a generic type
	// for each instance, a block whose `where` bound the instance does not
	// meet included (`impl FromJson for Presence<T> where T: FromJson` for a
	// Presence<Point>), and lowers its body, where a call on the type
	// parameter finds another type's function. No checked program calls it.
	exprKindOutsideBound: "every impl of a generic type is lowered for each of its instances",
	// The checker types `True` and `False` with no expected type at their
	// own host types, which project does not map, and the builder holds
	// them at Bool, whose embedded variants they are.
	exprKindVariantAtEnum: "project maps no Bool variant's host type",
	// project answers no kind for the record's type, and the builder's kind
	// has its name: Bool's variant host types bound by a pattern, std/tasks'
	// Failure.
	exprKindUnprojected: "project maps no std host type of Bool's and no std/tasks Failure",
	// A function value of an impl function with a `where` bound keeps the
	// bound in its record, and project refuses a function type with one;
	// the instance the value is lowered in meets it.
	exprKindBoundFuncValue: "project refuses a function type that keeps a where bound",
	// `&Iter.sum(&1)` mapped over a List of Lists: the builder types the
	// partial's open slot at its callee's parameter (Iter<Int>), and the
	// checker types it at the List it is given and records no view of it.
	exprKindCaptureView: "the builder types a partial's open slot from its callee's parameter",
	// `{"a" => [1]}` checked against `Map<String, Iter<Int>>` is recorded at
	// that type, and `[fc1]` in `Vector[[fc1], [Fig1.Pt1, fc1]]` (fc1 a
	// Ring1, which Fig1 embeds) at List<Fig1>; the builder holds each
	// literal at its items' own kinds and converts it where it is used.
	exprKindLiteralAtPosition: "the checker records a literal at the element types its position takes",
	// `testing = Checker{check: yes}` then `testing.check(False)`: the
	// reference and the call's record are the local's field, `(Bool) ->
	// Bool`, which the builder calls, and the checker types the call itself
	// as std/testing's `check`, so `b: Bool = testing.check(False)` is
	// rejected.
	exprKindCallOfValue: "the checker types a call of a local's field by the module the local shadows",
}

// exprKindNoRecord is why an expression the builder lowers has no type in
// the checker's record to compare with.
type exprKindNoRecord string

const (
	noRecordUnchecked exprKindNoRecord = "code markUnchecked marks"
	noRecordPattern   exprKindNoRecord = "a pattern's literal lowered as a value"
	noRecordSynth     exprKindNoRecord = "a node on a synthesized line"
	noRecordPlaced    exprKindNoRecord = "a stand-in for a placed argument"
	noRecordCopy      exprKindNoRecord = "a copy of a checked expression"
	noRecordBuilt     exprKindNoRecord = "a node the builder writes"
)

// verifyExprKind fails, under substVerify, when the kind k lowerExact
// lowered n at is not what the checker's records say n's value is there:
// its own type (ExprTypes) under the current instance's frame, or the type
// a record that changes it gives (exprKindAgreement), and the difference is
// no known exprKindClass. A node with no record (one the builder wrote or
// copied, one of code markUnchecked marks) is not checked, and the census
// counts it by why it has none.
func (bl *irScalarBuilder) verifyExprKind(n ast.Node, k kind) {
	g := bl.g
	if !substVerify || g.fa == nil {
		return
	}
	fa := g.srcFA()
	if fa == nil {
		return
	}
	rec := fa.ExprTypes[n]
	if g.unchecked[n] || rec == nil {
		if exprKindCensusOpen() {
			exprKindCensusNoRecord(g, n, bl.noRecordOf(n, fa))
		}
		return
	}
	if agreement, agrees := g.exprKindAgreementOf(n, k, rec); agrees {
		exprKindCensusAgree(g, n, agreement)
		return
	}
	line, col := nodePos(n)
	class, identified := bl.exprKindClassOf(n, k, rec)
	if _, listed := knownExprKindClasses[class]; !identified || !listed {
		g.calleeMismatch(line, col, fmt.Sprintf("the builder lowers this %s at %s, and the checker records it as %s (%s)",
			n.NodeType(), k.nomi(), rec, g.project(rec).nomi()))
		return
	}
	exprKindCensusClass(g, n, class)
}

// exprKindAgreementOf is the record k equals, and false for none.
func (g *gen) exprKindAgreementOf(n ast.Node, k kind, rec analysis.Type) (exprKindAgreement, bool) {
	fa := g.srcFA()
	own := g.project(rec)
	switch {
	case own == k:
		return exprKindOwnType, true
	case own == kindNever && fa.ExpectedTypes[n] != nil && g.project(fa.ExpectedTypes[n]) == k:
		return exprKindSettled, true
	case own.tag == tagFunc && k.tag == tagFunc && funcResult(own) == kindNever && slices.Equal(funcParams(own), funcParams(k)):
		return exprKindSettled, true
	}
	if c := fa.Conversions[n]; c != nil && g.project(c.To) == k {
		return exprKindConverted, true
	}
	if c := fa.Coercions[n]; c != nil && g.project(c.Into()) == k {
		return exprKindCoerced, true
	}
	return "", false
}

// exprKindClassOf is the class of a disagreement between k and rec,
// identified by what the builder is lowering and what the records hold, and
// false for none.
func (bl *irScalarBuilder) exprKindClassOf(n ast.Node, k kind, rec analysis.Type) (exprKindClass, bool) {
	g := bl.g
	own := g.project(rec)
	// kindInvalid: lookup — a record project maps to no kind, of a class below.
	if own == kindInvalid {
		if ft, isFunc := rec.(*analysis.FuncType); isFunc && len(ft.WhereBounds) > 0 {
			unbounded := *ft
			unbounded.WhereBounds = nil
			if g.project(&unbounded) == k {
				return exprKindBoundFuncValue, true
			}
		}
		if bt, isEnum := analysis.TypeBool.(*analysis.EnumType); isEnum && k == kindBool {
			for _, v := range bt.Variants {
				if v.Embedded != nil && analysis.TypesEqual(v.Embedded, rec) {
					return exprKindVariantAtEnum, true
				}
			}
		}
		if k.nomi() == rec.String() {
			return exprKindUnprojected, true
		}
		return "", false
	}
	if g.outsideWhereBound() {
		return exprKindOutsideBound, true
	}
	if g.callsValueOfAnotherType(n, k) {
		return exprKindCallOfValue, true
	}
	if own.tag == tagIface && k.tag != tagIface {
		if bl.defaultScope {
			return exprKindCallSiteDefault, true
		}
		return exprKindHeldConcrete, true
	}
	if partialAtIterSlots(n, k, own) {
		return exprKindCaptureView, true
	}
	if isLiteral(n) && k.tag == own.tag && k.comp != nil && own.comp != nil && len(k.comp.parts) == len(own.comp.parts) {
		return exprKindLiteralAtPosition, true
	}
	return "", false
}

// partialAtIterSlots reports whether n is a partial capture (`&Iter.sum(&1)`,
// a hole that is an open argument) lowered at k, a function kind that
// differs from own, the checker's, only in parameters k takes as an Iter.
func partialAtIterSlots(n ast.Node, k, own kind) bool {
	c, isCapture := n.(*ast.Capture)
	if !isCapture || k.tag != tagFunc || own.tag != tagFunc || funcResult(k) != funcResult(own) {
		return false
	}
	partial := false
	for _, h := range c.Holes() {
		_, open := h.(*ast.Placeholder)
		partial = partial || open
	}
	ks, owns := funcParams(k), funcParams(own)
	if !partial || len(ks) != len(owns) {
		return false
	}
	for i := range ks {
		if ks[i] != owns[i] && ks[i].tag != tagSeq {
			return false
		}
	}
	return true
}

// isLiteral reports whether n is a collection, tuple or record literal.
func isLiteral(n ast.Node) bool {
	switch n.(type) {
	case *ast.ListLit, *ast.MapLit, *ast.TupleLit, *ast.StructLit:
		return true
	}
	return false
}

// outsideWhereBound reports whether the impl function being lowered is of
// a block whose `where` bound the instance's frame does not meet.
func (g *gen) outsideWhereBound() bool {
	d := g.implEmitting
	if d == nil || d.decl == nil {
		return false
	}
	for _, wc := range d.decl.WhereClauses {
		k, bound := g.genericSubstKind(wc.Name)
		if !bound {
			continue
		}
		for _, b := range wc.Bounds {
			if bk := g.typeOf(b); bk.tag == tagIface && bk.iface != nil && !g.implements(bk.iface, k, nil) {
				return true
			}
		}
	}
	return false
}

// callsValueOfAnotherType reports whether n is a call whose callee is a
// function value the checker recorded, of a result type k is, while the
// call's own record is another type: `testing.check(False)` over a local
// `testing` whose field `check` is `(Bool) -> Bool`.
func (g *gen) callsValueOfAnotherType(n ast.Node, k kind) bool {
	call, isCall := n.(*ast.Call)
	if !isCall {
		return false
	}
	callee, isFunc := g.srcFA().ExprTypes[call.Func].(*analysis.FuncType)
	return isFunc && g.project(callee.Return) == k
}

// noRecordOf is why n, which has no type in the checker's record, has
// none.
func (bl *irScalarBuilder) noRecordOf(n ast.Node, fa *analysis.FileAnalysis) exprKindNoRecord {
	line, _ := nodePos(n)
	_, placed := bl.placed[n]
	_, pattern := fa.PatternTypes[n]
	switch {
	case bl.g.unchecked[n]:
		return noRecordUnchecked
	case placed:
		return noRecordPlaced
	case pattern:
		return noRecordPattern
	case analysis.IsSynthesizedLine(line):
		return noRecordSynth
	case bl.g.recordedAt(n):
		return noRecordCopy
	}
	return noRecordBuilt
}

// recordedAt reports whether the checker recorded a type for an expression
// of n's node type at n's position: n is a copy of a checked expression.
func (g *gen) recordedAt(n ast.Node) bool {
	fa := g.srcFA()
	if g.exprTypesFA != fa {
		g.exprTypesFA = fa
		g.exprTypesAt = make(map[irCoercionPos]bool, len(fa.ExprTypes))
		for m := range fa.ExprTypes {
			if !isNilNode(m) {
				line, col := nodePos(m)
				g.exprTypesAt[irCoercionPos{line, col, m.NodeType()}] = true
			}
		}
	}
	line, col := nodePos(n)
	return g.exprTypesAt[irCoercionPos{line, col, n.NodeType()}]
}

// exprKindCensus counts, while a test has it open, the distinct source
// sites verifyExprKind finds of each agreement, each class of
// disagreement and each reason for no record. A site in a program's own
// files, lowered in a program's lowering (a gen with a std instance table,
// not std's own: stdInstances.stdOwn), is counted as the program's. A site
// in a std file is counted apart, to be reported and never held, whoever
// lowers it: std's own lowerings run once a process, or not at all when
// its bundle is read back, and a std instance or a listed std module a
// program asks for is lowered with the program only when the artifact
// cache holds no lowering of it.
var exprKindCensus struct {
	sync.Mutex
	open bool
	seen map[string]bool
	tally
	std tally
}

// tally is one population's distinct sites by what verifyExprKind found.
type tally struct {
	agree    map[exprKindAgreement]int
	classes  map[exprKindClass][]string
	noRecord map[exprKindNoRecord]int
}

func newTally() tally {
	return tally{agree: map[exprKindAgreement]int{}, classes: map[exprKindClass][]string{}, noRecord: map[exprKindNoRecord]int{}}
}

// exprKindCensusSite is n's site, with whether it is std's own lowering's,
// and false when no census is open or the site was counted under the same
// answer already. The caller holds the census lock.
func exprKindCensusSite(g *gen, n ast.Node, answer string) (site string, std bool, count bool) {
	c := &exprKindCensus
	if !c.open {
		return "", false, false
	}
	fa := g.srcFA()
	path := fa.FilePath
	if path == "" {
		path = fa.Origin
	}
	line, col := nodePos(n)
	std = g.stdInsts == nil || g.stdInsts.stdOwn || analysis.IsStdlibKey(fa.Origin)
	site = fmt.Sprintf("%s:%d:%d", path, line, col)
	key := fmt.Sprintf("%v\x00%s\x00%s\x00%s", std, answer, site, n.NodeType())
	if c.seen[key] {
		return site, std, false
	}
	c.seen[key] = true
	return site, std, true
}

// exprKindCensusOpen reports whether a census is counting, so a site's
// reason for having no record is worked out only then.
func exprKindCensusOpen() bool {
	c := &exprKindCensus
	c.Lock()
	defer c.Unlock()
	return c.open
}

func exprKindCensusAgree(g *gen, n ast.Node, a exprKindAgreement) {
	c := &exprKindCensus
	c.Lock()
	defer c.Unlock()
	if _, std, count := exprKindCensusSite(g, n, string(a)); count {
		population(std).agree[a]++
	}
}

func exprKindCensusNoRecord(g *gen, n ast.Node, why exprKindNoRecord) {
	c := &exprKindCensus
	c.Lock()
	defer c.Unlock()
	if _, std, count := exprKindCensusSite(g, n, string(why)); count {
		population(std).noRecord[why]++
	}
}

func exprKindCensusClass(g *gen, n ast.Node, class exprKindClass) {
	c := &exprKindCensus
	c.Lock()
	defer c.Unlock()
	if site, std, count := exprKindCensusSite(g, n, string(class)); count {
		t := population(std)
		t.classes[class] = append(t.classes[class], site)
	}
}

// population is the census's tally of std's own lowerings or of the
// program's.
func population(std bool) *tally {
	if std {
		return &exprKindCensus.std
	}
	return &exprKindCensus.tally
}

// exprKindTallies is a closed census: the programs' own lowerings' tally
// and std's.
type exprKindTallies struct {
	program, std tally
}

// openExprKindCensus starts counting and answers a function that stops and
// returns the tallies.
func openExprKindCensus() func() exprKindTallies {
	c := &exprKindCensus
	c.Lock()
	c.open, c.seen, c.tally, c.std = true, map[string]bool{}, newTally(), newTally()
	c.Unlock()
	return func() exprKindTallies {
		c.Lock()
		defer c.Unlock()
		out := exprKindTallies{program: c.tally, std: c.std}
		c.open, c.seen, c.tally, c.std = false, nil, tally{}, tally{}
		return out
	}
}
