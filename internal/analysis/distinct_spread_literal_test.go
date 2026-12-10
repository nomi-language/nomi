package analysis_test

import (
	"testing"
)

// Where a `type` over a list, vector, set or map is expected, the unnamed
// literal builds it (spec §4 *Distinct Types Over Tuples and Maps*), and a
// literal with spreads is one, wherever its spreads stand (§3 *Spreads*).
func TestDistinctLiteral_AnUnnamedLiteralWithSpreadsIsAccepted(t *testing.T) {
	const decls = `type Ids List<Int> end

type Path Vector<Int> end

type Tags Set<String> end

type Kvs Map<String, Int> end

type Full NonEmptyList<Int> end

`
	for _, form := range []string{
		"Ids = [9, ..xs]",
		"Ids = [..xs, 9]",
		"Ids = [..xs, ..ys]",
		"Ids = [0, ..xs, 5, ..ys, 9]",
		"Path = [..v, 9]",
		"Path = [9, ..v]",
		"Path = [0, ..v, 9]",
		"Path = [..v, ..xs]",
		`Tags = [..s, "b"]`,
		`Tags = ["b", ..s]`,
		"Tags = [..s, ..s]",
		`Kvs = {..m, "b" => 2}`,
		`Kvs = {"b" => 2, ..m}`,
		"Kvs = {..m, ..m}",
		"Full = [..xs, 9]",
		"Full = [0, ..xs, 9]",
	} {
		t.Run(form, func(t *testing.T) {
			_, errs := checkSubtypeLits(decls + "fn f(xs: List<Int>, ys: List<Int>, v: Vector<Int>, s: Set<String>, m: Map<String, Int>) -> Int\n" +
				"    _all = (xs, ys, v, s, m)\n    _r: " + form + "\n    0\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
		})
	}
}
