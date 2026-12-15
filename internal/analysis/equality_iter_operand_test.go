package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/parser"
)

// An Iter has no equality on either side of `==` or `!=` (spec §5
// *Equality*). A List meets an Iter where the comparison unifies its
// operands, so `list == Iter.map(xs, f)` compared an Iter the IR builder
// cannot compare; it is rejected as `Iter.map(xs, f) == list` is, inside a
// tuple and inside `assert` too. Where each operand is a List or an Iter,
// the fix collects each Iter with `Iter.to_list`, and the fixed program
// checks.
func TestEquality_AnIterOperandIsRejectedOnEitherSide(t *testing.T) {
	const iterOnly = "`%s` cannot compare `Iter<Int>`: an Iter has no equality; collect it into a list with `Iter.to_list` to compare its elements"
	cases := []struct {
		name, stmt, msg, fixed string
	}{
		{"list == iter", "dbg list == Iter.map(list, double)", fmt.Sprintf(iterOnly, "=="),
			"dbg list == Iter.to_list(Iter.map(list, double))"},
		{"iter == list", "dbg Iter.map(list, double) == list", fmt.Sprintf(iterOnly, "=="),
			"dbg Iter.to_list(Iter.map(list, double)) == list"},
		{"list != iter", "dbg list != Iter.map(list, double)", fmt.Sprintf(iterOnly, "!="),
			"dbg list != Iter.to_list(Iter.map(list, double))"},
		{"iter == iter", "dbg Iter.map(list, double) == Iter.map(list, double)", fmt.Sprintf(iterOnly, "=="),
			"dbg Iter.to_list(Iter.map(list, double)) == Iter.to_list(Iter.map(list, double))"},
		{"assert", "assert list == Iter.map(list, double)", fmt.Sprintf(iterOnly, "=="),
			"assert list == Iter.to_list(Iter.map(list, double))"},
		{"tuple", "dbg (1, list) == (1, Iter.map(list, double))",
			"`==` cannot compare `(Int, Iter<Int>)`: it holds `Iter<Int>`, and an Iter has no equality; collect it into a list with `Iter.to_list` to compare its elements", ""},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			// An assertion is a test's statement.
			head := "fn main()"
			if strings.HasPrefix(tc.stmt, "assert") {
				head = `test "equal"`
			}
			prefix := "fn double(n: Int) -> Int\n    n * 2\nend\n\n" + head + "\n    list = [1, 2]\n    "
			src := prefix + tc.stmt + "\nend\n"
			_, _, errs := checkSourceAsWrittenWithStdlib(src)
			var found *analysis.TypeError
			for i, e := range errs {
				if e.Message == tc.msg {
					found = &errs[i]
				}
			}
			if found == nil {
				t.Fatalf("the comparison is admitted, or rejected with another message: %v", errs)
			}
			if found.Line != 7 {
				t.Errorf("the error is at line %d, not the comparison's line 7", found.Line)
			}
			if tc.fixed == "" {
				if found.Fix != nil {
					t.Errorf("an operand that is not a List or an Iter has a fix: %+v", found.Fix)
				}
				return
			}
			if found.Fix == nil {
				t.Fatalf("the error has no fix")
			}
			want := prefix + tc.fixed + "\nend\n"
			got := parser.ApplyEdits(src, found.Fix.Edits)
			if got != want {
				t.Fatalf("the fix writes\n%s\nwant\n%s", got, want)
			}
			_, _, errs = checkSourceAsWrittenWithStdlib(got)
			expectNoStdlibErrors(t, errs)
		})
	}
}

// The neighbors keep their answers: two collections of different kinds
// are a type mismatch, and a List against a List, or an interface value
// against a value of a type that implements it, compares.
func TestEquality_CollectionNeighborsOfAnIter(t *testing.T) {
	for _, tc := range []struct{ stmt, msg string }{
		{"dbg list == Vector[1, 2]", "equality type mismatch: List<Int> vs Vector<Int>"},
		{"dbg Set[1, 2] == list", "equality type mismatch: Set<Int> vs List<Int>"},
		{"dbg list == [1, 2]", ""},
		{"dbg shown == 1", ""},
	} {
		src := "fn main()\n    list = [1, 2]\n    shown: Display = 1\n    dbg list\n    dbg shown\n    " + tc.stmt + "\nend\n"
		_, _, errs := checkSourceAsWrittenWithStdlib(src)
		if tc.msg == "" {
			expectNoStdlibErrors(t, errs)
			continue
		}
		found := false
		for _, e := range errs {
			found = found || e.Message == tc.msg
		}
		if !found {
			t.Errorf("%s: admitted, or rejected with another message: %v", tc.stmt, errs)
		}
	}
}
