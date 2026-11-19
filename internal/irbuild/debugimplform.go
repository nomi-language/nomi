package irbuild

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// recordedDebugSym is the Debug body the checker's record of
// `Debug.inspect(x)` at kt, a nested part's checker type, names for a part
// of kind k (recordedIfaceFnAt): a program's impl function, the instance
// at k of std's generic impl, or std's own function. Nil where the record
// names none the renderer can call. structural says the record answers
// structurally, as it does for a type declared in a body, which no impl
// can name: the builder writes that type's universal Debug itself
// (blocklocaltype.go), so no record names it.
func (bl *irScalarBuilder) recordedDebugSym(k kind, kt analysis.Type) (sym *ir.Symbol, structural bool) {
	r := bl.recordedIfaceFnAt(stdDebug, "inspect", k, kt, []kind{k}, kindString)
	switch {
	case r.structural:
		return nil, true
	case r.local != nil:
		it := r.local
		if it.impl != nil && it.impl.lowerable && it.lowerable && len(it.params) == 1 && it.params[0] == k && it.result == kindString {
			return bl.g.irCalleeSym(it, k.nomi()+".inspect"), false
		}
	case r.sym != nil:
		return r.sym, false
	case r.template != nil:
		return bl.stdInstDebugSymOf(r.template, k, kt), false
	case r.std != nil:
		if p := bl.stdDebugPlanOf(r.std, k); p != nil {
			return p.sym, false
		}
	}
	return nil, false
}

// debugImplClass is how the Debug body a renderer names for a nested part
// (nestedDebugImpls) was chosen.
type debugImplClass string

const (
	// debugImplFromRecord: the part has a checker type and the record of
	// `Debug.inspect` at it names the body (recordedDebugSym).
	debugImplFromRecord debugImplClass = "from the record"
	// debugImplNoType: by the part's kind, which has no checker type
	// where the renderer names its body.
	debugImplNoType debugImplClass = "no checker type"
	// debugImplBodyLocal: by the part's kind, a type declared in a body,
	// whose universal Debug the builder writes and no record names.
	debugImplBodyLocal debugImplClass = "a type declared in a body"
	// debugImplExistential: every implementor of the interface a held
	// value may be (existentialDebugImpls), an index query over the
	// program's impls and boxes and no use of Debug.inspect at one type.
	debugImplExistential debugImplClass = "an interface value's implementors"
	// debugImplIterSources: every source an `Iter<T>` may view (a
	// collection of T, a Range of T, a value whose type implements Iter
	// over T), which no record says the program makes.
	debugImplIterSources debugImplClass = "an Iter's sources"
)

// debugImplClasses is every debugImplClass, with whether it is the
// record's. TestIRGolden_RecordsMatchTheVM counts the distinct sites of
// each class that is not, and maxDebugImplSites holds each count to a
// maximum that only goes down.
var debugImplClasses = map[debugImplClass]bool{
	debugImplFromRecord:  true,
	debugImplNoType:      false,
	debugImplBodyLocal:   false,
	debugImplExistential: false,
	debugImplIterSources: false,
}

// noteDebugImpl counts, under substVerify, the site at (the `dbg`,
// `Debug.inspect` or `io.debug` whose renderer names the body) of a
// nested part's Debug body in the Debug body census, by class: within, the
// arm the part was reached through (debugImplExistential,
// debugImplIterSources), else by whether the part has a checker type kt.
// Where it has one, the body kind chose (sym) must be the one the record
// names (recordedDebugSym), or the lowering fails, unless the record
// answers structurally (debugImplBodyLocal). at is nil for a part an
// interface's implementors are walked for, which is counted at the site
// whose walk reached the interface value. A class debugImplClasses does
// not list fails the lowering.
func (bl *irScalarBuilder) noteDebugImpl(at ast.Node, within debugImplClass, k kind, kt analysis.Type, sym *ir.Symbol) {
	g := bl.g
	if !substVerify || g.srcFA() == nil {
		return
	}
	var line, col int
	if at != nil {
		line, col = nodePos(at)
	}
	class := within
	if class == "" {
		class = debugImplNoType
		if kt != nil {
			class = debugImplFromRecord
		}
	}
	if kt != nil && within == "" {
		if rec, structural := bl.recordedDebugSym(k, kt); structural {
			class = debugImplBodyLocal
		} else if rec != sym {
			g.calleeMismatch(line, col, fmt.Sprintf("the renderer names %s for %s by its kind, and the record of Debug.inspect at it names %s",
				debugSymName(sym), k.nomi(), debugSymName(rec)))
			return
		}
	}
	if _, listed := debugImplClasses[class]; !listed {
		g.calleeMismatch(line, col, fmt.Sprintf("a nested Debug body is chosen %q, which no class lists", class))
		return
	}
	if at != nil {
		debugImplCensus.note(g, string(class), line, col)
	}
}

// debugSymName is sym's name for a message, "none" for nil.
func debugSymName(sym *ir.Symbol) string {
	if sym == nil {
		return "none"
	}
	return sym.Name()
}
