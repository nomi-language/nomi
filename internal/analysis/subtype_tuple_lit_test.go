package analysis_test

import (
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// A value of a subtype of a tuple, and of a `type` over a tuple with a
// rule in its chain, is built only from a literal the compiler checks
// (spec §4 *Literals and `option_from`*, *Validated types*): a
// tuple literal of literals where the subtype is expected or in the call
// form, or the tuple's elements in the call form. Each is recorded for the
// check of its rule (FileAnalysis.SubtypeLiterals); a tuple with a
// computed part, and a computed tuple, are errors naming `option_from`.

const tupleSubtypeDecls = `subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

subtype Tight Asc
    when fn p -> p.second - p.first < 3
end

subtype Sorted2<T> (T, T) where T: Comparable
    when fn p -> p.first <= p.second
end

type Ordered (Int, Int)
    when fn p -> p.first <= p.second
end

type Held Asc end

struct Span
    ends:  Asc
    label: String
end

fn width(Asc(low, high): Asc) -> Int
    high - low
end

`

// recordedLiterals are the types of the literals fa records for a rule's
// check, sorted.
func recordedLiterals(t *testing.T, fa *analysis.FileAnalysis) []string {
	t.Helper()
	var got []string
	for _, rec := range fa.SubtypeLiterals {
		got = append(got, analysis.Elaborate(rec.Type).String())
		if len(rec.Steps) == 0 {
			t.Errorf("the %s literal has no rule to check", analysis.Elaborate(rec.Type))
		}
		for _, step := range rec.Steps {
			if step.Check == nil && step.OptionFrom == nil {
				t.Errorf("the %s literal's check against %s names no `option_from`", analysis.Elaborate(rec.Type), step.Type)
			}
		}
	}
	slices.Sort(got)
	return got
}

// Each route a tuple literal of literals takes into a subtype of a tuple
// checks, and records the literal for its rule's check.
func TestSubtypeTuple_ALiteralOfLiteralsIsRecordedOnEveryRoute(t *testing.T) {
	for _, tc := range []struct {
		name, src string
		types     []string
	}{
		{"the call form on a tuple", "fn main()\n    _a = Asc((1, 2))\nend\n", []string{"Asc"}},
		{"the call form on the elements", "fn main()\n    _a = Asc(1, 2)\nend\n", []string{"Asc"}},
		{"a grouped tuple in the call form", "fn main()\n    _a = Asc(((1, 2)))\nend\n", []string{"Asc"}},
		{"negated elements", "fn main()\n    _a = Asc(-2, -1)\nend\n", []string{"Asc"}},
		{"a typed binding", "fn main()\n    _a: Asc = (1, 2)\nend\n", []string{"Asc"}},
		{"an argument", "fn main()\n    _a = width((1, 2))\nend\n", []string{"Asc"}},
		{"a field", "fn main()\n    _a = Span{ends: (1, 2), label: \"s\"}\nend\n", []string{"Asc"}},
		{"a field of a struct update", "fn f(s: Span) -> Span\n    {..s, ends: (1, 2)}\nend\n", []string{"Asc"}},
		{"a result", "fn f() -> Asc\n    (1, 2)\nend\n", []string{"Asc"}},
		{"a branch of a result", "fn f(c: Bool) -> Asc\n    if c then (1, 2) else (3, 4)\nend\n", []string{"Asc", "Asc"}},
		{"elements of a list", "fn main()\n    _a: List<Asc> = [(1, 2), (3, 4)]\nend\n", []string{"Asc", "Asc"}},
		{"a value of a map", "fn main()\n    _a: Map<String, Asc> = {\"k\" => (1, 2)}\nend\n", []string{"Asc"}},
		{"an element of a tuple", "fn main()\n    _a: (Asc, Int) = ((1, 2), 3)\nend\n", []string{"Asc"}},
		{"an argument of a generic call", "fn main()\n    _a: Option<Asc> = Some((1, 2))\nend\n", []string{"Asc"}},
		{"a subtype of the subtype", "fn main()\n    _a: Tight = (1, 2)\n    _b = Tight((1, 2))\n    _c = Tight(1, 2)\nend\n", []string{"Tight", "Tight", "Tight"}},
		{"a generic subtype's call form", "fn main()\n    _a = Sorted2((\"a\", \"b\"))\n    _b = Sorted2(1, 2)\nend\n", []string{"Sorted2<Int>", "Sorted2<String>"}},
		{"a generic subtype where it is expected", "fn main()\n    _a: Sorted2<Float> = (1.0, 2.5)\nend\n", []string{"Sorted2<Float>"}},
		{"a validated type's call form on a tuple", "fn main()\n    _a = Ordered((1, 2))\nend\n", []string{"Ordered"}},
		{"a validated type's call form on the elements", "fn main()\n    _a = Ordered(1, 2)\nend\n", []string{"Ordered"}},
		{"a type over the subtype", "fn main()\n    _a = Held((1, 2))\nend\n", []string{"Asc"}},
		{"a tuple piped into the call form", "fn main()\n    _a = (1, 2) |> Asc()\nend\n", []string{"Asc"}},
		{"a tuple piped into a validated type's call form", "fn main()\n    _a = (1, 2) |> Ordered()\nend\n", []string{"Ordered"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(tupleSubtypeDecls + tc.src)
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedLiterals(t, fa); strings.Join(got, ", ") != strings.Join(tc.types, ", ") {
				t.Fatalf("recorded literals of %q, want %q", got, tc.types)
			}
		})
	}
}

// A value already of the subtype needs no check, and records none.
func TestSubtypeTuple_AValueOfTheSubtypePassesItsCallForm(t *testing.T) {
	fa, errs := checkSubtypeLits(tupleSubtypeDecls + "fn f(a: Asc, t: Tight) -> (Asc, Asc, Held)\n    (Asc(a), Asc(t), Held(a))\nend\n")
	if len(errs) != 0 {
		t.Fatalf("the checker rejects this: %v", errs)
	}
	if got := recordedLiterals(t, fa); len(got) != 0 {
		t.Fatalf("recorded literals of %q, want none", got)
	}
}

// A tuple with a part computed when the program runs is refused on every
// route, at the part, with the help that names `option_from`, and so is a
// computed tuple given to the call form. None is recorded as a literal,
// and none is admitted.
func TestSubtypeTuple_AComputedPartIsRefusedOnEveryRoute(t *testing.T) {
	part := func(name string) string {
		return name + " is a subtype: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not"
	}
	const ascHelp = "build an Asc from values known only when the program runs with `Asc.option_from(...)`, an `Option<Asc>`, which checks `fn p -> p.first <= p.second`"
	const whole = "Asc(...) takes a literal: Asc is a subtype, and a (Int, Int) computed when the program runs may not satisfy its rule"
	const wholeHelp = "check the value with `Asc.option_from(...)`, which is `Some` when it satisfies `fn p -> p.first <= p.second` and `None` when not"
	for _, tc := range []struct{ name, src, at, want, help string }{
		{"the call form on a tuple", "fn f(n: Int) -> Asc\n    Asc((1, n))\nend\n", "n))", part("Asc"), ascHelp},
		{"the call form on the elements", "fn f(n: Int) -> Asc\n    Asc(1, n)\nend\n", "n)", part("Asc"), ascHelp},
		{"a typed binding", "fn f(n: Int) -> Asc\n    a: Asc = (1, n)\n    a\nend\n", "n)", part("Asc"), ascHelp},
		{"an argument", "fn f(n: Int) -> Int\n    width((1, n))\nend\n", "n))", part("Asc"), ascHelp},
		{"a field", "fn f(n: Int) -> Span\n    Span{ends: (1, n), label: \"s\"}\nend\n", "n)", part("Asc"), ascHelp},
		{"a field of a struct update", "fn f(s: Span, n: Int) -> Span\n    {..s, ends: (1, n)}\nend\n", "n)}", part("Asc"), ascHelp},
		{"a result", "fn f(n: Int) -> Asc\n    (1, n)\nend\n", "n)", part("Asc"), ascHelp},
		{"an element of a list", "fn f(n: Int) -> List<Asc>\n    [(1, n)]\nend\n", "n)]", part("Asc"), ascHelp},
		{"an argument of a generic call", "fn f(n: Int) -> Option<Asc>\n    Some((1, n))\nend\n", "n))", part("Asc"), ascHelp},
		{"a subtype of the subtype", "fn f(n: Int) -> Tight\n    Tight(1, n)\nend\n", "n)", part("Tight"),
			"build a Tight from values known only when the program runs with `Tight.option_from(...)`, an `Option<Tight>`, which checks `fn p -> p.second - p.first < 3`"},
		{"a generic subtype", "fn f(n: Int) -> Sorted2<Int>\n    Sorted2(1, n)\nend\n", "n)", part("Sorted2"),
			"build a Sorted2 from values known only when the program runs with `Sorted2.option_from(...)`, an `Option<Sorted2<Int>>`, which checks `fn p -> p.first <= p.second`"},
		{"a type over the subtype", "fn f(n: Int) -> Held\n    Held((1, n))\nend\n", "n))", part("Asc"), ascHelp},
		{"a validated type's elements", "fn f(n: Int) -> Ordered\n    Ordered(1, n)\nend\n", "n)",
			"Ordered is a validated type: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not",
			"build an Ordered from values known only when the program runs with `Ordered.option_from(...)`, an `Option<Ordered>`, which checks `fn p -> p.first <= p.second`"},
		{"a validated type's tuple", "fn f(n: Int) -> Ordered\n    Ordered((1, n))\nend\n", "n))",
			"Ordered(...) takes a literal: Ordered is a validated type, and a value computed when the program runs may not satisfy its rule `fn p -> p.first <= p.second`",
			"check the value with `Ordered.option_from((1, n))`, an `Option<Ordered>`"},
		{"a computed tuple in the call form", "fn f(t: (Int, Int)) -> Asc\n    Asc(t)\nend\n", "t)\nend", whole, wholeHelp},
		{"a computed tuple in a validated type's call form", "fn f(t: (Int, Int)) -> Ordered\n    Ordered(t)\nend\n", "t)\nend",
			"Ordered(...) takes a literal: Ordered is a validated type, and a (Int, Int) computed when the program runs may not satisfy its rule `fn p -> p.first <= p.second`",
			"check the value with `Ordered.option_from(t)`, an `Option<Ordered>`"},
		{"a computed tuple in the call form of a type over the subtype", "fn f(t: (Int, Int)) -> Held\n    Held(t)\nend\n", "t)\nend",
			"Held(...) takes a literal or an Asc: Held wraps the subtype Asc, and a (Int, Int) computed when the program runs may not be one",
			"check the value with `Held.option_from(t)`, an `Option<Held>`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := tupleSubtypeDecls + tc.src
			fa, errs := checkSubtypeLits(src)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
			if !slices.Contains(errs[0].Hints, tc.help) {
				t.Errorf("help %q, want it to hold %q", errs[0].Hints, tc.help)
			}
			if line, col := sourcePos(t, src, tc.at); errs[0].Line != line || errs[0].Col != col {
				t.Errorf("reported at %d:%d, want %d:%d", errs[0].Line, errs[0].Col, line, col)
			}
			if got := recordedLiterals(t, fa); len(got) != 0 {
				t.Errorf("recorded literals of %q, want none", got)
			}
		})
	}
}

// A value of the base where the subtype is expected is the mismatch that
// names `option_from`, and a literal of another shape or arity is a mismatch
// at the literal or an arity error, never a literal of the subtype.
func TestSubtypeTuple_OtherValuesAreNotTheSubtype(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"a computed tuple where the subtype is expected", "fn f(t: (Int, Int)) -> Asc\n    t\nend\n", "return type mismatch: expected Asc, got (Int, Int)"},
		{"a tuple of other elements", "fn main()\n    _a: Asc = (\"x\", 1)\nend\n", "type mismatch: expected Asc, got (String, Int)"},
		{"a tuple of another arity", "fn main()\n    _a: Asc = (1, 2, 3)\nend\n", "type mismatch: expected Asc, got (Int, Int, Int)"},
		{"the call form on a tuple of other elements", "fn main()\n    _a = Asc((\"x\", 1))\nend\n", "type mismatch: expected Asc, got (String, Int)"},
		{"the call form on a tuple of another arity", "fn main()\n    _a = Asc((1, 2, 3))\nend\n", "type mismatch: expected Asc, got (Int, Int, Int)"},
		{"the call form on other elements", "fn main()\n    _a = Asc(\"x\", 1)\nend\n", "element 1 of Asc: expected Int, got String"},
		{"the call form on too many elements", "fn main()\n    _a = Asc(1, 2, 3)\nend\n", "Asc is a subtype of (Int, Int), a tuple of 2 elements; got 3"},
		{"a validated type where a tuple is written", "fn main()\n    _a: Ordered = (1, 2)\nend\n", "type mismatch: expected Ordered, got (Int, Int)"},
		{"a computed tuple piped into the call form", "fn f(t: (Int, Int)) -> Asc\n    t |> Asc()\nend\n", "Asc() takes a literal: Asc is a subtype, and a (Int, Int) computed when the program runs may not satisfy its rule"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(tupleSubtypeDecls + tc.src)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
			if got := recordedLiterals(t, fa); len(got) != 0 {
				t.Errorf("recorded literals of %q, want none", got)
			}
		})
	}
}

// A range literal is the literal of a subtype of Range in its call form
// too, as where the subtype is expected.
func TestSubtypeTuple_ARangeLiteralInTheCallForm(t *testing.T) {
	const decl = "subtype Wide Range<Int>\n    when fn r -> Range.contains?(r, 0) and Range.contains?(r, 5)\nend\n\n"
	fa, errs := checkSubtypeLits(decl + "fn main()\n    _a = Wide(0..10)\n    _b: Wide = 0..10\nend\n")
	if len(errs) != 0 {
		t.Fatalf("the checker rejects this: %v", errs)
	}
	if got := recordedLiterals(t, fa); strings.Join(got, ", ") != "Wide, Wide" {
		t.Fatalf("recorded literals of %q, want two of Wide", got)
	}
	_, errs = checkSubtypeLits(decl + "fn f(n: Int) -> Wide\n    Wide(0..n)\nend\n")
	const want = "Wide is a subtype: a literal of it is checked when the program is compiled, so each of its endpoints is a literal, and `n` is not"
	if len(errs) == 0 {
		t.Fatalf("the checker admits this; want %q", want)
	}
	if len(errs) != 1 || errs[0].Message != want {
		t.Fatalf("errors %v, want the one %q", errs, want)
	}
}

// The `option_from` the front end writes for a subtype tests its argument
// against the subtype's parent (ast.SubtypeParentCheck), and the parent's
// type expression is recorded whatever the parent is written as: a tuple
// at any depth and a function type, which name no subtype and so have no
// `option_from` call, as a name, a generic instance and an intersection.
func TestSubtypeOptionFrom_RecordsEveryParentTypeExpression(t *testing.T) {
	for _, tc := range []struct{ name, decl string }{
		{"a tuple", "subtype Asc (Int, Int)\n    when fn p -> p.first <= p.second\nend"},
		{"a tuple of tuples", "subtype Deep ((Int, Int), (String, Bool))\n    when fn d -> d.first.first <= d.first.second\nend"},
		{"a tuple holding a collection and a struct", "struct Point\n    x: Int\n    y: Int\nend\n\nsubtype Held (List<Int>, Map<String, (Int, Int)>, Point)\n    when fn h -> h.third.x >= 0\nend"},
		{"a tuple holding an anonymous struct", "subtype Recs ({x: Int}, {y: Int})\n    when fn p -> p.first.x <= p.second.y\nend"},
		{"a generic tuple", "subtype Sorted2<T> (T, T) where T: Comparable\n    when fn p -> p.first <= p.second\nend"},
		{"a function type", "subtype Fixed (Int) -> Int\n    when fn f -> f(0) == 0\nend"},
		{"a name", "subtype Port Int\n    when fn p -> p >= 1\nend"},
		{"a generic instance", "subtype Scores Map<String, (Int, Int)>\n    when fn m -> Map.size(m) < 3\nend"},
		{"a generic instance over a tuple", "subtype Found Option<(Int, Int)>\n    when fn o -> o != None\nend"},
		{"an intersection", "subtype Even Int\n    when fn n -> Int.remainder(n, 2) == 0\nend\n\nsubtype Small Int\n    when fn n -> n < 100\nend\n\nsubtype SmallEven Even and Small end"},
		{"a type over an intersection", "subtype Even Int\n    when fn n -> Int.remainder(n, 2) == 0\nend\n\nsubtype Small Int\n    when fn n -> n < 100\nend\n\ntype Strict Even and Small end"},
		{"a type over a tuple with a rule", "type Ordered (Int, Int)\n    when fn p -> p.first <= p.second\nend"},
		{"a subtype of a subtype of a tuple", "subtype Asc (Int, Int)\n    when fn p -> p.first <= p.second\nend\n\nsubtype Tight Asc\n    when fn p -> p.second - p.first < 3\nend"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, nodes, errs := checkSubtypeNodes(tc.decl + "\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			checks := 0
			for _, n := range nodes {
				ast.Inspect(n, func(c ast.Node) bool {
					if pc, ok := c.(*ast.SubtypeParentCheck); ok && pc.Parent != nil {
						checks++
					}
					return true
				})
			}
			if checks == 0 {
				t.Fatal("no generated `option_from` checks a parent, so the test holds nothing")
			}
			for _, v := range analysis.VerifyElaboration(fa, nodes) {
				if v.Category == analysis.ElabTypeExprUnrecorded {
					t.Errorf("a type expression has no record: %v", v)
				}
			}
		})
	}
}
