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

const namedUnderDecls = `subtype S List<String> when fn xs -> List.length(xs) < 4

subtype S3 S when fn xs -> List.length(xs) < 2

type Over S when fn xs -> List.length(xs) < 3

type Plain S

enum Held
    embeds Over
end

type Few List<Int> when fn xs -> List.length(xs) < 5

subtype One Few when fn Few(xs) -> List.length(xs) < 2

type B Few when fn Few(xs) -> List.length(xs) < 4

type C B when fn B(Few(xs)) -> List.length(xs) < 3

struct Point
    x: Int
    y: Int
end

subtype Right Point when fn p -> p.x >= 0

subtype Far Right when fn p -> p.x >= 10

type Wrap Right when fn p -> p.y >= 0

subtype Kv Map<String, Int> when fn m -> Map.size(m) < 3

subtype Kv1 Kv when fn m -> Map.size(m) < 2

type Table Kv when fn m -> Map.size(m) < 3

subtype G<T> List<T> when fn xs -> List.length(xs) < 4

subtype G3<T> G<T> when fn xs -> List.length(xs) < 2

type GOver<T> G<T> when fn xs -> List.length(xs) < 3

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
