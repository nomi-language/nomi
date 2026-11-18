package irbuild

import (
	"fmt"
	"sync"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// operatorRoute is how the builder lowered an operator, whatever its
// record says. An operator whose lowering declines has none.
type operatorRoute uint8

const (
	routeUnset operatorRoute = iota
	// routeNative is the machine's own operation over scalars: ir.Arith,
	// ir.UnaryArith, ir.Concat, an ir.Compare of a scalar shape.
	routeNative
	// routeStructural compares by the operands' shape: an ir.Compare of a
	// container, struct or variant, a tuple part by part, Unit's or a
	// marker's constant answer.
	routeStructural
	// routeImpl calls an impl's function: the program's, std's, or one
	// chosen by kind.
	routeImpl
	// routeDispatched compares two interface values by their run-time
	// types (ir.ValIface).
	routeDispatched
)

// operatorLowering is the route an operator's lowering committed to
// (irScalarBuilder.op), and for a route through a call the builder writes
// with no record of its own, the builder function that writes it.
type operatorLowering struct {
	route  operatorRoute
	writer string
}

// operatorAnswer is the checker's record of an operator as the verifier
// reads it (operatorUseAt): its OperatorForm, a by-impl record split by
// whose impl it names, and two kinds of no record.
type operatorAnswer uint8

const (
	// answerWritten: no record and no type, an operator the builder wrote.
	answerWritten operatorAnswer = iota
	// answerMachine: an operator over a primitive, which the checker
	// leaves unrecorded, written or at an instance.
	answerMachine
	answerStdImpl
	answerDerivedImpl
	answerProgramImpl
	answerStructural
	answerDispatched
	// answerPerInstance: a per-instance record this instance does not
	// resolve.
	answerPerInstance
)

var operatorAnswerNames = [...]string{
	answerWritten: "no record (written by the builder)", answerMachine: "no record (a primitive)",
	answerStdImpl: "by std's impl", answerDerivedImpl: "by a derived impl", answerProgramImpl: "by the program's impl",
	answerStructural: "structural", answerDispatched: "dispatched", answerPerInstance: "per instance, unresolved",
}

var operatorRouteNames = [...]string{
	routeUnset: "no route", routeNative: "natively", routeStructural: "structurally",
	routeImpl: "through an impl", routeDispatched: "dispatched",
}

// operatorClass is one entry of the table verifyOperatorForm holds each
// operator lowering to. An agreed pair is what the record says; a pair
// by design stays as it is; any other class is a known disagreement,
// which TestIRGolden_RecordsMatchTheVM counts by distinct site and holds
// to a maximum that only goes down (maxOperatorFormSites).
type operatorClass struct {
	name     string
	agreed   bool
	byDesign bool
}

type operatorPair struct {
	answer operatorAnswer
	route  operatorRoute
}

// operatorPairs is every (record, route) pair an operator lowering may
// make. A pair not listed fails the run.
var operatorPairs = map[operatorPair]operatorClass{
	{answerMachine, routeNative}:        {name: "primitive, native", agreed: true},
	{answerStdImpl, routeImpl}:          {name: "std impl, called", agreed: true},
	{answerDerivedImpl, routeImpl}:      {name: "derived impl, called", agreed: true},
	{answerProgramImpl, routeImpl}:      {name: "program impl, called", agreed: true},
	{answerStructural, routeStructural}: {name: "structural, structural", agreed: true},
	{answerDispatched, routeDispatched}: {name: "dispatched, dispatched", agreed: true},

	// Int's, Float's, String's and Bool's operators name std's host fn,
	// which the machine computes itself (stdOperatorNative).
	{answerStdImpl, routeNative}: {name: "std impl, native", byDesign: true},
	// Bool's Equatable and Comparable are derived, and the machine
	// compares two Bools itself.
	{answerDerivedImpl, routeNative}: {name: "derived impl, native", byDesign: true},
	// Int arithmetic the builder writes over values it already holds
	// (tupleHashOf's hash mix).
	{answerWritten, routeNative}: {name: "written, native", byDesign: true},

	// A std impl whose body is `a == b` over a value rt.Equal compares
	// (List, Map, Set, Vector, Bytes, Byte, Unit, Dynamic, Regex), lowered
	// by shape.
	{answerStdImpl, routeStructural}: {name: "std impl, structural"},
	// A derived Equatable (Maybe, Result, an enum, a distinct), lowered by
	// shape (handWrittenEquatable treats derived as structural).
	{answerDerivedImpl, routeStructural}: {name: "derived impl, structural"},
	// A primitive at an instance (no record) whose kind the builder
	// lowers through an impl: Decimal and String ordering, Bytes `==`,
	// Byte `~~~`; and an Add over a declared type whose blocks the
	// checker does not narrow by the interface's arguments.
	{answerMachine, routeImpl}: {name: "primitive, impl"},
	// Unit at an instance (no record), whose `==` the builder lowers by
	// shape.
	{answerMachine, routeStructural}: {name: "primitive, structural"},
	// A collection at an instance, which shapeUse answers structural for
	// any interface, whose `+` the builder calls std's impl for.
	{answerStructural, routeImpl}: {name: "structural, impl"},
	// `==` the builder writes to reuse compare (structuralEqualCall,
	// containerEqualCall).
	{answerWritten, routeStructural}: {name: "written, structural"},
}

// operatorWriters are the builder functions that lower an operator
// through an `ast.Call` they write with no record of the checker's.
var operatorWriters = map[string]bool{
	"stdEquality":             true,
	"stdRankedCompare":        true,
	"rankedCompare":           true,
	"comparableRankedCompare": true,
	"stdGenericOperatorCall":  true,
	"binary":                  true,
}

// operatorWriterClass is the census class of an operator lowered through
// a call writer writes.
func operatorWriterClass(writer string) string {
	return "unrecorded call by " + writer
}

// beginOperator starts lowering an operator: it answers the lowering an
// enclosing operator is in, which endOperator puts back.
func (bl *irScalarBuilder) beginOperator() operatorLowering {
	outer := bl.op
	bl.op = operatorLowering{}
	return outer
}

// endOperator ends lowering the operator t, which ok says lowered, and
// holds the route it committed to against its record
// (verifyOperatorForm).
func (bl *irScalarBuilder) endOperator(t ast.Node, ok bool, outer operatorLowering) {
	if ok {
		bl.g.verifyOperatorForm(t, bl.op)
	}
	bl.op = outer
}

// verifyOperatorForm fails, under substVerify, when the builder lowered
// the operator t by a route its record (operatorUseAt) does not pair with
// in operatorPairs, by no route at all, or through a call a function
// outside operatorWriters wrote; and counts the pair's class, and the
// writer's, in the operator census when one is open.
func (g *gen) verifyOperatorForm(t ast.Node, l operatorLowering) {
	if !substVerify || t == nil || g.srcFA() == nil {
		return
	}
	line, col := nodePos(t)
	if l.route == routeUnset {
		g.calleeMismatch(line, col, "an operator's lowering commits to no route")
		return
	}
	answer := g.operatorAnswerOf(t)
	class, listed := operatorPairs[operatorPair{answer, l.route}]
	if !listed {
		g.calleeMismatch(line, col, fmt.Sprintf("the builder lowers the operator %s, and the record answers it %s",
			operatorRouteNames[l.route], operatorAnswerNames[answer]))
		return
	}
	operatorCensusNote(g, class.name, line, col)
	if l.writer == "" {
		return
	}
	if !operatorWriters[l.writer] {
		g.calleeMismatch(line, col, fmt.Sprintf("%s lowers the operator through a call it writes with no record, and is not an operatorWriters entry", l.writer))
		return
	}
	operatorCensusNote(g, operatorWriterClass(l.writer), line, col)
}

// operatorAnswerOf is the record of the operator t at this instance, as
// verifyOperatorForm pairs it with a route.
func (g *gen) operatorAnswerOf(t ast.Node) operatorAnswer {
	fa := g.srcFA()
	use, resolved := g.operatorUseAt(t)
	if use == nil {
		if _, typed := fa.ExprTypes[t]; resolved || typed {
			return answerMachine
		}
		return answerWritten
	}
	switch use.Form {
	case analysis.OperatorByImpl:
		switch {
		case use.Impl.Derived():
			return answerDerivedImpl
		case use.Impl != nil && !fa.StdFuncOf(use.Impl.Method).IsZero():
			return answerStdImpl
		}
		return answerProgramImpl
	case analysis.OperatorStructural:
		return answerStructural
	case analysis.OperatorDispatched:
		return answerDispatched
	}
	return answerPerInstance
}

// operatorCensus counts, while a test has it open, the distinct source
// sites of each class verifyOperatorForm finds. Only a program's
// lowering is counted (a gen with a std instance table), as substCensus
// counts: the shared std lowering runs once a process, or not at all
// when its bundle is read back.
var operatorCensus struct {
	sync.Mutex
	open  bool
	seen  map[string]bool
	sites map[string][]string
}

func operatorCensusNote(g *gen, class string, line, col int) {
	if g.stdInsts == nil {
		return
	}
	c := &operatorCensus
	c.Lock()
	defer c.Unlock()
	if !c.open {
		return
	}
	fa := g.srcFA()
	path := fa.FilePath
	if path == "" {
		path = fa.Origin
	}
	site := fmt.Sprintf("%s:%d:%d", path, line, col)
	key := class + "\x00" + site
	if c.seen[key] {
		return
	}
	c.seen[key] = true
	c.sites[class] = append(c.sites[class], site)
}

// openOperatorCensus starts counting and answers a function that stops
// and returns the distinct sites by class.
func openOperatorCensus() func() map[string][]string {
	c := &operatorCensus
	c.Lock()
	c.open, c.seen, c.sites = true, map[string]bool{}, map[string][]string{}
	c.Unlock()
	return func() map[string][]string {
		c.Lock()
		defer c.Unlock()
		out := c.sites
		c.open, c.seen, c.sites = false, nil, nil
		return out
	}
}
