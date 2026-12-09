package analysis_test

import (
	"slices"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// One mistake is one error (spec §4 *Literals, `try_from` and
// `unchecked`*). The call form of a type built through a check that
// refuses its argument has no type, so the position that holds it says
// nothing more, and a part a call form reported is not named again by the
// literal that call is a part of.

const refusedLiteralDecls = `type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

subtype One Few
    when fn Few(xs) -> List.length(xs) == 1
end

type Stock Few
    when fn Few(xs) -> List.length(xs) > 0
end

type Ordered (Int, Int)
    when fn p -> p.first <= p.second
end

type Tight Ordered
    when fn Ordered(a, b) -> b - a < 5
end

subtype Near Ordered
    when fn Ordered(a, b) -> b - a < 5
end

type Small Int
    when fn n -> n < 100
end

type Smaller Small
    when fn Small(n) -> n < 50
end

type Smallest Smaller
    when fn Smaller(Small(n)) -> n < 10
end

subtype Smalls List<Small>
    when fn xs -> List.length(xs) < 3
end

type Squad List<Small>
    when fn xs -> List.length(xs) < 3
end

subtype Duo (Int, Small)
    when fn p -> p.first != 0
end

subtype Port Int
    when fn p -> p > 0
end

struct Span
    low:  Small
    high: Small
    when fn s -> s.low != s.high
end

struct Team
    lead: One
end

fn takes(o: One) -> One
    o
end

`

func TestRefusedLiteral_ACallFormThatRefusesItsArgumentIsOneError(t *testing.T) {
	const few = "Few(...) takes a literal: Few is a validated type, and a List<Int> computed when the program runs may not satisfy its rule `fn xs -> List.length(xs) < 3`"
	const small = "Small(...) takes a literal: Small is a validated type, and an Int computed when the program runs may not satisfy its rule `fn n -> n < 100`"
	const ordered = "Ordered is a validated type: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not"
	for _, tc := range []struct{ name, body, want string }{
		{"where a subtype of the type is expected", "_a: One = Few(xs)", few},
		{"in the call form of a subtype of the type", "_a = One(Few(xs))", few},
		{"in the call form of a type over the type", "_a = Stock(Few(xs))", few},
		{"an argument", "_a = takes(Few(xs))", few},
		{"a field", "_a = Team{lead: Few(xs)}", few},
		{"an element", "_a: List<One> = [Few(xs)]", few},
		{"an argument of a generic call", "_a: Option<One> = Some(Few(xs))", few},
		{"a result", "Few(xs)", few},
		{"piped, where a subtype of the type is expected", "_a: One = xs |> Few()", few},
		{"a tuple type's named literal in the call form of a type over it", "_a = Tight(Ordered(1, n))", ordered},
		{"a tuple type's named literal where a subtype of it is expected", "_a: Near = Ordered(1, n)", ordered},
		{"a chain of three", "_a = Smallest(Smaller(Small(n)))", small},
		{"an element where a subtype of a list of the type is expected", "_a: Smalls = [Small(n)]", small},
		{"an element in the call form of a type over a list of the type", "_a = Squad([Small(n)])", small},
		{"an element of a tuple in a subtype's call form", "_a = Duo(1, Small(n))", small},
		{"a field of a validated struct", "_a = Span{low: Small(n), high: Small(2)}", small},
	} {
		t.Run(tc.name, func(t *testing.T) {
			result := ""
			if tc.name == "a result" {
				result = " -> One"
			}
			_, errs := checkSubtypeLits(refusedLiteralDecls + "fn f(n: Int, xs: List<Int>)" + result + "\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
}

// The call form of a type with a rule spelled through an enum that embeds
// the type, `Held.Small(n)`, `.Small(n)` and `n |> Held.Small()`, is the
// type's own call form: one that refuses its argument has no type either,
// so the position that holds the enum's value says nothing more.
const refusedEmbedDecls = `enum Held
    embeds Small
    embeds Few
    Plain(Int)
end

subtype Low Held
    when fn _ -> True
end

type Kept Held
    when fn _ -> True
end

subtype Crew List<Held>
    when fn hs -> List.length(hs) < 3
end

struct Box
    held: Held
    when fn _ -> True
end

fn keeps(l: Low) -> Low
    l
end

`

func TestRefusedLiteral_AnEmbeddedCallFormThatRefusesItsArgumentIsOneError(t *testing.T) {
	const few = "Held.Few(...) takes a literal: Few is a validated type, and a List<Int> computed when the program runs may not satisfy its rule `fn xs -> List.length(xs) < 3`"
	const small = "Held.Small(...) takes a literal: Small is a validated type, and an Int computed when the program runs may not satisfy its rule `fn n -> n < 100`"
	for _, tc := range []struct{ name, body, want string }{
		{"where a subtype of the enum is expected", "_a: Low = Held.Small(n)", small},
		{"dot-leading, where a subtype of the enum is expected", "_a: Low = .Small(n)", small},
		{"piped, where a subtype of the enum is expected", "_a: Low = n |> Held.Small()", small},
		{"in the call form of a subtype of the enum", "_a = Low(Held.Few(xs))", few},
		{"in the call form of a type over the enum", "_a = Kept(Held.Small(n))", small},
		{"an argument", "_a = keeps(Held.Small(n))", small},
		{"piped on into a function", "_a = n |> Held.Small() |> keeps()", small},
		{"a field of a validated struct", "_a = Box{held: Held.Small(n)}", small},
		{"an element where a subtype of a list of the enum is expected", "_a: Crew = [Held.Small(n)]", small},
		{"a dot-leading element there", "_a: Crew = [.Small(n), .Plain(1)]", small},
		{"where another type is expected", "_a: String = Held.Small(n)", small},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(refusedLiteralDecls + refusedEmbedDecls + "fn f(n: Int, xs: List<Int>)\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
	// One that built its value is judged where it stands.
	for _, tc := range []struct{ name, body, want string }{
		{"where another type is expected", "_a: String = Held.Small(5)", "type mismatch: expected String, got Held"},
		{"where a subtype of the enum is expected, on a computed payload", "_a: Low = Held.Plain(n)", "type mismatch: expected Low, got Held"},
	} {
		t.Run("built, "+tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(refusedLiteralDecls + refusedEmbedDecls + "fn f(n: Int)\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
}

// A field a validated struct's literal leaves out with no default is the
// struct's own missing field, and the literal's check says nothing more: in
// the struct's literal, its call form, a subtype's literal and an embedded
// spelling. A field left out that has a default is the validated struct's
// own error.
func TestRefusedLiteral_AMissingFieldOfAValidatedStructIsOneError(t *testing.T) {
	const decls = `struct Reach
    low:  Int
    high: Int
    step: Int = 1
    when fn r -> r.low <= r.high
end

subtype Narrow Reach
    when fn r -> r.high - r.low < 10
end

enum Kept
    embeds Reach
    Plain(Int)
end

`
	const missing = "missing field 'high' of Reach"
	for _, tc := range []struct{ name, body, want string }{
		{"the struct's literal", "_a = Reach{low: 1, step: 1}", missing},
		{"the struct's call form", "_a = Reach({low: 1, step: 1})", missing},
		{"the unnamed literal where the struct is expected", "_a: Reach = {low: 1, step: 1}", missing},
		{"a subtype's literal", "_a = Narrow{low: 1, step: 1}", missing},
		{"the unnamed literal where a subtype is expected", "_a: Narrow = {low: 1, step: 1}", missing},
		{"the struct's literal in a subtype's call form", "_a = Narrow(Reach{low: 1, step: 1})", missing},
		{"an embedded spelling", "_a = Kept.Reach{low: 1, step: 1}", "missing field 'high' of Kept.Reach"},
		{"a field with a default left out", "_a = Reach{low: 1, high: 2}",
			"Reach is a validated struct: a literal of it writes every field, so its rule can be checked when the program is compiled; `step` is missing"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(decls + "fn f()\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
	if _, errs := checkSubtypeLits(decls + "fn f()\n    _a = Reach{low: 1, high: 2, step: 1}\n    _b = Narrow{low: 1, high: 2, step: 1}\nend\n"); len(withoutUnusedBindingErrors(errs)) != 0 {
		t.Fatalf("the checker rejects a literal that writes every field: %v", errs)
	}
}

// A call form that built its value is judged where it stands as any value
// is, and so is a call of a function that answers such a type.
func TestRefusedLiteral_ACallFormThatBuiltItsValueIsStillJudged(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"a literal's call form where another type is expected", "_a: String = Few([1])", "type mismatch: expected String, got Few"},
		{"a subtype's call form where another type is expected", "_a: String = Port(5)", "type mismatch: expected String, got Port"},
		{"a function that answers the type, given a wrong argument", `_a: String = takes("x")`, "type mismatch: expected String, got One"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(refusedLiteralDecls + "fn f()\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if !slices.ContainsFunc(errs, func(e analysis.TypeError) bool { return e.Message == tc.want }) {
				t.Fatalf("errors %v, want %q among them", errs, tc.want)
			}
		})
	}
}
