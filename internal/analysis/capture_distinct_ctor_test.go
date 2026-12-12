package analysis_test

import (
	"strings"
	"testing"
)

// A capture of a distinct type's call form is a function, as a capture of a
// variant's is (spec §7 *Constructors as Function Values*): `&Id(&1)` is
// the constructor `Id` is. A subtype and a type with a rule have no
// constructor function, and their capture is the error their name as a
// function value is.

const captureCtorDecls = `type Id Int end

type Pair (Int, String) end

type Ids List<Int> end

type Wrap<T> T end

subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

type Percent Int
    when fn n -> n <= 100
end

type UserId PositiveInt end

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

fn id(i: Id) -> Int
    Id(n) = i
    n
end

`

func TestCapture_ADistinctTypesCallFormIsAFunction(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"a callback", "    ids = Iter.map([1, 2], &Id(&1)) |> Iter.to_list()\n    Iter.sum(Iter.map(ids, id))"},
		{"a piped callback", "    [1, 2] |> Iter.map(&Id(&1)) |> Iter.map(id) |> Iter.sum()"},
		{"an annotated binding", "    f: (Int) -> Id = &Id(&1)\n    id(f(3))"},
		{"a binding with no type written", "    f = &Id(&1)\n    id(f(3))"},
		{"an argument of function type", "    Option.map(Some(7), &Id(&1)) |> Option.map(id) |> Option.with_default(0)"},
		{"a tuple's first element left open", "    pairs = Iter.map([1, 2], &Pair(&1, \"x\")) |> Iter.to_list()\n    List.length(pairs)"},
		{"a tuple's second element left open", "    pairs = Iter.map([\"a\"], &Pair(1, &1)) |> Iter.to_list()\n    List.length(pairs)"},
		{"both of a tuple's elements", "    f = &Pair(&1, &2)\n    f(1, \"x\").first"},
		{"a tuple given whole", "    pairs = Iter.map([(1, \"x\")], &Pair(&1)) |> Iter.to_list()\n    List.length(pairs)"},
		{"a type over a list", "    all = Iter.map([[1], [2]], &Ids(&1)) |> Iter.to_list()\n    List.length(all)"},
		{"a generic type", "    all = Iter.map([\"a\", \"b\"], &Wrap(&1)) |> Iter.to_list()\n    List.length(all)"},
		{"a body that is no partial", "    ids = Iter.map([1, 2], &Id(&1 + 1)) |> Iter.to_list()\n    List.length(ids)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(captureCtorDecls + "fn f() -> Int\n" + tc.body + "\nend\n")
			if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
				t.Fatalf("the checker rejects this, and the capture of a distinct type's call form is a function: %v", errs)
			}
		})
	}
}

func TestCapture_ATypeWithARuleHasNoConstructorFunction(t *testing.T) {
	for _, tc := range []struct{ name, body, want, help string }{
		{"a subtype", "    Iter.map([1, 2], &Port(&1)) |> Iter.count()",
			"`Port` is a subtype and has no constructor function: its call form `Port(...)` takes only a literal",
			"to check values when the program runs, pass `Port.option_from`, a `(Int) -> Option<Port>`"},
		{"a validated type", "    Iter.map([1, 2], &Percent(&1)) |> Iter.count()",
			"`Percent` is a validated type and has no constructor function: its call form `Percent(...)` takes only a literal",
			"to check values when the program runs, pass `Percent.option_from`, a `(Int) -> Option<Percent>`"},
		{"a type over a subtype", "    Iter.map([1, 2], &UserId(&1)) |> Iter.count()",
			"has no constructor function: its call form `UserId(...)` takes only a literal",
			"to check values when the program runs, pass `UserId.option_from`, a `(Int) -> Option<UserId>`"},
		{"a subtype of a tuple from its elements", "    Iter.map([1, 2], &Asc(&1, 9)) |> Iter.count()",
			"`Asc` is a subtype and has no constructor function: its call form `Asc(...)` takes only a literal",
			"to check values when the program runs, pass `Asc.option_from`, a `((Int, Int)) -> Option<Asc>`"},
		{"a binding", "    f = &Port(&1)\n    0",
			"`Port` is a subtype and has no constructor function: its call form `Port(...)` takes only a literal",
			"to check values when the program runs, pass `Port.option_from`, a `(Int) -> Option<Port>`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(captureCtorDecls + "fn f() -> Int\n" + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this, and the type's call form takes only a literal")
			}
			if len(errs) != 1 || !strings.Contains(errs[0].Message, tc.want) {
				t.Fatalf("want the one error %q, got %v", tc.want, errs)
			}
			if got := strings.Join(errs[0].Hints, "\n"); got != tc.help {
				t.Fatalf("help = %q, want %q", got, tc.help)
			}
		})
	}
}
