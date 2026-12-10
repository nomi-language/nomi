package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A `type`'s call form on literals is a literal wherever a part of a
// literal stands (spec §4 *Literals, `try_from` and `unchecked`*): an
// element, a key, a value, a tuple's element and a validated struct's
// field, at any depth. The literal it is part of is checked against its
// rule when the program is compiled.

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
    when fn m -> Map.size(m) < 2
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
    when fn xs -> List.length(xs) < 3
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

`

func TestLiteralParts_ATypesCallFormRunsInEveryPosition(t *testing.T) {
	p, err := LoadSource("main", literalPartDecls+`fn main()
    t: Team = [UserId(1)]
    s: Squad = [UserId(1), (UserId(-2))]
    dbg (t, s, Squad[UserId(1)], Team[UserId(2)])
    dbg (Squad([UserId(3)]), Team([UserId(4)]), Outer(Squad([UserId(5)])))
    r: Row = [UserId(1)]
    dbg (r, Row[UserId(2)], Row(Vector[UserId(3)]))
    c: Crowd = Set[UserId(1)]
    dbg (c, Crowd[UserId(2)])
    b: Book = {UserId(1) => Pair(1, "x")}
    dbg (b, Book{UserId(2) => Pair((2, "y"))})
    d: Duo = (UserId(1), Small(5))
    dbg (d, Duo(UserId(2), Small(6)), Duo((UserId(3), Small(7))))
    g: Grid = [[UserId(1)], [UserId(2), UserId(3)]]
    dbg g
    p: Pairs = [(UserId(1), Pair(1, "x"))]
    dbg p
    l: Lists = [Ids[1, 2], Ids([3])]
    dbg l
    dbg (Wide(UserId(1), UserId(2)), Wide((UserId(3), UserId(4))))
    dbg Span{low: UserId(1), high: UserId(2), tags: [Small(1), Small(2)]}
end
`)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, line := range strings.Split(strings.TrimSuffix(out.String(), "\n"), "\n") {
		_, value, _ := strings.Cut(line, " = ")
		got = append(got, value)
	}
	want := []string{
		`([UserId(1)], Squad([UserId(1), UserId(-2)]), Squad([UserId(1)]), [UserId(2)])`,
		`(Squad([UserId(3)]), [UserId(4)], Outer(Squad([UserId(5)])))`,
		`(Vector[UserId(1)], Vector[UserId(2)], Vector[UserId(3)])`,
		`(Set[UserId(1)], Set[UserId(2)])`,
		`({UserId(1) => Pair(1, "x")}, {UserId(2) => Pair(2, "y")})`,
		`((UserId(1), Small(5)), (UserId(2), Small(6)), (UserId(3), Small(7)))`,
		`[[UserId(1)], [UserId(2), UserId(3)]]`,
		`[(UserId(1), Pair(1, "x"))]`,
		`[Ids([1, 2]), Ids([3])]`,
		`(Wide(UserId(1), UserId(2)), Wide(UserId(3), UserId(4)))`,
		`Span{low: UserId(1), high: UserId(2), tags: [Small(1), Small(2)]}`,
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Errorf("output =\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// A literal written from call forms that breaks a rule is one error: the
// rule of the literal it is part of, or the rule of the part's own type.
func TestLiteralParts_ALiteralOfCallFormsIsCheckedOnce(t *testing.T) {
	const small = "500 is not a Small: `fn n -> n < 100` is false"
	for _, tc := range []struct{ name, body, want string }{
		{"a list where a subtype is expected", "    t: Team = [UserId(1), UserId(2), UserId(3)]\n    dbg t\n",
			"this Team literal breaks its rule: `fn xs -> List.length(xs) < 3` is false"},
		{"a type's named literal", "    dbg Squad[UserId(1), UserId(2), UserId(3)]\n",
			"this Squad literal breaks its rule: `fn xs -> List.length(xs) < 3` is false"},
		{"the literal a type over the type takes", "    dbg Outer(Squad([UserId(1), UserId(2), UserId(3)]))\n",
			"this Outer literal breaks the rule of Squad: Outer wraps Squad, and its rule `fn xs -> List.length(xs) < 3` is false"},
		{"a map", "    b: Book = {UserId(1) => Pair(1, \"x\"), UserId(2) => Pair(2, \"y\")}\n    dbg b\n",
			"this Book literal breaks its rule: `fn m -> Map.size(m) < 2` is false"},
		{"a tuple", "    d: Duo = (UserId(1), Small(0))\n    dbg d\n", "this Duo literal breaks its rule: `fn p -> p.second != Small(0)` is false"},
		{"a tuple's element that breaks its own rule", "    dbg Duo(UserId(1), Small(500))\n", small},
		{"a list of a type's literals", "    l: Lists = [Ids[1, 2], Ids([3]), [4]]\n    dbg l\n",
			"this Lists literal breaks its rule: `fn xs -> List.length(xs) < 3` is false"},
		{"the elements of a validated tuple type", "    dbg Wide(UserId(1), UserId(1))\n",
			"this Wide literal breaks its rule: `fn p -> p.first != p.second` is false"},
		{"a validated struct", "    dbg Span{low: UserId(1), high: UserId(1), tags: []}\n",
			"this Span literal breaks its rule: `fn s -> s.low != s.high` is false"},
		{"a validated struct's field that breaks its own rule", "    dbg Span{low: UserId(1), high: UserId(2), tags: [Small(500)]}\n", small},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, literalPartDecls+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A call form that refuses a computed argument is the program's one
// diagnostic: the position that holds the call, and the literal the call
// is a part of, say nothing more about it.
func TestLiteralParts_ARefusedCallFormIsOneDiagnostic(t *testing.T) {
	const decls = `type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

subtype One Few
    when fn Few(xs) -> List.length(xs) == 1
end

type Small Int
    when fn n -> n < 100
end

subtype Smalls List<Small>
    when fn xs -> List.length(xs) < 3
end

fn f(n: Int, xs: List<Int>)
`
	const few = "Few(...) takes a literal: Few is a validated type, and a List<Int> computed when the program runs may not satisfy its rule `fn xs -> List.length(xs) < 3`"
	const small = "Small(...) takes a literal: Small is a validated type, and an Int computed when the program runs may not satisfy its rule `fn n -> n < 100`"
	for _, tc := range []struct{ name, body, want string }{
		{"where a subtype of the type is expected", "    o: One = Few(xs)\n    dbg (o, n)\n", few},
		{"in the call form of a subtype of the type", "    dbg (One(Few(xs)), n)\n", few},
		{"an element of a literal of a subtype", "    s: Smalls = [Small(n)]\n    dbg (s, xs)\n", small},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+tc.body+"end\n\nfn main()\n    f(1, [1])\nend\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// One mistake is the program's one diagnostic in three more places: the
// call form of a type with a rule spelled through an enum that embeds it, a
// pattern with an error of its own where the position needs one that can
// fail, and a field a validated struct's literal leaves out. The sound
// forms beside them run.
func TestLiteralParts_OneMistakeIsOneDiagnostic(t *testing.T) {
	const decls = `type Small Int
    when fn n -> n < 100
end

struct Span
    low:  Int
    high: Int
    when fn s -> s.low <= s.high
end

subtype Tight Span
    when fn s -> s.high - s.low < 10
end

enum Held
    embeds Small
    Plain(Int)
end

subtype Low Held
    when fn _ -> True
end

struct Point
    x: Int
    y: Int
end

struct Other
    x: Int
    y: Int
end

fn f(n: Int, p: Point) -> Int
`
	const small = "Held.Small(...) takes a literal: Small is a validated type, and an Int computed when the program runs may not satisfy its rule `fn n -> n < 100`"
	for _, tc := range []struct{ name, body, want string }{
		{"an embedded call form where a subtype of the enum is expected", "    l: Low = Held.Small(n)\n    dbg (l, p)\n    1\n", small},
		{"an embedded call form, piped, where a subtype of the enum is expected", "    l: Low = n |> Held.Small()\n    dbg (l, p)\n    1\n", small},
		{"the wrong struct in a pattern `if`", "    if Other{x:, y:} = p then x + y + n else 0\n", "struct pattern names Other, but the value is a Point"},
		{"the wrong struct in a binding with `else`", "    Other{x:, y:} = p else return n\n    x + y\n", "struct pattern names Other, but the value is a Point"},
		{"a field a validated struct's literal leaves out", "    dbg (Span{low: 1}, n, p)\n    1\n", "missing field 'high' of Span"},
		{"a field a literal of a subtype of it leaves out", "    dbg (Tight{low: 1}, n, p)\n    1\n", "missing field 'high' of Span"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+tc.body+"end\n\nfn main()\n    dbg f(1, Point{x: 1, y: 2})\nend\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
	const src = decls + `    held = Held.Small(5)
    piped = 7 |> Held.Small()
    tight = Tight{low: 1, high: 2}
    dbg (held, piped, tight)
    if Point{x: 1, y:} = p then y + n else 0
end

fn main()
    dbg f(1, Point{x: 1, y: 2})
end
`
	p, err := LoadSource("main", src)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	const want = "dbg line 38: (held, piped, tight) = (Small(5), Small(7), Span{low: 1, high: 2})\ndbg line 43: f(1, Point{x: 1, y: 2}) = 3\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}
