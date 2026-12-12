package analysis_test

import (
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// A `type` with a rule over a validated type is built from a literal of
// the type it wraps, checked against that type's rule and then its own
// (spec §4 *Validated types*). The checker records the literal with a step
// per rule, and each step's check reads the value its `option_from` takes:
// the wrapped type's reads what that type is written as, and the outer
// type's reads the wrapped type.

const validatedOverValidated = `type A List<Int>
    when fn xs -> List.length(xs) < 3
end

type B A
    when fn a -> a != A[]
end

subtype Short List<Int>
    when fn xs -> List.length(xs) < 5
end

type E Short
    when fn xs -> List.length(xs) > 0
end

type F E
    when fn e -> e != E[7]
end

type N Int
    when fn n -> n > 0
end

type M N
    when fn n -> n != N(7)
end

`

func TestValidatedOverValidated_ALiteralIsRecordedForBothRules(t *testing.T) {
	for _, tc := range []struct {
		name, src, as string
		// steps are each step's type and the type its check reads, "" for
		// an `option_from` called by name.
		steps [][2]string
	}{
		{"the unnamed literal of the wrapped type", "fn main()\n    _b = B([1, 2])\nend\n", "B",
			[][2]string{{"A", "List<Int>"}, {"B", "A"}}},
		{"the named literal of the wrapped type", "fn main()\n    _b = B(A[1])\nend\n", "B",
			[][2]string{{"A", "List<Int>"}, {"B", "A"}}},
		// Short's `option_from` reads the list, where F's own reads an E, so
		// Short's check is a call on the list too.
		{"over a type over a subtype", "fn main()\n    _f = F([1])\nend\n", "F",
			[][2]string{{"Short", "List<Int>"}, {"E", "List<Int>"}, {"F", "E"}}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(validatedOverValidated + tc.src)
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			var rec *analysis.SubtypeLiteral
			for _, r := range fa.SubtypeLiterals {
				if analysis.Elaborate(r.Type).String() == tc.as {
					rec = r
				}
			}
			if rec == nil {
				t.Fatalf("no literal is recorded as %s: %v", tc.as, recordedLiterals(t, fa))
			}
			if len(rec.Steps) != len(tc.steps) {
				t.Fatalf("%d steps, want %d", len(rec.Steps), len(tc.steps))
			}
			for i, step := range rec.Steps {
				reads := ""
				if call, ok := step.Check.(*ast.Call); ok {
					arg := call.Args[0].(*ast.Ident)
					sym := fa.References[analysis.Pos{Line: arg.Line, Col: arg.Col}]
					if sym == nil || sym.Type == nil {
						t.Fatalf("step %d's check has no typed argument", i)
					}
					reads = analysis.Elaborate(sym.Type).String()
				}
				if got := [2]string{analysis.Elaborate(step.Type).String(), reads}; got != tc.steps[i] {
					t.Errorf("step %d = %v, want %v", i, got, tc.steps[i])
				}
			}
		})
	}
}

// What is no literal of the wrapped type is refused: a value computed when
// the program runs, with the help that names `option_from`, and a literal of
// another shape, as a mismatch.
func TestValidatedOverValidated_OtherValuesAreRefused(t *testing.T) {
	for _, tc := range []struct{ name, src, at, want, help string }{
		{"a value of the wrapped type", "fn f(a: A) -> B\n    B(a)\nend\n", "a)",
			"B(...) takes a literal: B is a validated type, and an A computed when the program runs may not satisfy its rule `fn a -> a != A[]`",
			"check the value with `B.option_from(a)`, an `Option<B>`"},
		{"a literal with a computed part", "fn f(n: Int) -> B\n    B([1, n])\nend\n", "n]",
			"B(...) takes a literal: B is a validated type, and a value computed when the program runs may not satisfy its rule `fn a -> a != A[]`",
			"check the value with `B.option_from([1, n])`, an `Option<B>`"},
		{"a scalar where the wrapped type has no unnamed literal", "fn f() -> M\n    M(5)\nend\n", "5)",
			"type mismatch: expected M, got Int",
			"M is built from a N, so its call form takes N's literal: write `M(N(...))`, or check a N with `M.option_from(...)`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := validatedOverValidated + tc.src
			fa, errs := checkSubtypeLits(src)
			if len(errs) != 1 {
				t.Fatalf("errors = %v, want one: this is admitted or refused twice", errs)
			}
			e := errs[0]
			line, col := sourcePos(t, src, tc.at)
			if e.Message != tc.want || e.Line != line || e.Col != col {
				t.Errorf("error = %d:%d %q, want %d:%d %q", e.Line, e.Col, e.Message, line, col, tc.want)
			}
			if help := strings.Join(e.Hints, "\n"); help != tc.help {
				t.Errorf("help = %q, want %q", help, tc.help)
			}
			// The rules of the declarations hold the literals `A[]`, `E[7]`
			// and `N(7)`, and nothing else is recorded.
			if got := strings.Join(recordedLiterals(t, fa), ", "); got != "A, E, N" {
				t.Errorf("recorded literals of %q, want only the declarations' own", got)
			}
		})
	}
}

// A `type` with a rule in its chain over another `type` takes that type's
// own literal in its call form: the type's call form on a literal, its
// named literal, and the unnamed literal of a type over a list, vector, set
// or map. Each is recorded once, on one node, for every rule on the way to
// the type, the innermost first.

const validatedOverType = `type Inner Int end

type Outer Inner
    when fn Inner(n) -> n < 10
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

type Ordered (Int, Int)
    when fn p -> p.first <= p.second
end

type Tight Ordered
    when fn Ordered(a, b) -> b - a < 5
end

type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

type Stock Few
    when fn Few(xs) -> List.length(xs) > 0
end

type Path Vector<Int> end

type ShortPath Path
    when fn Path(v) -> Vector.length(v) < 3
end

type Tags Set<String> end

type FewTags Tags
    when fn Tags(s) -> Set.size(s) < 3
end

type Kvs Map<String, Int>
    when fn m -> Map.size(m) < 3
end

type OneKv Kvs
    when fn Kvs(m) -> Map.size(m) < 2
end

type Box<T> List<T> end

type Full<T> Box<T>
    when fn Box(xs) -> List.length(xs) > 0
end

type UserId Int
    when fn n -> n < 100
end

subtype Admin UserId
    when fn UserId(n) -> n < 10
end

type Root Admin
    when fn UserId(n) -> n != 0
end

type Chief Admin end

enum Held
    embeds Outer
    Nothing
end

fn takes(o: Outer) -> Outer
    o
end

`

func TestValidatedOverType_EachLiteralFormIsRecordedForItsRules(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		want       []string
	}{
		{"a scalar type's call form", "_a = Outer(Inner(5))", []string{"Outer: Outer"}},
		{"a scalar type's call form in parentheses", "_a = Outer((Inner(5)))", []string{"Outer: Outer"}},
		{"a validated scalar type's call form", "_a = Smaller(Small(5))", []string{"Smaller: Small, Smaller"}},
		{"a chain of three", "_a = Smallest(Smaller(Small(5)))", []string{"Smallest: Small, Smaller, Smallest"}},
		{"a tuple type's named literal", "_a = Tight(Ordered(1, 2))", []string{"Tight: Ordered, Tight"}},
		{"a tuple type's call form", "_a = Tight(Ordered((1, 2)))", []string{"Tight: Ordered, Tight"}},
		{"a list type's call form", "_a = Stock(Few([1]))", []string{"Stock: Few, Stock"}},
		{"a list type's named literal", "_a = Stock(Few[1])", []string{"Stock: Few, Stock"}},
		{"an unnamed list", "_a = Stock([1])", []string{"Stock: Few, Stock"}},
		{"a vector type's call form", "_a = ShortPath(Path(Vector[1]))", []string{"ShortPath: ShortPath"}},
		{"a vector type's named literal", "_a = ShortPath(Path[1])", []string{"ShortPath: ShortPath"}},
		{"an unnamed literal over a vector type", "_a = ShortPath([1])", []string{"ShortPath: ShortPath"}},
		{"a set type's call form", `_a = FewTags(Tags(Set["a"]))`, []string{"FewTags: FewTags"}},
		{"a set type's named literal", `_a = FewTags(Tags["a"])`, []string{"FewTags: FewTags"}},
		{"a map type's call form", `_a = OneKv(Kvs({"a" => 1}))`, []string{"OneKv: Kvs, OneKv"}},
		{"a map type's named literal", `_a = OneKv(Kvs{"a" => 1})`, []string{"OneKv: Kvs, OneKv"}},
		{"a map type's empty literal", "_a = OneKv(Kvs{})", []string{"OneKv: Kvs, OneKv"}},
		{"an unnamed map", `_a = OneKv({"a" => 1})`, []string{"OneKv: Kvs, OneKv"}},
		{"a generic type's call form", `_a = Full(Box(["a"]))`, []string{"Full<String>: Full<String>"}},
		{"a generic type's named literal", `_a = Full(Box["a"])`, []string{"Full<String>: Full<String>"}},
		{"over a subtype of a validated type", "_a = Root(UserId(5))", []string{"Root: UserId, Admin, Root"}},
		{"a type with no rule over a subtype of a type", "_a = Chief(UserId(5))", []string{"Chief: UserId, Admin"}},
		{"an argument", "_a = takes(Outer(Inner(5)))", []string{"Outer: Outer"}},
		{"through an enum that embeds the type", "_a = Held.Outer(Inner(5))", []string{"Outer: Outer"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(validatedOverType + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedChecks(fa); !slices.Equal(got, tc.want) {
				t.Fatalf("recorded %q, want %q", got, tc.want)
			}
		})
	}
}

// What is no literal of the type wrapped is the one error that says what
// was written: a literal of what the wrapped type wraps, which is no value
// of it, with a help that names the wrapped type's call form, and a value
// of the wrapped type computed when the program runs, with the help that
// names `option_from`.
func TestValidatedOverType_WhatIsNoLiteralOfTheTypeIsRefused(t *testing.T) {
	const ofInner = "Outer is built from an Inner, so its call form takes Inner's literal: write `Outer(Inner(...))`, or check an Inner with `Outer.option_from(...)`"
	const computed = "Outer(...) takes a literal: Outer is a validated type, and an Inner computed when the program runs may not satisfy its rule `fn Inner(n) -> n < 10`"
	for _, tc := range []struct{ name, body, want, hint string }{
		{"a literal of what a scalar type wraps", "_a = Outer(5)", "type mismatch: expected Outer, got Int", ofInner},
		{"a literal of what a scalar type wraps, where the type is expected", "_a: Outer = 5", "type mismatch: expected Outer, got Int", ofInner},
		{"the call form on a computed value", "_a = Outer(Inner(n))", computed, "check the value with `Outer.option_from(Inner(n))`, an `Option<Outer>`"},
		{"a value of the wrapped type", "_a = Outer(i)", computed, "check the value with `Outer.option_from(i)`, an `Option<Outer>`"},
		{"a tuple where the wrapped type is over one", "_a = Tight((1, 2))", "type mismatch: expected Tight, got (Int, Int)",
			"Tight is built from an Ordered, so its call form takes Ordered's literal: write `Tight(Ordered(...))`, or check an Ordered with `Tight.option_from(...)`"},
		{"the elements of the tuple the wrapped type is over", "_a = Tight(1, 2)", "Tight wraps Ordered, so Tight(...) takes one argument, an Ordered; got 2", ""},
		{"a computed list in a generic type's call form", "_a = Full(Box(xs))",
			"Full(...) takes a literal: Full is a validated type, and a Box<Int> computed when the program runs may not satisfy its rule `fn Box(xs) -> List.length(xs) > 0`",
			"check the value with `Full.option_from(Box(xs))`, an `Option<Full<Int>>`"},
		{"a computed element of the wrapped type's named literal", "_a = ShortPath(Path[1, n])",
			"ShortPath(...) takes a literal: ShortPath is a validated type, and a value computed when the program runs may not satisfy its rule `fn Path(v) -> Vector.length(v) < 3`",
			"check the value with `ShortPath.option_from(Path[1, n])`, an `Option<ShortPath>`"},
		{"a literal of what the type under a subtype wraps", "_a = Root(5)", "type mismatch: expected Root, got Int",
			"Root is built from a UserId, so its call form takes UserId's literal: write `Root(UserId(...))`, or check a UserId with `Root.option_from(...)`"},
		{"a literal of what the type under a subtype wraps, with no rule added", "_a = Chief(5)", "type mismatch: expected Chief, got Int",
			"Chief is built from a UserId, so its call form takes UserId's literal: write `Chief(UserId(...))`, or check a UserId with `Chief.option_from(...)`"},
		{"through an enum that embeds the type", "_a = Held.Outer(Inner(n))",
			"Held.Outer(...) takes a literal: Outer is a validated type, and an Inner computed when the program runs may not satisfy its rule `fn Inner(n) -> n < 10`",
			"check the value with `Outer.option_from(Inner(n))`, an `Option<Outer>`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(validatedOverType + "fn f(n: Int, xs: List<Int>, i: Inner)\n    " + tc.body + "\nend\n")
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
			if got := recordedChecks(fa); len(got) != 0 {
				t.Errorf("recorded %q, want no literal", got)
			}
		})
	}
}

// A `type` over a subtype of a validated type is checked against the
// validated type's rule too: the literal builds that type's value on the
// way, and the record of the outer type is the one record on the literal.
func TestValidatedOverType_ATypeOverASubtypeOfAValidatedTypeKeepsItsRule(t *testing.T) {
	const decls = `type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

subtype NotOne Few
    when fn Few(xs) -> List.length(xs) != 1
end

type Ids NotOne
    when fn Few(xs) -> List.length(xs) != 2
end

`
	for _, body := range []string{"_a = Ids([])", "_a = Ids(Few[])", "_a = Ids(Few([]))"} {
		fa, errs := checkSubtypeLits(decls + "fn main()\n    " + body + "\nend\n")
		if len(errs) != 0 {
			t.Fatalf("%s: the checker rejects this: %v", body, errs)
		}
		if got, want := recordedChecks(fa), []string{"Ids: Few, NotOne, Ids"}; !slices.Equal(got, want) {
			t.Errorf("%s: recorded %q, want %q", body, got, want)
		}
	}
}
