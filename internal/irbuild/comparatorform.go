package irbuild

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// comparatorPick is the `Comparable.compare` an operation that orders
// values without an operator orders them by (`Iter.sort`, `Iter.sort_by`'s
// key, a Range's walk and `contains`, a tuple's element): a program's impl
// function in this file (local), the callee symbol of a function another
// unit lowers (sibling: another file's impl, or the instance of a std
// generic container's impl), or std's own function (std). All three nil
// is a tuple, whose lexicographic compare the builder writes
// (irtuplecompare.go).
type comparatorPick struct {
	local   *implItem
	sibling *ir.Symbol
	std     *stdFunc
}

// comparatorClass is how the comparator the builder chose for an element
// by its kind (sortComparator) stands to the checker's record of
// `Comparable.compare` at the element's type (recordedComparator).
type comparatorClass string

const (
	// comparatorAgrees: the record names the very function the kind
	// chose.
	comparatorAgrees comparatorClass = "the record's"
	// comparatorNoType: the element has no checker type where the builder
	// asks (kt nil), so there is no record to read.
	comparatorNoType comparatorClass = "no checker type"
)

// comparatorClasses is every class verifyComparator lets pass. Any other
// fails the lowering; TestIRGolden_RecordsMatchTheVM counts the distinct
// sites of each class that is not agreed, and maxComparatorSites holds
// each count to a maximum that only goes down.
var comparatorClasses = map[comparatorClass]bool{
	comparatorAgrees: true,
	comparatorNoType: false,
}

// recordedComparator is the comparator the checker's record of
// `Comparable.compare(a, b)` at kt, the element's checker type, names
// (stdIfaceCallRecord): a tuple's structural compare, a program's impl
// function, the instance of a std generic container's impl at k, or std's
// own function. why says what is missing where the record names none.
func (bl *irScalarBuilder) recordedComparator(k kind, kt analysis.Type) (p comparatorPick, ok bool, why string) {
	g := bl.g
	c := g.stdIfaceCallRecord(stdComparable, "compare", 2, kt).Callee
	if c.Form == analysis.OperatorStructural {
		if k.tag != tagTuple {
			return p, false, "the record answers structurally, and the element is no tuple"
		}
		return p, true, ""
	}
	if c.Kind != analysis.CalleeImpl || isNilNode(c.Decl) {
		return p, false, fmt.Sprintf("the record names no impl (callee kind %d, form %d)", c.Kind, c.Form)
	}
	if og, it := g.recordedImplItem(c.Decl, nil, k); it != nil {
		if og == g {
			return comparatorPick{local: it}, true, ""
		}
		call := &ast.Call{Args: []ast.Node{nil, nil}}
		args := irQualArgs{temps: []ir.Temp{ir.NoTemp, ir.NoTemp}, kinds: []kind{k, k}, mobile: []bool{true, true}, ok: true}
		plan := bl.recordedItemPlan(call, args, og, it, "Comparable.compare")
		if plan == nil || plan.sym == nil {
			return p, false, "another unit's impl the record names has no plan"
		}
		return comparatorPick{sibling: plan.sym}, true, ""
	}
	if c.Std.IsZero() {
		return p, false, "the record names a program's impl no gen registered at the element"
	}
	if f := g.stdInsts.stdTemplateOf(c.Std); f != nil {
		inst := g.stdRecvInstance(f, "", k, kt, false)
		if inst == nil {
			return p, false, "std's generic impl the record names does not instantiate at the element"
		}
		return comparatorPick{sibling: inst.sym}, true, ""
	}
	if f := g.stdFuncByID(c.Std); f != nil {
		return comparatorPick{std: f}, true, ""
	}
	return p, false, "std's function the record names is in no index"
}

// verifyComparator holds, under substVerify, the comparator chosen for
// the element k by its kind (chosen) to the one the checker's record at
// kt names (recordedComparator), and counts the class of the pair at the
// site at in the comparator census. A pair of no listed class fails.
func (bl *irScalarBuilder) verifyComparator(at ast.Node, k kind, kt analysis.Type, chosen comparatorPick) {
	g := bl.g
	if !substVerify || at == nil || g.srcFA() == nil {
		return
	}
	line, col := nodePos(at)
	class := comparatorAgrees
	if kt == nil {
		class = comparatorNoType
	} else {
		rec, ok, why := bl.recordedComparator(k, kt)
		switch {
		case !ok:
			g.calleeMismatch(line, col, fmt.Sprintf("the comparator of %s at %s: %s", k.nomi(), kt, why))
			return
		case rec != chosen:
			g.calleeMismatch(line, col, fmt.Sprintf("the comparator of %s at %s: the kind picks %s, and the record names %s",
				k.nomi(), kt, chosen.describe(), rec.describe()))
			return
		}
	}
	if _, listed := comparatorClasses[class]; !listed {
		g.calleeMismatch(line, col, fmt.Sprintf("the comparator of %s is %q, which no class lists", k.nomi(), class))
		return
	}
	comparatorCensus.note(g, string(class), line, col)
}

// describe names p in a verifyComparator failure.
func (p comparatorPick) describe() string {
	switch {
	case p.local != nil:
		return "this file's impl of " + p.local.name
	case p.sibling != nil:
		return "the symbol " + p.sibling.String()
	case p.std != nil:
		return "std's " + p.std.key
	}
	return "a tuple's compare"
}
