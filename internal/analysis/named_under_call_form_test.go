package analysis_test

import (
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A literal headed by the name of a subtype says it is that subtype, and
// must satisfy that subtype's rules wherever it is written. Given to a call
// form that builds another type from it, its record holds the rules of the
// subtype it names beside the rules of the type the call form builds, each
// once.

const namedUnderDecls = `subtype S List<String>
    when fn xs -> List.length(xs) < 4
end

subtype S3 S
    when fn xs -> List.length(xs) < 2
end

type Over S
    when fn xs -> List.length(xs) < 3
end

type Plain S end

enum Held
    embeds Over
end

type Few List<Int>
    when fn xs -> List.length(xs) < 5
end

subtype One Few
    when fn Few(xs) -> List.length(xs) < 2
end

type B Few
    when fn Few(xs) -> List.length(xs) < 4
end

type C B
    when fn B(Few(xs)) -> List.length(xs) < 3
end

struct Point
    x: Int
    y: Int
end

subtype Right Point
    when fn p -> p.x >= 0
end

subtype Far Right
    when fn p -> p.x >= 10
end

type Wrap Right
    when fn p -> p.y >= 0
end

subtype Kv Map<String, Int>
    when fn m -> Map.size(m) < 3
end

subtype Kv1 Kv
    when fn m -> Map.size(m) < 2
end

type Table Kv
    when fn m -> Map.size(m) < 3
end

subtype G<T> List<T>
    when fn xs -> List.length(xs) < 4
end

subtype G3<T> G<T>
    when fn xs -> List.length(xs) < 2
end

type GOver<T> G<T>
    when fn xs -> List.length(xs) < 3
end

`

// recordedSteps spells each recorded literal as its type and its steps in
// order, a step of the subtype the literal names as `Rule as Subtype`.
func recordedSteps(fa *analysis.FileAnalysis) []string {
	var got []string
	for _, rec := range fa.SubtypeLiterals {
		var steps []string
		for _, step := range rec.Steps {
			s := analysis.Elaborate(step.Type).String()
			if step.Of != nil {
				s += " as " + analysis.Elaborate(step.Of).String()
			}
			steps = append(steps, s)
		}
		got = append(got, analysis.Elaborate(rec.Type).String()+": "+strings.Join(steps, ", "))
	}
	slices.Sort(got)
	return got
}

func TestSubtypeLiteral_ANamedLiteralUnderACallFormKeepsItsOwnRules(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		want       []string
	}{
		{"a type with a rule over the subtype's parent", `_a = Over(S3["a"])`, []string{"Over: S, S3 as S3, Over"}},
		{"through an enum that embeds the type", `_a = Held.Over(S3["a"])`, []string{"Over: S, S3 as S3, Over"}},
		{"a type over a validated type, given a subtype of it", `_a = B(One[1])`, []string{"B: Few, One as One, B"}},
		{"through the call form of a type between", `_a = C(B(One[1]))`, []string{"C: Few, One as One, B, C"}},
		{"a struct subtype's literal", `_a = Wrap(Far{x: 10, y: 2})`, []string{"Wrap: Right, Far as Far, Wrap"}},
		{"a map subtype's literal", `_a = Table(Kv1{"a" => 1})`, []string{"Table: Kv, Kv1 as Kv1, Table"}},
		{"a map subtype's empty literal", `_a = Table(Kv1{})`, []string{"Table: Kv, Kv1 as Kv1, Table"}},
		{"a generic subtype's literal", `_a = GOver(G3["a"])`, []string{"GOver<String>: G<String>, G3<String> as G3<String>, GOver<String>"}},
		// The forms whose record held every rule already are as they were.
		{"the type's own parent named", `_a = Over(S["a"])`, []string{"Over: S, Over"}},
		{"a type with no rule keeps the literal's own record", `_a = Plain(S3["a"])`, []string{"S3: S, S3"}},
		{"the validated type's own literal", `_a = B(Few[1])`, []string{"B: Few, B"}},
		{"where the parent is expected", `_a: S = S3["a"]`, []string{"S3: S, S3"}},
		{"an element of a collection", `_a: List<S> = [S3["a"]]`, []string{"S3: S, S3"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(namedUnderDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedSteps(fa); !slices.Equal(got, tc.want) {
				t.Fatalf("recorded %q, want %q", got, tc.want)
			}
		})
	}
}

// A step of the subtype the literal names is found from that subtype: its
// path starts there, and a generic one is checked by a call of its own.
func TestSubtypeLiteral_AStepOfTheNamedSubtypeStartsAtIt(t *testing.T) {
	fa, errs := checkSubtypeLits(namedUnderDecls + "fn main()\n    _a = GOver(G3[\"a\"])\nend\n")
	if len(errs) != 0 {
		t.Fatalf("the checker rejects this: %v", errs)
	}
	if len(fa.SubtypeLiterals) != 1 {
		t.Fatalf("recorded %d literals, want 1", len(fa.SubtypeLiterals))
	}
	for _, rec := range fa.SubtypeLiterals {
		checks := map[any]bool{}
		for _, step := range rec.Steps {
			if step.Check == nil {
				t.Errorf("the step %s has no check call", analysis.Elaborate(step.Type))
			}
			if checks[step.Check] {
				t.Errorf("the step %s shares its check call with another", analysis.Elaborate(step.Type))
			}
			checks[step.Check] = true
			if step.Of != nil && len(step.Via) != 0 {
				t.Errorf("the step %s of %s has the path %v, want none: it is the named subtype's own rule",
					analysis.Elaborate(step.Type), analysis.Elaborate(step.Of), step.Via)
			}
		}
	}
}

// A literal that names a subtype is one literal in its two spellings, the
// name in front of the brackets and the name called on the literal (spec §4
// *Literals, `try_from` and `unchecked`*: the call form or named literal of
// a subtype whose every part is a literal). Given to the call form of a
// `type` with a rule, each is recorded once with the same steps, in a call
// form, an annotated binding, an argument and a part of a collection.
func TestSubtypeLiteral_TheCallFormSpellingIsTheNamedLiteral(t *testing.T) {
	const decls = namedUnderDecls + `subtype Small Int
    when fn n -> n < 100
end

type Percent Int
    when fn n -> n <= 100
end

fn same<T>(x: T) -> T
    x
end

`
	for _, tc := range []struct{ name, ty, named, called, want string }{
		{"a subtype of a list", "Over", `Over(S3["a"])`, `Over(S3(["a"]))`, "Over: S, S3 as S3, Over"},
		{"through an enum that embeds the type", "Held", `Held.Over(S3["a"])`, `Held.Over(S3(["a"]))`, "Over: S, S3 as S3, Over"},
		{"a subtype of a validated type", "B", `B(One[1])`, `B(One([1]))`, "B: Few, One as One, B"},
		{"a subtype of a validated type, over its literal", "B", `B(One(Few[1]))`, `B(One(Few([1])))`, "B: Few, One as One, B"},
		{"through the call form of a type between", "C", `C(B(One[1]))`, `C(B(One([1])))`, "C: Few, One as One, B, C"},
		{"a subtype of a struct", "Wrap", `Wrap(Far{x: 10, y: 2})`, `Wrap(Far({x: 10, y: 2}))`, "Wrap: Right, Far as Far, Wrap"},
		{"a subtype of a struct, over the struct's literal", "Wrap", `Wrap(Far{x: 10, y: 2})`, `Wrap(Far(Point{x: 10, y: 2}))`, "Wrap: Right, Far as Far, Wrap"},
		{"a subtype of a map", "Table", `Table(Kv1{"a" => 1})`, `Table(Kv1({"a" => 1}))`, "Table: Kv, Kv1 as Kv1, Table"},
		{"a generic subtype", "GOver<String>", `GOver(G3["a"])`, `GOver(G3(["a"]))`, "GOver<String>: G<String>, G3<String> as G3<String>, GOver<String>"},
	} {
		for _, pos := range []struct{ name, before, after string }{
			{"a call form", "_a = ", ""},
			{"an annotated binding", "_a: " + tc.ty + " = ", ""},
			{"an argument", "_a = same(", ")"},
			{"a part of a collection", "_a = [", "]"},
		} {
			t.Run(tc.name+", "+pos.name, func(t *testing.T) {
				for _, form := range []string{tc.named, tc.called} {
					fa, errs := checkSubtypeLits(decls + "fn main()\n    " + pos.before + form + pos.after + "\nend\n")
					if len(errs) != 0 {
						t.Fatalf("the checker rejects `%s`: %v", form, errs)
					}
					if got := recordedSteps(fa); !slices.Equal(got, []string{tc.want}) {
						t.Errorf("`%s` records %q, want the one %q", form, got, tc.want)
					}
				}
			})
		}
	}
	// A subtype of no collection has the call form alone.
	fa, errs := checkSubtypeLits(decls + "fn main()\n    _a = Percent(Small(5))\nend\n")
	if len(errs) != 0 {
		t.Fatalf("the checker rejects `Percent(Small(5))`: %v", errs)
	}
	if got, want := recordedSteps(fa), []string{"Percent: Small as Small, Percent"}; !slices.Equal(got, want) {
		t.Errorf("`Percent(Small(5))` records %q, want %q", got, want)
	}
}

// What the named literal is refused for, the call form spelling is refused
// for, each with one error: a part that is no literal is the named
// subtype's own error, and a subtype that is none of what a `type` with no
// rule wraps is a literal of another type in both spellings.
func TestSubtypeLiteral_TheCallFormSpellingIsRefusedAsTheNamedLiteral(t *testing.T) {
	const decls = namedUnderDecls + `subtype Sub List<String>
    when fn xs -> List.length(xs) < 5
end

`
	for _, tc := range []struct{ name, sig, form, want string }{
		{"a computed list under the subtype's call form", "xs: List<String>", "Over(S3(xs))",
			"S3(...) takes a literal: S3 is a subtype, and a List<String> computed when the program runs may not satisfy its rule"},
		{"a computed element, named", "x: String", "Over(S3[x])",
			"S3 is a subtype: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `x` is not"},
		{"a computed element, called", "x: String", "Over(S3([x]))",
			"S3 is a subtype: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `x` is not"},
		{"another subtype under a type with no rule, named", "", `Plain(Sub["a"])`,
			"Plain(...) takes a literal of List<String>, and `Sub[\"a\"]` is a literal of Sub"},
		{"another subtype under a type with no rule, called", "", `Plain(Sub(["a"]))`,
			"Plain(...) takes a literal of List<String>, and `Sub([\"a\"])` is a literal of Sub"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(decls + "fn f(" + tc.sig + ")\n    _a = " + tc.form + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits `%s`; want %q", tc.form, tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("`%s`: errors %v, want the one %q", tc.form, errs, tc.want)
			}
		})
	}
}
