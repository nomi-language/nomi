package analysis

import (
	"fmt"
	"strings"
	"testing"
)

// Each arm of a `case` is asked over the arms above it whether it can run,
// so a `case` of n arms costs on the order of n² rows and constructors
// looked at. The counter (coverageWork) panics past the bound, so work that
// grows faster fails at once.
func TestCoverage_CostGrowsWithTheSquareOfTheArms(t *testing.T) {
	if !workCounting {
		runCountingBuild(t, "analysisworkcount", "TestCoverage_CostGrowsWithTheSquareOfTheArms")
		return
	}
	lines := func(n int, format string) string {
		var b strings.Builder
		for i := range n {
			fmt.Fprintf(&b, format, i)
		}
		return b.String()
	}
	for _, tc := range []struct {
		name string
		src  func(n int) string
	}{
		{"integers", func(n int) string {
			return "fn f(n: Int) -> Int\n  case n\n" + lines(n, "    %d -> 1\n") + "    _ -> 0\n  end\nend\n"
		}},
		{"strings", func(n int) string {
			return "fn f(s: String) -> Int\n  case s\n" + lines(n, "    \"k%d\" -> 1\n") + "    _ -> 0\n  end\nend\n"
		}},
		{"variants", func(n int) string {
			return "enum E\n" + lines(n, "  V%d Int\n") + "end\nfn f(e: E) -> Int\n  case e\n" + lines(n, "    .V%d(n) -> n\n") + "  end\nend\n"
		}},
		{"pairs", func(n int) string {
			return "enum Side\n  L Int\n  R\nend\nfn f(a: Int, b: Side) -> Int\n  case (a, b)\n" + lines(n, "    (%d, .L(_)) -> 1\n") + "    _ -> 0\n  end\nend\n"
		}},
		{"alternatives", func(n int) string {
			return "fn f(n: Int) -> Int\n  case n\n    0" + strings.TrimPrefix(lines(n, " or %d"), " or 0") + " -> 1\n    _ -> 0\n  end\nend\n"
		}},
	} {
		for _, n := range []int{50, 100, 400} {
			func() {
				defer func() {
					if r := recover(); r != nil {
						t.Fatalf("%d %s: %v; the bound is 8·n² + 2000", n, tc.name, r)
					}
				}()
				coverageWork.reset(8*n*n + 2000)
				_, errs := checkSourceWithModules(t, tc.src(n), nil)
				if len(errs) > 0 {
					t.Fatalf("%d %s: %v", n, tc.name, errs[0])
				}
			}()
			if coverageWork.read() == 0 {
				t.Fatalf("%d %s: no work counted, so the counter is not wired", n, tc.name)
			}
			t.Logf("%d %s: %d steps, %.2f·n²", n, tc.name, coverageWork.read(), float64(coverageWork.read())/float64(n*n))
		}
	}
	coverageWork.reset(0)
}
