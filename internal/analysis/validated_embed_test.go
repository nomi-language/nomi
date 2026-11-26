package analysis_test

import (
	"slices"
	"strings"
	"testing"
)

// A validated type an enum embeds is built through the enum's name,
// `Amount.Percent(50)`, as it is through its own (spec §4 *Embedded
// Types*, *Validated types*): the argument is a literal recorded for the
// check of the rule, a value already checked, or an error naming
// `try_from`, prefix or piped.

const validatedEmbedDecls = `type Percent Int when fn n -> n >= 0 and n <= 100

type UserId PositiveInt

type Ordered (Int, Int) when fn p -> p.first <= p.second

type Short List<Int> when fn xs -> List.length(xs) < 3

enum Amount
    embeds Percent
    embeds UserId
    embeds Ordered
    embeds Short
    Flat(Int)
end

`

func TestValidatedEmbed_ALiteralIsRecordedForItsRule(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		types      []string
	}{
		{"a literal", "_a = Amount.Percent(50)", []string{"Percent"}},
		{"a piped literal", "_a = 50 |> Amount.Percent()", []string{"Percent"}},
		{"a literal of a type over a subtype", "_a = Amount.UserId(5)", []string{"UserId"}},
		{"a tuple", "_a = Amount.Ordered((1, 2))", []string{"Ordered"}},
		{"a tuple's elements", "_a = Amount.Ordered(1, 2)", []string{"Ordered"}},
		{"a list", "_a = Amount.Short([1, 2])", []string{"Short"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(validatedEmbedDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedLiterals(t, fa); strings.Join(got, ", ") != strings.Join(tc.types, ", ") {
				t.Fatalf("recorded literals of %q, want %q", got, tc.types)
			}
		})
	}
	// A value of the subtype a `type` with no rule of its own wraps is
	// checked already.
	fa, errs := checkSubtypeLits(validatedEmbedDecls + "fn f(p: PositiveInt) -> (Amount, Amount)\n    (Amount.UserId(p), p |> Amount.UserId())\nend\n")
	if len(errs) != 0 {
		t.Fatalf("the checker rejects a PositiveInt given to Amount.UserId: %v", errs)
	}
	if got := recordedLiterals(t, fa); len(got) != 0 {
		t.Fatalf("recorded literals of %q, want none", got)
	}
}

func TestValidatedEmbed_AComputedValueIsRefused(t *testing.T) {
	const percent = "Amount.Percent(...) takes a literal: Percent is a validated type, and an Int computed when the program runs may not satisfy its rule `fn n -> n >= 0 and n <= 100`"
	for _, tc := range []struct{ name, src, want, help string }{
		{"a computed Int", "fn f(n: Int) -> Amount\n    Amount.Percent(n)\nend\n", percent,
			"check the value with `Percent.try_from(n)`, an `Option<Percent>`"},
		{"a piped Int", "fn f(n: Int) -> Amount\n    n |> Amount.Percent()\nend\n", percent,
			"check the value with `Percent.try_from(n)`, an `Option<Percent>`"},
		{"an Int given to a type over a subtype", "fn f(n: Int) -> Amount\n    Amount.UserId(n)\nend\n",
			"Amount.UserId(...) takes a literal or a PositiveInt: UserId wraps the subtype PositiveInt, and an Int computed when the program runs may not be one",
			"check the value with `UserId.try_from(n)`, an `Option<UserId>`"},
		{"a tuple with a computed element", "fn f(n: Int) -> Amount\n    Amount.Ordered((1, n))\nend\n",
			"Amount.Ordered(...) takes a literal: Ordered is a validated type, and a value computed when the program runs may not satisfy its rule `fn p -> p.first <= p.second`",
			"check the value with `Ordered.try_from((1, n))`, an `Option<Ordered>`"},
		{"a computed element", "fn f(n: Int) -> Amount\n    Amount.Ordered(1, n)\nend\n",
			"Ordered is a validated type: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not",
			"build an Ordered from values known only when the program runs with `Ordered.try_from(...)`, an `Option<Ordered>`, which checks `fn p -> p.first <= p.second`"},
		{"a computed tuple", "fn f(t: (Int, Int)) -> Amount\n    Amount.Ordered(t)\nend\n",
			"Amount.Ordered(...) takes a literal: Ordered is a validated type, and a (Int, Int) computed when the program runs may not satisfy its rule `fn p -> p.first <= p.second`",
			"check the value with `Ordered.try_from(t)`, an `Option<Ordered>`"},
		{"a piped tuple", "fn f(t: (Int, Int)) -> Amount\n    t |> Amount.Ordered()\nend\n",
			"Amount.Ordered(...) takes a literal: Ordered is a validated type, and a (Int, Int) computed when the program runs may not satisfy its rule `fn p -> p.first <= p.second`",
			"check the value with `Ordered.try_from(t)`, an `Option<Ordered>`"},
		{"a computed list", "fn f(xs: List<Int>) -> Amount\n    Amount.Short(xs)\nend\n",
			"Amount.Short(...) takes a literal: Short is a validated type, and a List<Int> computed when the program runs may not satisfy its rule `fn xs -> List.length(xs) < 3`",
			"check the value with `Short.try_from(xs)`, an `Option<Short>`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(validatedEmbedDecls + tc.src)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
			if !slices.Contains(errs[0].Hints, tc.help) {
				t.Errorf("help %q, want it to hold %q", errs[0].Hints, tc.help)
			}
			if got := recordedLiterals(t, fa); len(got) != 0 {
				t.Errorf("recorded literals of %q, want none", got)
			}
		})
	}
}
