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
// `option_from`, prefix or piped.

const validatedEmbedDecls = `type Percent Int
    when fn n -> n >= 0 and n <= 100
end

type UserId PositiveInt end

type Ordered (Int, Int)
    when fn p -> p.first <= p.second
end

type Short List<Int>
    when fn xs -> List.length(xs) < 3
end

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
			"check the value with `Percent.option_from(n)`, an `Option<Percent>`"},
		{"a piped Int", "fn f(n: Int) -> Amount\n    n |> Amount.Percent()\nend\n", percent,
			"check the value with `Percent.option_from(n)`, an `Option<Percent>`"},
		{"an Int given to a type over a subtype", "fn f(n: Int) -> Amount\n    Amount.UserId(n)\nend\n",
			"Amount.UserId(...) takes a literal or a PositiveInt: UserId wraps the subtype PositiveInt, and an Int computed when the program runs may not be one",
			"check the value with `UserId.option_from(n)`, an `Option<UserId>`"},
		{"a tuple with a computed element", "fn f(n: Int) -> Amount\n    Amount.Ordered((1, n))\nend\n",
			"Amount.Ordered(...) takes a literal: Ordered is a validated type, and a value computed when the program runs may not satisfy its rule `fn p -> p.first <= p.second`",
			"check the value with `Ordered.option_from((1, n))`, an `Option<Ordered>`"},
		{"a computed element", "fn f(n: Int) -> Amount\n    Amount.Ordered(1, n)\nend\n",
			"Ordered is a validated type: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not",
			"build an Ordered from values known only when the program runs with `Ordered.option_from(...)`, an `Option<Ordered>`, which checks `fn p -> p.first <= p.second`"},
		{"a computed tuple", "fn f(t: (Int, Int)) -> Amount\n    Amount.Ordered(t)\nend\n",
			"Amount.Ordered(...) takes a literal: Ordered is a validated type, and a (Int, Int) computed when the program runs may not satisfy its rule `fn p -> p.first <= p.second`",
			"check the value with `Ordered.option_from(t)`, an `Option<Ordered>`"},
		{"a piped tuple", "fn f(t: (Int, Int)) -> Amount\n    t |> Amount.Ordered()\nend\n",
			"Amount.Ordered(...) takes a literal: Ordered is a validated type, and a (Int, Int) computed when the program runs may not satisfy its rule `fn p -> p.first <= p.second`",
			"check the value with `Ordered.option_from(t)`, an `Option<Ordered>`"},
		{"a computed list", "fn f(xs: List<Int>) -> Amount\n    Amount.Short(xs)\nend\n",
			"Amount.Short(...) takes a literal: Short is a validated type, and a List<Int> computed when the program runs may not satisfy its rule `fn xs -> List.length(xs) < 3`",
			"check the value with `Short.option_from(xs)`, an `Option<Short>`"},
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

// The embedded spelling of a checked type's call form is no function, as
// the type's own name is none: named as a value, or called with an open
// `&N`, it would build the type from any value. Each is the one error, at
// the variant's name, with the help that names `option_from`.
func TestValidatedEmbed_TheCallFormIsNoFunction(t *testing.T) {
	msg := func(name string) string {
		return "`Amount." + name + "` builds " + map[string]string{"Percent": "a", "UserId": "a", "Ordered": "an"}[name] + " " + name +
			", a validated type, and has no constructor function: its call form `Amount." + name + "(...)` takes only a literal"
	}
	for _, tc := range []struct{ name, src, at, want, help string }{
		{"named as a value", "fn f(ns: List<Int>) -> List<Amount>\n    Iter.map(ns, Amount.Percent) |> Iter.to_list()\nend\n", "Percent)",
			msg("Percent"), "to check values when the program runs, pass `Percent.option_from`, a `(Int) -> Option<Percent>`"},
		{"a partial capture", "fn f(ns: List<Int>) -> List<Amount>\n    Iter.map(ns, &Amount.Percent(&1)) |> Iter.to_list()\nend\n", "Percent(&1)",
			msg("Percent"), "to check values when the program runs, pass `Percent.option_from`, a `(Int) -> Option<Percent>`"},
		{"bound to a name", "fn f() -> (Int) -> Amount\n    Amount.Percent\nend\n", "Percent\nend",
			msg("Percent"), "to check values when the program runs, pass `Percent.option_from`, a `(Int) -> Option<Percent>`"},
		{"a type over a subtype", "fn f(ns: List<PositiveInt>) -> List<Amount>\n    Iter.map(ns, Amount.UserId) |> Iter.to_list()\nend\n", "UserId)",
			msg("UserId"), "to check values when the program runs, pass `UserId.option_from`, a `(Int) -> Option<UserId>`"},
		{"a tuple's elements", "fn f() -> (Int, Int) -> Amount\n    &Amount.Ordered(&1, &2)\nend\n", "Ordered(&1",
			msg("Ordered"), "to check values when the program runs, pass `Ordered.option_from`, a `((Int, Int)) -> Option<Ordered>`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := validatedEmbedDecls + tc.src
			_, errs := checkSubtypeLits(src)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this, and the function builds the type unchecked; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want || strings.Join(errs[0].Hints, "\n") != tc.help {
				t.Fatalf("errors %v, want the one %q with the help %q", errs, tc.want, tc.help)
			}
			if line, col := sourcePos(t, src, tc.at); errs[0].Line != line || errs[0].Col != col {
				t.Errorf("reported at %d:%d, want %d:%d", errs[0].Line, errs[0].Col, line, col)
			}
		})
	}
}

// A variant that is a function of its payload stays one: a positional
// variant, and an embedded distinct with no rule in its chain.
func TestValidatedEmbed_AnUncheckedVariantStaysAFunction(t *testing.T) {
	_, errs := checkSubtypeLits("type Id Int end\n" +
		"\n" +
		"enum Key\n" +
		"    embeds Id\n" +
		"    Flat(Int)\n" +
		"end\n" +
		"\n" +
		"fn f(ns: List<Int>) -> (List<Key>, List<Key>, List<Key>)\n" +
		"    (Iter.map(ns, Key.Id) |> Iter.to_list(), Iter.map(ns, &Key.Id(&1)) |> Iter.to_list(), Iter.map(ns, Key.Flat) |> Iter.to_list())\n" +
		"end\n")
	if len(errs) != 0 {
		t.Fatalf("the checker rejects a variant with no rule as a function: %v", errs)
	}
}

// A validated struct an enum embeds is built through the enum's name as it
// is through its own: `Held.Span{...}`, `Held.Span({...})` and a
// dot-leading `.Span{...}` are literals of the struct, recorded for the
// check of its rule, and a computed field or record is the struct's error.

const validatedStructEmbedDecls = `struct Span
    low:  Int
    high: Int
    when fn s -> s.low <= s.high
end

enum Held
    embeds Span
    Plain(Int)
end

`

func TestValidatedEmbed_AStructsLiteralIsRecordedForItsRule(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"the literal", "_a = Held.Span{low: 1, high: 2}"},
		{"the call form on a literal", "_a = Held.Span({low: 1, high: 2})"},
		{"a dot-leading literal", "_a: Held = .Span{low: 1, high: 2}"},
		{"a dot-leading call form", "_a: Held = .Span({low: 1, high: 2})"},
		{"an element", "_a: List<Held> = [.Span{low: 1, high: 2}]"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(validatedStructEmbedDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedLiterals(t, fa); strings.Join(got, ", ") != "Span" {
				t.Fatalf("recorded literals of %q, want the one of Span: the literal builds a Span no rule checked", got)
			}
		})
	}
}

func TestValidatedEmbed_AStructsComputedPartIsRefused(t *testing.T) {
	const field = "Span is a validated struct: a literal of it is checked when the program is compiled, so each field is a literal, and `low` is not"
	const record = "Held.Span(...) takes a literal: Span is a validated struct, and a record computed when the program runs may not satisfy its rule"
	const fieldHelp = "build a Span from values known only when the program runs with `Span.option_from({...})`, an `Option<Span>`, which checks `fn s -> s.low <= s.high`"
	const recordHelp = "check the record with `Span.option_from(...)`, which is `Some` when it satisfies `fn s -> s.low <= s.high` and `None` when not"
	for _, tc := range []struct{ name, body, want, help string }{
		{"a computed field of the literal", "_a = Held.Span{low: n, high: 2}", field, fieldHelp},
		{"a computed field of the call form's literal", "_a = Held.Span({low: n, high: 2})", field, fieldHelp},
		{"a computed field of a dot-leading literal", "_a: Held = .Span{low: n, high: 2}", field, fieldHelp},
		{"a computed record", "_a = Held.Span(r)", record, recordHelp},
		{"a piped record", "_a = r |> Held.Span()", record, recordHelp},
		{"a computed record, dot-leading", "_a: Held = .Span(r)", record, recordHelp},
		{"a field left out", "_a = Held.Span{low: 1}", "missing field 'high' of Held.Span", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(validatedStructEmbedDecls + "fn f(n: Int, r: {low: Int, high: Int})\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this, and the struct is built with no check of its rule; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want || strings.Join(errs[0].Hints, "\n") != tc.help {
				t.Fatalf("errors %v, want the one %q with the help %q", errs, tc.want, tc.help)
			}
			if got := recordedLiterals(t, fa); len(got) != 0 {
				t.Errorf("recorded literals of %q, want none", got)
			}
		})
	}
	// A Span that is one already widens with no check, and an embedded
	// struct with no rule keeps its computed fields.
	const ok = validatedStructEmbedDecls + `struct Point
    x: Int
end

enum Shape
    embeds Point
    Dot
end

fn f(n: Int, s: Span) -> (Held, Shape, Shape)
    (s, Shape.Point{x: n}, Shape.Point({x: n}))
end
`
	if _, errs := checkSubtypeLits(ok); len(errs) != 0 {
		t.Fatalf("the checker rejects a checked Span or a struct with no rule: %v", errs)
	}
}
