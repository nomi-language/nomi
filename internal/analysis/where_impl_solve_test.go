package analysis

import (
	"strings"
	"testing"
)

// A type parameter only a `where` bound's arguments name is solved from the
// impl the bound's solved subject has, at a direct call and at a pipe stage:
// `Out` in `plus<L, R, Out>(...): Out where L: Combine<R, Out>` is Day for
// `L` Day and `R` Days, and Weeks for `R` Weeks. Before, it was read off the
// enclosing function's return type wherever the call sat, so in a Unit body
// the call was typed Unit.
func TestWhereBound_SolvesAParameterFromTheSubjectsImpl(t *testing.T) {
	const decls = `type Day Int end
type Days Int end
type Weeks Int end

interface Combine<Rhs, Out>
  fn combine(lhs: self, rhs: Rhs) -> Out
end

impl Combine<Days, Day> for Day
  fn combine(lhs: Day, rhs: Days) -> Day
    lhs
  end
end

impl Combine<Weeks, Weeks> for Day
  fn combine(lhs: Day, rhs: Weeks) -> Weeks
    rhs
  end
end

fn plus<L, R, Out>(lhs: L, rhs: R) -> Out where L: Combine<R, Out>
  Combine.combine(lhs, rhs)
end

fn day(d: Day) -> Int
  Day(n) = d
  n
end

fn weeks(w: Weeks) -> Int
  Weeks(n) = w
  n
end
`
	rows := []struct {
		name, body, want string
	}{
		{"a direct call in a Unit body", "fn f()\n  x = plus(Day(1), Days(2))\n  _ = day(x)\nend\n", ""},
		{"the other impl, chosen by the right operand", "fn f()\n  x = plus(Day(1), Weeks(2))\n  _ = weeks(x)\nend\n", ""},
		{"a pipe stage", "fn f()\n  x = Day(1) |> plus(Days(2))\n  _ = day(x)\nend\n", ""},
		{"the solved result used at another type", "fn f() -> Int\n  s: String = plus(Day(1), Days(2))\n  String.length(s)\nend\n",
			"expected String, got Day"},
	}
	for _, r := range rows {
		t.Run(r.name, func(t *testing.T) {
			got := strings.Join(errorTexts(t, decls+r.body), "\n")
			if r.want == "" {
				if got != "" {
					t.Fatalf("want accepted, got:\n%s", got)
				}
				return
			}
			if !strings.Contains(got, r.want) {
				t.Fatalf("want an error containing %q, got:\n%s", r.want, got)
			}
		})
	}
}
