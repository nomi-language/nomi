package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// TestStdFuncOf_AProgramSearchesOncePerDeclaration holds that StdFuncOf
// keeps its answers for a program: the checks ask it of a call's callee at
// every call, and a search reads every std file the program reaches. A
// program that calls one std function and one of its own forty times each
// searches as often as one that calls each once.
func TestStdFuncOf_AProgramSearchesOncePerDeclaration(t *testing.T) {
	program := func(calls int) string {
		var b strings.Builder
		b.WriteString("fn twice(n: Int) -> Int\n    n * 2\nend\n\nfn main()\n")
		for i := range calls {
			b.WriteString("    a" + strings.Repeat("x", i) + " = Int.abs(twice(-3))\n")
			b.WriteString("    dbg a" + strings.Repeat("x", i) + "\n")
		}
		b.WriteString("end\n")
		return b.String()
	}
	searches := func(calls int) int64 {
		return analysis.StdFuncSearchesForTest(func() {
			if _, errs := checkEntry(t, program(calls)); len(errs) > 0 {
				t.Fatalf("the program does not check: %v", errs)
			}
		})
	}
	searches(1)
	one, forty := searches(1), searches(40)
	if one == 0 {
		t.Fatal("no search counted: the counter is not reached")
	}
	if forty != one {
		t.Fatalf("forty calls searched the std files %d times, one call %d; want the same", forty, one)
	}
}
