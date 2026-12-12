package analysis_test

import (
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A subtype of a `type` is written as that type's literal (spec §3 *Literal
// forms*, §4 *Literals and `option_from`*): the type's named
// literal, its call form on a literal, and for a type over a list, vector,
// set or map the unnamed literal, each where the subtype is expected or in
// the subtype's call form, and the subtype's own name in front of the
// brackets, braces or tuple elements the type's name stands in front of.
// Each is recorded for the check of the type's rules and then the
// subtype's (FileAnalysis.SubtypeLiterals).

const subtypeOfTypeDecls = `type UserId Int end

subtype Admin UserId
    when fn UserId(n) -> n < 10
end

subtype Root Admin
    when fn UserId(n) -> n < 2
end

type Pair (Int, String) end

subtype Good Pair
    when fn Pair(n, _) -> n > 0
end

type Kvs Map<String, Int> end

subtype FewKvs Kvs
    when fn Kvs(m) -> Map.size(m) < 3
end

type Path Vector<Int> end

subtype ShortPath Path
    when fn Path(v) -> Vector.length(v) < 3
end

type Tags Set<String> end

subtype FewTags Tags
    when fn Tags(s) -> Set.size(s) < 3
end

type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

subtype One Few
    when fn Few(xs) -> List.length(xs) == 1
end

type Ids<T> List<T> end

subtype FewIds<T> Ids<T>
    when fn Ids(xs) -> List.length(xs) < 3
end

type Ordered (Int, Int)
    when fn p -> p.first <= p.second
end

subtype Tight Ordered
    when fn Ordered(a, b) -> b - a < 3
end

type Lots NonEmptyList<Int> end

subtype TwoLots Lots
    when fn Lots(xs) -> List.length(xs) == 2
end

fn count<T>(xs: FewIds<T>) -> Int
    Ids(inner) = xs
    List.length(inner)
end

`

// recordedChecks are the literals fa records for a rule's check, each as
// its type and the types its steps check it against, sorted.
func recordedChecks(fa *analysis.FileAnalysis) []string {
	var got []string
	for _, rec := range fa.SubtypeLiterals {
		var steps []string
		for _, step := range rec.Steps {
			steps = append(steps, analysis.Elaborate(step.Type).String())
		}
		got = append(got, analysis.Elaborate(rec.Type).String()+": "+strings.Join(steps, ", "))
	}
	slices.Sort(got)
	return got
}

// Each form of a subtype of a `type` checks, and is recorded once, on one
// node, for the type's rules and then the subtype's.
func TestSubtypeOfType_EachLiteralFormIsRecordedForItsRules(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		want       []string
	}{
		{"a scalar type's call form where the subtype is expected", "_a: Admin = UserId(5)", []string{"Admin: Admin"}},
		{"a scalar type's call form in the subtype's call form", "_a = Admin(UserId(5))", []string{"Admin: Admin"}},
		{"a subtype of a subtype of a type", "_a: Root = UserId(1)", []string{"Root: Admin, Root"}},
		{"a subtype of a subtype in its call form", "_a = Root(UserId(1))", []string{"Root: Admin, Root"}},
		{"the elements of a type over a tuple", `_a = Good(1, "x")`, []string{"Good: Good"}},
		{"a tuple type's named literal where the subtype is expected", `_a: Good = Pair(1, "x")`, []string{"Good: Good"}},
		{"a tuple type's call form where the subtype is expected", `_a: Good = Pair((1, "x"))`, []string{"Good: Good"}},
		{"a tuple type's named literal in the subtype's call form", `_a = Good(Pair(1, "x"))`, []string{"Good: Good"}},
		{"the named literal over a map", `_a = FewKvs{"a" => 1}`, []string{"FewKvs: FewKvs"}},
		{"the empty named literal over a map", `_a = FewKvs{}`, []string{"FewKvs: FewKvs"}},
		{"an unnamed map where the subtype is expected", `_a: FewKvs = {"a" => 1}`, []string{"FewKvs: FewKvs"}},
		{"a map type's named literal where the subtype is expected", `_a: FewKvs = Kvs{"a" => 1}`, []string{"FewKvs: FewKvs"}},
		{"a map type's empty literal where the subtype is expected", `_a: FewKvs = Kvs{}`, []string{"FewKvs: FewKvs"}},
		{"an unnamed map in the subtype's call form", `_a = FewKvs({"b" => 2})`, []string{"FewKvs: FewKvs"}},
		{"a map type's call form in the subtype's call form", `_a = FewKvs(Kvs({"b" => 2}))`, []string{"FewKvs: FewKvs"}},
		{"the named literal over a vector", "_a = ShortPath[1, 2]", []string{"ShortPath: ShortPath"}},
		{"an unnamed literal where a subtype of a type over a vector is expected", "_a: ShortPath = [1]", []string{"ShortPath: ShortPath"}},
		{"a vector type's named literal where the subtype is expected", "_a: ShortPath = Path[1]", []string{"ShortPath: ShortPath"}},
		{"a vector type's call form in the subtype's call form", "_a = ShortPath(Path(Vector[1]))", []string{"ShortPath: ShortPath"}},
		{"the named literal over a set", `_a = FewTags["a"]`, []string{"FewTags: FewTags"}},
		{"a set type's named literal where the subtype is expected", `_a: FewTags = Tags["a"]`, []string{"FewTags: FewTags"}},
		{"the named literal over a validated type", "_a = One[1]", []string{"One: Few, One"}},
		{"an unnamed literal where a subtype of a validated type is expected", "_a: One = [2]", []string{"One: Few, One"}},
		{"a validated type's named literal where the subtype is expected", "_a: One = Few[3]", []string{"One: Few, One"}},
		{"a validated type's call form in the subtype's call form", "_a = One(Few([4]))", []string{"One: Few, One"}},
		{"an unnamed literal in the call form of a subtype of a validated type", "_a = One([5])", []string{"One: Few, One"}},
		{"the named literal of a generic subtype of a generic type", "_a = FewIds[1, 2]", []string{"FewIds<Int>: FewIds<Int>"}},
		{"a generic type's named literal where an instance is expected", `_a: FewIds<String> = Ids["a"]`, []string{"FewIds<String>: FewIds<String>"}},
		{"a generic type's call form in the subtype's call form", `_a = FewIds(Ids(["a", "b"]))`, []string{"FewIds<String>: FewIds<String>"}},
		{"elements checked as the instance's", "_a: FewIds<PositiveInt> = [1, 2]", []string{"FewIds<PositiveInt>: FewIds<PositiveInt>", "PositiveInt: NonNegativeInt, NonZeroInt, PositiveInt", "PositiveInt: NonNegativeInt, NonZeroInt, PositiveInt"}},
		{"the named literal as a generic call's argument", `_a = count(FewIds["x"])`, []string{"FewIds<String>: FewIds<String>"}},
		{"a generic type's named literal as a generic call's argument", `_a = count(Ids["x", "y"])`, []string{"FewIds<String>: FewIds<String>"}},
		{"the elements of a validated type over a tuple", "_a = Tight(1, 2)", []string{"Tight: Ordered, Tight"}},
		{"a validated tuple type's named literal where the subtype is expected", "_a: Tight = Ordered(1, 2)", []string{"Tight: Ordered, Tight"}},
		{"a validated tuple type's call form in the subtype's call form", "_a = Tight(Ordered((1, 3)))", []string{"Tight: Ordered, Tight"}},
		{"the named literal over a type over a subtype", "_a = TwoLots[1, 2]", []string{"TwoLots: NonEmptyList<Int>, TwoLots"}},
		{"the named literal of a type over a subtype where the subtype is expected", "_a: TwoLots = Lots[3, 4]", []string{"TwoLots: NonEmptyList<Int>, TwoLots"}},
		{"an element of a list of the subtype", "_a: List<Admin> = [UserId(1), UserId(2)]", []string{"Admin: Admin", "Admin: Admin"}},
		{"an argument of a generic call", "_a: Option<Admin> = Some(UserId(2))", []string{"Admin: Admin"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(subtypeOfTypeDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedChecks(fa); !slices.Equal(got, tc.want) {
				t.Fatalf("recorded %q, want %q", got, tc.want)
			}
		})
	}
}

// A form that is no literal of the type the subtype narrows is its one
// error, which names what was written: a value of the type computed when
// the program runs, a literal of what the type wraps, and a literal with a
// part that is no literal.
func TestSubtypeOfType_WhatIsNoLiteralOfTheTypeIsRefused(t *testing.T) {
	const elements = ": a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not"
	const ofUserId = "Admin is a subtype of UserId, so its literal is UserId's: write `UserId(...)`, or check a UserId with `Admin.option_from(...)`"
	const ofPair = "Good is a subtype of Pair, so its literal is Pair's: write `Pair(...)`, or check a Pair with `Good.option_from(...)`"
	for _, tc := range []struct{ name, body, want, hint string }{
		{"a computed call form where the subtype is expected", "_a: Admin = UserId(n)", "type mismatch: expected Admin, got UserId", ""},
		{"a computed call form in the subtype's call form", "_a = Admin(UserId(n))", "Admin(...) takes a literal: Admin is a subtype, and a UserId computed when the program runs may not satisfy its rule", ""},
		{"a value of the type where the subtype is expected", "_a: Admin = u", "type mismatch: expected Admin, got UserId", ""},
		{"a value of the type in the subtype's call form", "_a = Admin(u)", "Admin(...) takes a literal: Admin is a subtype, and a UserId computed when the program runs may not satisfy its rule", ""},
		{"a literal of what a scalar type wraps, in the call form", "_a = Admin(5)", "type mismatch: expected Admin, got Int", ofUserId},
		{"a literal of what a scalar type wraps, where the subtype is expected", "_a: Admin = 5", "type mismatch: expected Admin, got Int", ofUserId},
		{"a tuple where a subtype of a type over a tuple is expected", `_a: Good = (1, "x")`, "type mismatch: expected Good, got (Int, String)", ofPair},
		{"a tuple in the call form of a subtype of a type over a tuple", `_a = Good((1, "x"))`, "type mismatch: expected Good, got (Int, String)", ofPair},
		{"a computed element of the tuple", `_a = Good(n, "x")`, "Good is a subtype" + elements, ""},
		{"a computed element of the type's named tuple literal", `_a: Good = Pair(n, "x")`, "type mismatch: expected Good, got Pair", ""},
		{"too many elements", `_a = Good(1, "x", 2)`, "Good is a subtype of Pair, a tuple of 2 elements; got 3", ""},
		{"a computed value in the named literal over a map", `_a = FewKvs{"a" => n}`, "FewKvs is a subtype" + elements, ""},
		{"a computed element where a subtype of a validated type is expected", "_a: One = [1, n]", "One is a subtype" + elements, ""},
		{"a computed element of the validated type's named literal", "_a: One = Few[1, n]", "Few is a validated type" + elements, ""},
		{"a computed element of the type's named literal", "_a: ShortPath = Path[1, n]", "ShortPath is a subtype" + elements, ""},
		{"a computed list in the subtype's call form", "_a = One(xs)", "One(...) takes a literal: One is a subtype, and a List<Int> computed when the program runs may not satisfy its rule", ""},
		{"a computed element of a generic subtype's named literal", "_a = FewIds[n]", "FewIds is a subtype" + elements, ""},
		{"a computed element of a validated tuple", "_a = Tight(1, n)", "Tight is a subtype" + elements, ""},
		{"a literal headed by the collection the type wraps", "_a: ShortPath = Vector[1]", "type mismatch: expected ShortPath, got Vector<Int>", ""},
		{"an element of another type", `_a = ShortPath[1, "a"]`, "vector element type mismatch: expected Int, got String", ""},
		{"a name in front of a bracket over a scalar type", "_a = Admin[1]", "Admin is a subtype of UserId, which is no list, vector or set; `Admin[...]` requires a subtype of one", ""},
		{"a name in front of a brace over a type over a list", `_a = One{"a" => 1}`, "One is a subtype of Few, which is no map; `One{...}` requires a subtype of one", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(subtypeOfTypeDecls + "fn f(n: Int, xs: List<Int>, u: UserId)\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
			if tc.hint != "" && !slices.Contains(errs[0].Hints, tc.hint) {
				t.Errorf("hints %q, want %q among them", errs[0].Hints, tc.hint)
			}
			// A literal refused for its shape or an element's type is
			// still typed as what its name builds, and so recorded.
			shape := strings.Contains(tc.name, "another type") || strings.Contains(tc.name, "a name in front")
			if got := recordedChecks(fa); len(got) != 0 && !shape {
				t.Errorf("recorded %q, want no literal", got)
			}
		})
	}
}

// A subtype of a `type` reads that type, and a subtype under the type reads
// what the type wraps, so the rules of one literal are not all checked on
// one value. The steps whose `option_from` is called by name
// (SubtypeStep.OptionFrom) are called on one value, the one the literal's own
// type's reads, and every step that reads another is a check call on the
// value it reads (SubtypeStep.Check).
func TestSubtypeOfType_EachStepIsCheckedOnTheValueItReads(t *testing.T) {
	const lists = `subtype S List<String>
    when fn xs -> List.length(xs) < 4
end

type Over S
    when fn xs -> List.length(xs) < 3
end

subtype Sub Over
    when fn Over(xs) -> List.length(xs) < 3
end

type Outer Sub
    when fn Over(xs) -> List.length(xs) < 3
end

subtype Top Outer
    when fn Outer(Over(xs)) -> List.length(xs) < 2
end

`
	const ints = `subtype P Int
    when fn n -> n > 0
end

type Id P
    when fn n -> n < 100
end

subtype Low Id
    when fn Id(n) -> n < 10
end

`
	for _, tc := range []struct{ name, decls, body, want string }{
		{"an unnamed literal in the subtype's call form", lists, `_a = Sub(["a"])`, "Sub: S, Over, Sub"},
		{"the type's call form in the subtype's", lists, `_a = Sub(Over(["a"]))`, "Sub: S, Over, Sub"},
		{"the type's named literal in the subtype's call form", lists, `_a = Sub(Over["a"])`, "Sub: S, Over, Sub"},
		{"the subtype's named literal", lists, `_a = Sub["a"]`, "Sub: S, Over, Sub"},
		{"an unnamed literal where the subtype is expected", lists, `_a: Sub = ["a"]`, "Sub: S, Over, Sub"},
		{"a type over the subtype", lists, `_a = Outer(["a"])`, "Outer: S, Over, Sub, Outer"},
		{"a subtype of a type over the subtype", lists, `_a: Top = Outer(["a"])`, "Top: S, Over, Sub, Outer, Top"},
		{"over a subtype of Int", ints, "_a = Low(Id(5))", "Low: P, Id, Low"},
		{"over a subtype of Int, where the subtype is expected", ints, "_a: Low = Id(5)", "Low: P, Id, Low"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(tc.decls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedChecks(fa); !slices.Equal(got, []string{tc.want}) {
				t.Fatalf("recorded %q, want the one %q", got, tc.want)
			}
			for _, rec := range fa.SubtypeLiterals {
				// A subtype's `option_from` reads the base at the end of its
				// chain. Only subtypes are called by name here.
				var first analysis.SubtypeStep
				for _, step := range rec.Steps {
					if (step.Check == nil) == (step.OptionFrom == nil) {
						t.Errorf("step %s has a check call %v and an `option_from` %v; want one of the two", step.Type, step.Check != nil, step.OptionFrom != nil)
					}
					if step.OptionFrom == nil {
						continue
					}
					if first.Type == nil {
						first = step
						continue
					}
					if reads, one := analysis.SubtypeBase(step.Type), analysis.SubtypeBase(first.Type); !analysis.TypesIdentical(reads, one) {
						t.Errorf("steps %s and %s are both called by name, on one value, and read %s and %s", first.Type, step.Type, one, reads)
					}
				}
				if first.Type == nil {
					t.Errorf("no step of %s is called by name", rec.Type)
				}
			}
		})
	}
}

// A validated struct's rule is checked on the record of a struct literal's
// fields, and its step names that literal (SubtypeStep.Record): the literal
// recorded, or the struct literal under the call forms a literal of a
// `type` over the struct is written with. No other step names one.
func TestSubtypeOfType_AValidatedStructsStepNamesTheLiteralOfItsRecord(t *testing.T) {
	const decls = `struct Span
    low: Int
    high: Int
    when fn span -> span.low <= span.high
end

type Held Span
    when fn s -> s.low > 0
end

subtype Low Held
    when fn Held(s) -> s.low < 5
end

subtype Lowest Low
    when fn Held(s) -> s.low < 3
end

type Outer Held
    when fn Held(s) -> s.high < 100
end

subtype Tight Span
    when fn s -> s.high - s.low < 3
end

`
	for _, tc := range []struct{ name, body, want, record string }{
		{"the struct's own literal", `_a = Span{low: 2, high: 3}`, "Span: Span", "Span{low: 2, high: 3}"},
		{"a subtype of the struct", `_a = Tight{low: 2, high: 3}`, "Tight: Span, Tight", "Tight{low: 2, high: 3}"},
		{"the type's call form", `_a = Held({low: 2, high: 3})`, "Held: Span, Held", "{low: 2, high: 3}"},
		{"the type's call form where a subtype of the type is expected", `_a: Low = Held({low: 2, high: 3})`, "Low: Span, Held, Low", "{low: 2, high: 3}"},
		{"the type's call form on the named literal, where the subtype is expected", `_a: Low = Held(Span{low: 2, high: 3})`, "Low: Span, Held, Low", "Span{low: 2, high: 3}"},
		{"the type's call form in the subtype's", `_a = Low(Held({low: 2, high: 3}))`, "Low: Span, Held, Low", "{low: 2, high: 3}"},
		{"where a subtype of the subtype is expected", `_a: Lowest = Held({low: 2, high: 3})`, "Lowest: Span, Held, Low, Lowest", "{low: 2, high: 3}"},
		{"a type over the type", `_a = Outer(Held({low: 2, high: 3}))`, "Outer: Span, Held, Outer", "{low: 2, high: 3}"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(decls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedChecks(fa); !slices.Equal(got, []string{tc.want}) {
				t.Fatalf("recorded %q, want the one %q", got, tc.want)
			}
			for _, rec := range fa.SubtypeLiterals {
				for _, step := range rec.Steps {
					if !analysis.IsValidatedStruct(step.Type) {
						if step.Record != nil {
							t.Errorf("step %s names the record `%s`; only a validated struct's step reads one", step.Type, analysis.RenderLiteral(step.Record))
						}
						continue
					}
					if step.Record == nil {
						t.Fatalf("step %s names no struct literal for its record", step.Type)
					}
					if got := analysis.RenderLiteral(step.Record); got != tc.record {
						t.Errorf("step %s names the record `%s`, want `%s`", step.Type, got, tc.record)
					}
				}
			}
		})
	}
}

// A subtype of a `type` over what is no list takes no unnamed list, at any
// depth of its chain: with `type Outer Sub when ...` over `subtype Sub Over`
// over `type Over S when ...` over a subtype of a list, Outer has no
// unnamed literal, so neither has `subtype Top Outer` (spec §4 *Literals and
// `option_from`*). Outer's call form takes the list, and the
// help says to write it. A `type` over a `type` over a type over Int is
// helped the same way.
func TestSubtypeOfType_ALiteralUnderTheTypesCallFormNamesIt(t *testing.T) {
	const decls = `subtype S List<String>
    when fn xs -> List.length(xs) < 6
end

type Over S
    when fn xs -> List.length(xs) < 5
end

subtype Sub Over
    when fn Over(xs) -> List.length(xs) < 4
end

type Outer Sub
    when fn Over(xs) -> List.length(xs) < 3
end

subtype Top Outer
    when fn Outer(Over(xs)) -> List.length(xs) < 2
end

type A Int end

type B A
    when fn A(n) -> n > 0
end

type C B
    when fn B(A(n)) -> n < 10
end

`
	const ofOuter = "Top is a subtype of Outer, so its literal is Outer's: write `Outer(...)`, or check an Outer with `Top.option_from(...)`"
	for _, tc := range []struct{ name, body, want, hint string }{
		{"the list in the subtype's call form", `_t = Top(["a"])`, "type mismatch: expected Top, got List<String>", ofOuter},
		{"the list where the subtype is expected", `_t: Top = ["a"]`, "type mismatch: expected Top, got List<String>", ofOuter},
		{"an Int in the call form of a type over a type over a type", "_c = C(5)", "type mismatch: expected C, got Int",
			"C is built from a B, so its call form takes B's literal: write `C(B(...))`, or check a B with `C.option_from(...)`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(decls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
			if !slices.Contains(errs[0].Hints, tc.hint) {
				t.Errorf("hints %q, want %q among them", errs[0].Hints, tc.hint)
			}
		})
	}
	// What the help says to write is accepted.
	for _, body := range []string{`_t = Top(Outer(["a"]))`, `_t: Top = Outer(["a"])`, "_c = C(B(A(5)))"} {
		if _, errs := checkSubtypeLits(decls + "fn main()\n    " + body + "\nend\n"); len(errs) != 0 {
			t.Errorf("%s: the checker rejects what the help says to write: %v", body, errs)
		}
	}
}

// A step's Via is the path from the literal's type to the step's, through
// each subtype's parent and each `type`'s wrapped type: a rule under a
// `type` the literal's subtype narrows is reached through that type, so a
// diagnostic can say the type wraps it rather than call it a supertype.
func TestSubtypeOfType_AStepsViaGoesThroughTheTypesItWraps(t *testing.T) {
	const decls = `struct Span
    low: Int
    high: Int
    when fn span -> span.low <= span.high
end

type Held Span
    when fn s -> s.low > 0
end

subtype Low Held
    when fn Held(s) -> s.low < 5
end

subtype S List<String>
    when fn xs -> List.length(xs) < 4
end

type Over S
    when fn xs -> List.length(xs) < 3
end

subtype Sub Over
    when fn Over(xs) -> List.length(xs) < 2
end

subtype Tight Span
    when fn s -> s.high - s.low < 3
end

subtype Tighter Tight
    when fn s -> s.high - s.low < 2
end

`
	for _, tc := range []struct{ name, body, step, via string }{
		{"a struct under the type a subtype narrows", "_a: Low = Held({low: 2, high: 3})", "Span", "Held"},
		{"a subtype under the type a subtype narrows", `_a = Sub["a"]`, "S", "Over"},
		{"the type a subtype narrows", `_a = Sub["a"]`, "Over", ""},
		{"a struct a type wraps", "_a = Held({low: 2, high: 3})", "Span", ""},
		{"a chain of subtypes", "_a = Tighter{low: 2, high: 3}", "Span", "Tight"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(decls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			found := false
			for _, rec := range fa.SubtypeLiterals {
				for _, step := range rec.Steps {
					if analysis.Elaborate(step.Type).String() != tc.step {
						continue
					}
					found = true
					var via []string
					for _, v := range step.Via {
						via = append(via, analysis.Elaborate(v).String())
					}
					if got := strings.Join(via, ", "); got != tc.via {
						t.Errorf("the step %s of a %s literal has Via [%s], want [%s]", tc.step, analysis.Elaborate(rec.Type), got, tc.via)
					}
				}
			}
			if !found {
				t.Fatalf("no literal has a step %s; recorded %q", tc.step, recordedChecks(fa))
			}
		})
	}
}

// A literal in parentheses given to a checked `type`'s call form is the
// literal inside them: it is recorded once, as the literal written without
// them is, and not again as a struct or a type of its own.
func TestSubtypeOfType_ALiteralInParenthesesIsRecordedOnce(t *testing.T) {
	const decls = `struct Span
    low: Int
    high: Int
    when fn span -> span.low <= span.high
end

type Held Span
    when fn s -> s.low > 0
end

type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

type B Few
    when fn Few(xs) -> List.length(xs) > 0
end

`
	for _, tc := range []struct{ name, bare, grouped string }{
		{"a struct literal under a type over a validated struct", "Held({low: 2, high: 3})", "Held(({low: 2, high: 3}))"},
		{"twice in parentheses", "Held({low: 2, high: 3})", "Held((({low: 2, high: 3})))"},
		{"a list literal under a validated type", "Few([1, 2])", "Few(([1, 2]))"},
		{"a type's named literal under a type over it", "B(Few[1])", "B((Few[1]))"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var records [2][]string
			for i, form := range []string{tc.bare, tc.grouped} {
				fa, errs := checkSubtypeLits(decls + "fn main()\n    _a = " + form + "\nend\n")
				if len(errs) != 0 {
					t.Fatalf("the checker rejects `%s`: %v", form, errs)
				}
				records[i] = recordedChecks(fa)
			}
			if len(records[0]) != 1 {
				t.Fatalf("`%s` records %q, want one literal", tc.bare, records[0])
			}
			if !slices.Equal(records[0], records[1]) {
				t.Errorf("`%s` records %q, and `%s` %q", tc.bare, records[0], tc.grouped, records[1])
			}
		})
	}
}
