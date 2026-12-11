package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// undeterminedErrors is the "not determined" errors in errs.
func undeterminedErrors(errs []analysis.TypeError) []analysis.TypeError {
	var out []analysis.TypeError
	for _, e := range errs {
		if strings.Contains(e.Message, "not determined") {
			out = append(out, e)
		}
	}
	return out
}

func describeErrors(errs []analysis.TypeError) string {
	msgs := make([]string, len(errs))
	for i, e := range errs {
		msgs[i] = fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message)
	}
	return strings.Join(msgs, "\n  ")
}

// A generic call whose callee makes values of a type argument that nothing
// fixes is an error at the argument that carries it: the empty literal when
// there is one, as the thing to annotate.
func TestUndeterminedTypeArgs_Rejected(t *testing.T) {
	cases := []struct {
		name, body string
		want       string
		col        int
	}{
		{"collect over an empty list", "dbg Result.collect([])",
			"the element type of `[]` is not determined: annotate it, as in `xs: List<Result<T, E>> = []` with T and E filled in, or pass a typed value", 22},
		{"collect over an empty list of options", "dbg Option.collect([])",
			"the element type of `[]` is not determined: annotate it, as in `xs: List<Option<T>> = []` with T filled in", 22},
		{"to_map over an empty list", "dbg Iter.to_map([])",
			"the element type of `[]` is not determined: annotate it, as in `xs: List<(K, V)> = []` with K and V filled in", 19},
		{"an empty vector literal", "dbg Option.collect(Vector[])",
			"the element type of `Vector[]` is not determined: annotate it, as in `xs: Vector<Option<T>> = Vector[]`", 22},
		{"a lambda over an empty list's element", "dbg Iter.map([], fn x -> x)",
			"the element type of `[]` is not determined: annotate it, as in `xs: List<T> = []` with T filled in", 16},
		{"None where T is free", "dbg Option.collect([None])",
			"the type argument T of `Option.collect` is not determined: annotate the value passed in, or give the call its type arguments, as in `Option.collect<T>(…)`", 22},
		{"Err whose Ok type is free", "dbg Result.collect([Err(1)])",
			"the type argument T of `Result.collect` is not determined", 22},
		{"Ok whose error type is collected", "dbg Result.partition([Ok(1)])",
			"the type argument E of `Result.partition` is not determined", 24},
		{"a pipe", "[] |> Option.collect() |> dbg",
			"the element type of `[]` is not determined", 3},
		{"inside an assert", "assert Iter.count(Iter.to_map([])) == 0",
			"the element type of `[]` is not determined", 33},
		// Summable's empty_sum() makes a T with no element in hand.
		{"sum over an empty list", "dbg Iter.sum([]) == Iter.sum([])",
			"the element type of `[]` is not determined: annotate it, as in `xs: List<T> = []` with T filled in", 16},
		{"sum over an empty set literal", "dbg Iter.sum(Set[])",
			"the element type of `Set[]` is not determined: annotate it, as in `xs: Set<T> = Set[]`", 16},
		{"sum over a call's empty set", "dbg Iter.sum(Set.union(Set[], Set[]))",
			"the type argument T of `Iter.sum` is not determined: annotate the value passed in, or give the call its type arguments, as in `Iter.sum<T>(…)`", 16},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			src := "test \"t\"\n  " + tc.body + "\n  assert True\nend\n"
			errs := checkWithStdlib(src)
			got := undeterminedErrors(errs)
			if len(got) != 1 {
				t.Fatalf("want one undetermined error, got:\n  %s", describeErrors(errs))
			}
			if !strings.Contains(got[0].Message, tc.want) {
				t.Fatalf("message = %q, want it to contain %q", got[0].Message, tc.want)
			}
			if got[0].Line != 2 || got[0].Col != tc.col {
				t.Fatalf("at %d:%d, want 2:%d", got[0].Line, got[0].Col, tc.col)
			}
		})
	}
}

// What runs today stays accepted: an unsolved variable no value has, an
// element of an empty collection or the variant a value is not.
func TestUndeterminedTypeArgs_Accepted(t *testing.T) {
	bodies := []string{
		"dbg []",
		"dbg [[]]",
		"dbg ([], 1)",
		"dbg Set[]",
		"dbg None",
		"dbg Ok(1)",
		"dbg Err(\"x\")",
		"dbg Some(None)",
		"dbg [None]",
		"dbg [] == []",
		"dbg Ok(1) == Ok(1)",
		"dbg Iter.to_list([])",
		"[] |> Iter.to_list() |> dbg",
		"dbg Iter.count([])",
		"dbg Iter.count([None])",
		"dbg Iter.to_list([None])",
		"dbg Iter.to_set([])",
		"dbg Iter.to_vector([])",
		"dbg List.first([])",
		"dbg List.first([[]])",
		"dbg Vector[]",
		"dbg Vector.length(Vector[])",
		"dbg List.concat([], [1])",
		"dbg Result.map(Ok(3), fn x -> x + 1)",
		"dbg Result.collect([Ok(1)])",
		"dbg Result.collect([Ok(1), Err(\"e\")])",
		"dbg Option.values([Some(1)])",
		"dbg Iter.map([], fn x -> x + 1)",
		"dbg Iter.flatten([[1], []])",
		"dbg Option.values<Int>([])",
		// A lazy adapter passes inner elements on and makes none.
		"dbg Option.values([])",
		"dbg Option.values([None])",
		"dbg Iter.flatten([])",
		"dbg Iter.flatten([[]])",
		// Comparable's functions take the elements, so an empty input calls none.
		"dbg Iter.max([])",
		"dbg Iter.min([])",
		"dbg Iter.max([]) == Iter.max([])",
		"dbg Iter.sort([]) == []",
		"dbg Set[] == Set[]",
		"dbg Iter.to_set([]) == Iter.to_set([])",
		// The element of [[]] is a List, whose empty_sum() is [].
		"dbg Iter.sum([[]]) == []",
		"dbg Iter.sum([]) == 0",
		"dbg Iter.sum<Int>([])",
		"xs: List<Int> = []\n  dbg Iter.sum(xs)",
		"xs: List<Option<Int>> = []\n  dbg Option.values(xs)",
	}
	for _, body := range bodies {
		t.Run(body, func(t *testing.T) {
			src := "fn main()\n  " + body + "\n  Unit\nend\n"
			expectNoErrorsT(t, checkWithStdlib(src))
		})
	}
}

// A later statement may fix what a call left open, so the rule is applied
// once every body is checked.
func TestUndeterminedTypeArgs_FixedByALaterUse(t *testing.T) {
	src := `fn main()
  r = (Option.collect([None]), 1)
  s: (Option<List<Int>>, Int) = r
  dbg s
  Unit
end
`
	expectNoErrorsT(t, checkWithStdlib(src))
}

// A binding that already says its type is not determined is the one error.
func TestUndeterminedTypeArgs_BindingErrorIsNotRepeated(t *testing.T) {
	src := `fn main()
  xs = Option.values([])
  dbg xs
  Unit
end
`
	errs := checkWithStdlib(src)
	expectErrorContaining(t, errs, "binding 'xs' type is not locally determined")
	if got := undeterminedErrors(errs); len(got) != 0 {
		t.Fatalf("the binding error is repeated at the call:\n  %s", describeErrors(got))
	}
}

// A `!` or `?` makes a value of the payload type, and a callee whose result
// is the type argument itself makes one too, so an empty literal there needs
// its element type even when the value is discarded or only printed.
func TestUndeterminedTypeArgs_ResultMakesAValue(t *testing.T) {
	const pick = "fn pick<T>(xs: List<T>) -> T\n  todo\nend\n\nfn f() -> Option<Int>\n  "
	cases := []struct {
		name, body, want string
	}{
		{"`must` over Vector.get of an empty vector, discarded", "_a = must Vector.get(Vector[], 0)", "the element type of `Vector[]` is not determined"},
		{"`!` bound to `_`", "_ = must Vector.get(Vector[], 0)", "the element type of `Vector[]` is not determined"},
		{"`must` over List.first of an empty list", "dbg must List.first([])", "the element type of `[]` is not determined"},
		{"`must` over Map.get of an empty map", "_a = must Map.get({}, 1)", "the element type of `{}` is not determined: annotate it, as in `xs: Map<Int, V> = {}`"},
		{"`!` on a pipe stage", "_a = Vector[] |> must Vector.get(0)", "the element type of `Vector[]` is not determined"},
		{"`?` over Vector.get of an empty vector", "_a = try Vector.get(Vector[], 0)", "the element type of `Vector[]` is not determined"},
		{"a callee returning T", "_a = pick([])", "the element type of `[]` is not determined"},
		{"`must` over None", "dbg must None", "the type this `must` unwraps to is not determined"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			errs := checkWithStdlib(pick + tc.body + "\n  None\nend\n")
			got := undeterminedErrors(errs)
			if len(got) != 1 || len(errs) != 1 {
				t.Fatalf("want one undetermined error and no other, got:\n  %s", describeErrors(errs))
			}
			if !strings.Contains(got[0].Message, tc.want) {
				t.Fatalf("message = %q, want it to contain %q", got[0].Message, tc.want)
			}
			if got[0].Line != 6 {
				t.Fatalf("at %d:%d, want line 6", got[0].Line, got[0].Col)
			}
		})
	}

	accepted := []string{
		"_a = Vector.get(Vector[], 0)",
		"x: Int = must Vector.get(Vector[], 0)\n  dbg x",
		"dbg must Vector.get(Vector[], 0) + 1",
		"x: Int = try List.first([])\n  dbg x",
		"dbg pick([]) == 1",
		"_a = must Vector.get<Int>(Vector[], 0)",
		// An interface's function returns its Out bare, and the impl the
		// arguments select fixes it.
		"dbg Divide.divide(1.0, 2.0)",
		"9 |> Divide.divide(2) |> dbg",
		"dbg Add.add(1, 2)",
		"1 |> Add.add(2) |> dbg",
		"dbg Multiply.multiply(3, 4)",
		"3 |> Multiply.multiply(4) |> dbg",
		"_ = Divide.divide(20, 4)",
	}
	for _, body := range accepted {
		t.Run(body, func(t *testing.T) {
			expectNoErrorsT(t, checkWithStdlib(pick+body+"\n  None\nend\n"))
		})
	}
}
