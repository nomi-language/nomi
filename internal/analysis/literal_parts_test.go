package analysis_test

import (
	"slices"
	"testing"
)

// What a literal is has one rule (spec §4 *Literals, `try_from` and
// `unchecked`*), read at the top of a literal and at every part of it: a
// number, string, codepoint or Bool, a list, vector, set, map, tuple,
// range or struct literal of literals, a variant on literals, and the call
// form or named literal of a `type` on literals. So a `type`'s call form
// is a literal as an element, a key, a value, a tuple's element and a
// validated struct's field, at any depth.

const literalPartDecls = `type UserId Int end

type Pair (Int, String) end

type Small Int
    when fn n -> n < 100
end

type Ids List<Int> end

subtype Team List<UserId>
    when fn xs -> List.length(xs) < 3
end

type Squad List<UserId>
    when fn xs -> List.length(xs) < 3
end

subtype Row Vector<UserId>
    when fn v -> Vector.length(v) < 3
end

subtype Crowd Set<UserId>
    when fn s -> Set.size(s) < 3
end

subtype Book Map<UserId, Pair>
    when fn m -> Map.size(m) < 3
end

subtype Duo (UserId, Small)
    when fn p -> p.second != Small(0)
end

subtype Grid List<List<UserId>>
    when fn xs -> List.length(xs) < 3
end

subtype Pairs List<(UserId, Pair)>
    when fn xs -> List.length(xs) < 3
end

subtype Lists List<Ids>
    when fn xs -> List.length(xs) < 4
end

type Wide (UserId, UserId)
    when fn p -> p.first != p.second
end

type Outer Squad
    when fn Squad(xs) -> List.length(xs) > 0
end

struct Span
    low:  UserId
    high: UserId
    tags: List<Small>
    when fn s -> s.low != s.high
end

struct Point
    x: Int
    y: Int
end

subtype Line List<Point>
    when fn xs -> List.length(xs) < 3
end

fn id(n: Int) -> UserId
    UserId(n)
end

`

// The declarations record the `Small(0)` of Duo's rule.
const literalPartDeclRecord = "Small: Small"

func TestLiteralParts_ATypesCallFormIsALiteralInEveryPosition(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		want       []string
	}{
		{"an element where a subtype of a list is expected", "_a: Team = [UserId(1)]", []string{"Team: Team"}},
		{"an element in parentheses and a negated number", "_a: Team = [(UserId(1)), UserId(-2)]", []string{"Team: Team"}},
		{"an element where a type with a rule is expected", "_a: Squad = [UserId(1)]", []string{"Squad: Squad"}},
		{"an element of the subtype's named literal", "_a = Team[UserId(1)]", []string{"Team: Team"}},
		{"an element of the type's named literal", "_a = Squad[UserId(1)]", []string{"Squad: Squad"}},
		{"an element in the subtype's call form", "_a = Team([UserId(1)])", []string{"Team: Team"}},
		{"an element in the type's call form", "_a = Squad([UserId(1)])", []string{"Squad: Squad"}},
		{"an element of a literal a type over the type takes", "_a = Outer(Squad([UserId(1)]))", []string{"Outer: Squad, Outer"}},
		{"an element of a vector", "_a: Row = [UserId(1)]", []string{"Row: Row"}},
		{"an element of a vector in the call form", "_a = Row(Vector[UserId(1)])", []string{"Row: Row"}},
		{"an element of a set", "_a: Crowd = Set[UserId(1)]", []string{"Crowd: Crowd"}},
		{"an element of a set's named literal", "_a = Crowd[UserId(1)]", []string{"Crowd: Crowd"}},
		{"a map's key and value", `_a: Book = {UserId(1) => Pair(1, "x")}`, []string{"Book: Book"}},
		{"a map's key and value under its name", `_a = Book{UserId(1) => Pair((1, "x"))}`, []string{"Book: Book"}},
		{"a tuple's elements", "_a: Duo = (UserId(1), Small(5))", []string{"Duo: Duo", "Small: Small"}},
		{"a tuple's elements in the call form", "_a = Duo(UserId(1), Small(5))", []string{"Duo: Duo", "Small: Small"}},
		{"a tuple in the call form", "_a = Duo((UserId(1), Small(5)))", []string{"Duo: Duo", "Small: Small"}},
		{"an element of a nested list", "_a: Grid = [[UserId(1)], [UserId(2), UserId(3)]]", []string{"Grid: Grid"}},
		{"an element of a tuple in a list", `_a: Pairs = [(UserId(1), Pair(1, "x"))]`, []string{"Pairs: Pairs"}},
		{"a named literal, a call form and an unnamed literal as elements", "_a: Lists = [Ids[1, 2], Ids([3]), [4]]", []string{"Lists: Lists"}},
		{"the elements of a validated tuple type", "_a = Wide(UserId(1), UserId(2))", []string{"Wide: Wide"}},
		{"a tuple given to a validated tuple type", "_a = Wide((UserId(1), UserId(2)))", []string{"Wide: Wide"}},
		{"a validated struct's fields", "_a = Span{low: UserId(1), high: UserId(2), tags: [Small(1)]}", []string{"Small: Small", "Span: Span"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(literalPartDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			want := append([]string{literalPartDeclRecord}, tc.want...)
			slices.Sort(want)
			if got := recordedChecks(fa); !slices.Equal(got, want) {
				t.Fatalf("recorded %q, want %q", got, want)
			}
		})
	}
}

// A part that is no literal is the one error, which names the innermost
// part that is none: the computed argument of a call form, a call of a
// function, a spread, a computed field of a struct literal, the value a
// struct update spreads.
func TestLiteralParts_APartThatIsNoLiteralIsNamed(t *testing.T) {
	elements := func(name, kind, part string) string {
		return name + " is " + kind + ": a literal of it is checked when the program is compiled, so each of its elements is a literal, and `" + part + "` is not"
	}
	for _, tc := range []struct{ name, body, want string }{
		{"a call form on a computed value", "_a: Team = [UserId(n)]", elements("Team", "a subtype", "n")},
		{"a call form on a computed value, under the type's name", "_a = Squad[UserId(1), UserId(n)]", elements("Squad", "a validated type", "n")},
		{"a call of a function", "_a: Team = [id(1)]", elements("Team", "a subtype", "id(1)")},
		{"a spread", "_a: Team = [UserId(1), ..xs]", elements("Team", "a subtype", "xs")},
		{"a computed part of a nested call form", "_a: Lists = [Ids([1, n])]", elements("Lists", "a subtype", "n")},
		{"a computed key", `_a: Book = {UserId(n) => Pair(1, "x")}`, elements("Book", "a subtype", "n")},
		{"a computed part of a value", `_a: Book = {UserId(1) => Pair(n, "x")}`, elements("Book", "a subtype", "n")},
		{"a computed element of a tuple", `_a: Pairs = [(UserId(n), Pair(1, "x"))]`, elements("Pairs", "a subtype", "n")},
		{"a computed element in the call form", "_a = Wide(UserId(1), UserId(n))", elements("Wide", "a validated type", "n")},
		{"a computed field of a struct literal", "_a: Line = [Point{x: 1, y: n}]", elements("Line", "a subtype", "n")},
		{"a struct update", "_a: Line = [{..p, x: 1}]", elements("Line", "a subtype", "p")},
		{"a computed part of a validated struct's field", "_a = Span{low: UserId(n), high: UserId(2), tags: []}",
			"Span is a validated struct: a literal of it is checked when the program is compiled, so each field is a literal, and `low` is not"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(literalPartDecls + "fn f(n: Int, xs: List<UserId>, p: Point)\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
			if got := recordedChecks(fa); !slices.Equal(got, []string{literalPartDeclRecord}) {
				t.Errorf("recorded %q, want only the declarations' own", got)
			}
		})
	}
}
