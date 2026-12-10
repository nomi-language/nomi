package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// The population that must keep analyzing clean, driven through the same
// pipeline: three `Add` impls for one receiver at three different right-hand
// types — the shape `std/calendar` ships eleven of, per receiver, for four
// receivers.
func TestBuildProject_OperatorLadderAtDistinctRightHandTypesStillAnalyzes(t *testing.T) {
	errs := buildProjectExpectingErrors(t, `
type Meters Int end
type Feet Int end
type Yards Int end

fn meters_value(m: Meters) -> Int
  Meters(n) = m
  n
end

impl Add<Meters, Meters> for Meters
  fn add(lhs: Meters, rhs: Meters) -> Meters
    Meters(meters_value(lhs) + meters_value(rhs))
  end
end

impl Add<Feet, Meters> for Meters
  fn add(lhs: Meters, rhs: Feet) -> Meters
    Feet(f) = rhs
    Meters(meters_value(lhs) + f)
  end
end

impl Add<Yards, Meters> for Meters
  fn add(lhs: Meters, rhs: Yards) -> Meters
    Yards(y) = rhs
    Meters(meters_value(lhs) + y)
  end
end

fn main()
  Unit
end
`, nil)
	for _, e := range errs {
		if e.Code == analysis.UnusedBindingCode {
			continue
		}
		t.Errorf("the three-rung `Add` ladder produced a diagnostic: %s", e.Message)
	}
}

// TestBuildProject_OutInBoundPositionStillSolves: a type parameter only a
// bound and the result name (`Out` in `where L: Add<R, Out>`) is solved from
// the subject's impl of the bound. `tests/12-derives-and-standard-interfaces/
// add_test.nomi` writes the `plus` shape below.
//
// # THE CALL SITE IS THE CORPUS'S SHAPE, AND FINDING THAT OUT COST TWO A/B RUNS
//
// Two earlier drafts of this fixture FAILED, and neither failure was this change.
// Both were run through binaries built with and without this change
// on the same file, and both report the same message on both sides, byte
// for byte:
//
//	score_value(plus(Score(2), Bonus(3)))   argument 1: expected Score, got Int
//	fn demo() -> Int { total: Score = plus(Day(20), Days(2)) … }
//	                                        type mismatch: expected Day, got Int
//
// The measured discriminator is not the annotation and not the operand types: the
// SAME declarations, the SAME call and the SAME annotation solve inside a `test`
// body and do not inside `fn main`. That is a pre-existing inference limit with
// nothing to do with impl coherence, recorded because a reader who writes the
// `fn main` form would otherwise read this test as promising it works, and
// because `add_test.nomi` — the corpus file that pins this behavior — happens to
// use the `test` form for all six of its call sites, so the limit is invisible
// from there.
func TestBuildProject_OutInBoundPositionStillSolves(t *testing.T) {
	errs := buildProjectExpectingErrors(t, `
type Day Int end
type Days Int end

fn day_value(d: Day) -> Int
  Day(n) = d
  n
end

fn days_value(d: Days) -> Int
  Days(n) = d
  n
end

impl Add<Days, Day> for Day
  fn add(lhs: Day, rhs: Days) -> Day
    Day(day_value(lhs) + days_value(rhs))
  end
end

fn plus<L, R, Out>(lhs: L, rhs: R) -> Out where L: Add<R, Out>
  lhs + rhs
end

test "bound position Out solves"
  later: Day = plus(Day(20), Days(2))
  assert day_value(later) == 22
end
`, nil)
	for _, e := range errs {
		if e.Code == analysis.UnusedBindingCode {
			continue
		}
		t.Errorf("`Out` in BOUND position stopped solving; the coherence-key change was supposed "+
			"to touch impl identity only: %s", e.Message)
	}
}
