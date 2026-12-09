package analysis_test

import (
	"fmt"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// A subtype's value is its base's, so an operator on a subtype of a tuple
// is answered as the tuple's is, by shape (spec §5 *Equality and Ordering
// Semantics*): `==`, `!=` and the orderings each have a record, which the
// builder lowers. A comparison with no record does not lower.
func TestOperatorForm_ASubtypeOfATupleComparesAsItsTuple(t *testing.T) {
	fa, errs := checkEntry(t, `subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

subtype Named (String, PositiveInt)
    when fn p -> p.first != ""
end

subtype Tight Asc
    when fn p -> p.second - p.first < 10
end

fn eq?(a: Asc, b: Asc) -> Bool
    a == b
end

fn ne?(a: Asc, b: Asc) -> Bool
    a != b
end

fn lt?(a: Asc, b: Asc) -> Bool
    a < b
end

fn mixed?(a: Asc, b: (Int, Int)) -> Bool
    a == b
end

fn named?(a: Named, b: Named) -> Bool
    a == b
end

fn chain?(a: Tight, b: Tight) -> Bool
    a >= b
end
`)
	if len(errs) > 0 {
		t.Fatalf("the checker rejects this source: %v", errs)
	}
	got := map[string]analysis.OperatorForm{}
	for n, use := range fa.Operators {
		b, ok := n.(*ast.Binary)
		if !ok || b.Line < 13 || use == nil {
			// The rules' own comparisons, over Ints and Strings.
			continue
		}
		got[fmt.Sprintf("line %d %s", b.Line, b.Op)] = use.Form
	}
	for _, op := range []string{"line 14 ==", "line 18 !=", "line 22 <", "line 26 ==", "line 30 ==", "line 34 >="} {
		if got[op] != analysis.OperatorStructural {
			t.Errorf("%s: form %d, want OperatorStructural (all: %v)", op, got[op], got)
		}
	}
}
