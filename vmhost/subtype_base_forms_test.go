package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A value of a subtype is its base's value for reads and patterns (spec §4
// *Subtypes*, *Subtype patterns*). Every form the checker admits runs: a
// field read, a field accessor, a struct, variant, tuple and string prefix
// pattern, the base distinct type's own pattern, a struct update, a
// subtype of a collection named in front of a bracket or brace pattern,
// and a type over a subtype of a collection taken apart by its own name.
func TestSubtype_ReadsAndPatternsRunOnTheBasesValue(t *testing.T) {
	p, err := LoadSource("main", `import std::io

struct Point
    x: Int
    y: Int
end

subtype Right Point
    when fn p -> p.x >= 0
end

subtype Upper Right
    when fn p -> p.y >= 0
end

struct Box<T>
    value: T
    count: Int
end

subtype Full<T> Box<T>
    when fn b -> b.count > 0
end

struct Circle
    radius: Float
end

enum Shape
    embeds Circle
    Rect {w: Float, h: Float}
    Dot
end

subtype Round Shape
    when fn s -> not (s is .Rect{..})
end

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

type Id Int end

subtype SmallId Id
    when fn id -> id != Id(0)
end

subtype Short List<Int>
    when fn xs -> List.length(xs) < 3
end

subtype Scores Map<String, Int>
    when fn m -> Map.size(m) < 3
end

subtype Row Vector<Int>
    when fn v -> Vector.length(v) < 4
end

subtype Tags Set<String>
    when fn s -> Set.size(s) < 3
end

subtype Present Option<Int>
    when fn o -> Option.some?(o)
end

type Ids NonEmptyList<Int> end

type Path NonEmptyVector<Int> end

type Kvs NonEmptyMap<String, Int> end

fn area(c: Circle) -> Float
    c.radius * c.radius
end

fn upper(u: Upper) -> Int
    u.x + u.y
end

fn full<T>(f: Full<T>) -> T
    f.value
end

fn struct_pattern(r: Right) -> Int
    Point{x:, y:} = r
    x + y
end

fn record_pattern(r: Right) -> Int
    {x:, ..} = r
    x
end

fn parameter(Point{x:, y:}: Right) -> Int
    x * y
end

fn accessor(rs: List<Right>) -> List<Int>
    Iter.map(rs, .x) |> Iter.to_list()
end

fn update(r: Right) -> Point
    {..r, x: 9}
end

fn variant(value: Round) -> Float
    case value
        .Circle{radius: _} -> area(value)
        .Rect{w:, h:}      -> w * h
        .Dot               -> 0.0
    end
end

fn fallback(r: Round) -> Float
    .Circle(c) = r else Circle{radius: 0.5}
    c.radius
end

fn present(p: Present) -> Int
    case p
        Some(n) -> n
        None    -> 0
    end
end

fn tuple(a: Asc) -> Int
    (low, high) = a
    high - low
end

fn tuple_parameter((low, high): Asc) -> Int
    high - low
end

fn nested(a: Asc) -> Int
    Asc((low, high)) = a
    high - low
end

fn lambda(pairs: List<Asc>) -> List<Int>
    Iter.map(pairs, fn (low, high) -> high - low) |> Iter.to_list()
end

fn prefix(s: NonEmptyString) -> String
    case s
        "a" + rest -> rest
        _          -> s
    end
end

fn distinct(s: SmallId) -> Int
    Id(n) = s
    n
end

fn short(xs: Short) -> Int
    List.length(xs)
end

fn named_list(xs: List<Int>) -> Int
    case xs
        Short[a, b]      -> a + b
        Short[first, ..] -> first
        _                -> -1
    end
end

fn over_itself(xs: Short) -> Int
    case xs
        Short[]          -> 0
        Short[first, ..] -> first
    end
end

fn narrowed(xs: List<Int>) -> Int
    if Short[a, _] = xs then a + short(xs) else -1
end

fn as_name(xs: List<Int>) -> Int
    case xs
        Short[_, ..] as s -> short(s)
        _                 -> -1
    end
end

fn std_named<T>(xs: List<T>) -> Option<T>
    case xs
        NonEmptyList[first, ..] -> Some(first)
        _                       -> None
    end
end

fn named_map(m: Map<String, Int>) -> Int
    case m
        Scores{"a" => v} -> v
        _                -> -1
    end
end

fn named_vector(v: Vector<Int>) -> Int
    case v
        Row[a, .., z] -> a + z
        _             -> -1
    end
end

fn named_set(s: Set<String>) -> Int
    case s
        Tags["a", ..rest] -> Set.size(rest)
        _                 -> -1
    end
end

fn ids(i: Ids) -> Int
    case i
        Ids[x, ..] -> x
        Ids[]      -> 0
    end
end

fn path(p: Path) -> Int
    Path[a, ..] = p else return 0
    a
end

fn kvs(k: Kvs) -> Int
    Kvs{"a" => v} = k else return 0
    v
end

fn main()
    r = must Right.option_from(Point{x: 1, y: 2})
    io.inspect(r.x)
    io.inspect(upper(must Upper.option_from(Point{x: 3, y: 4})))
    io.inspect(full(must Full.option_from(Box{value: "v", count: 1})))
    io.inspect(struct_pattern(r))
    io.inspect(record_pattern(r))
    io.inspect(parameter(r))
    io.inspect(accessor([r]))
    io.inspect(update(r))
    io.inspect(variant(must Round.option_from(Circle{radius: 2.0})))
    io.inspect(variant(must Round.option_from(Shape.Dot)))
    io.inspect(fallback(must Round.option_from(Shape.Dot)))
    io.inspect(present(must Present.option_from(Some(4))))
    io.inspect(tuple(Asc(1, 5)))
    io.inspect(tuple_parameter(Asc(2, 9)))
    io.inspect(nested(Asc(1, 5)))
    io.inspect(lambda([Asc(1, 2), Asc(3, 9)]))
    io.inspect(prefix("abc"))
    io.inspect(distinct(must SmallId.option_from(Id(4))))
    io.inspect((named_list([1, 2]), named_list([7]), named_list([1, 2, 3]), named_list([])))
    io.inspect((over_itself([4, 5]), over_itself([])))
    io.inspect((narrowed([5, 6]), narrowed([5, 6, 7])))
    io.inspect((as_name([1]), as_name([1, 2, 3])))
    io.inspect((std_named(["a"]), std_named([] as List<String>)))
    io.inspect((named_map({"a" => 9}), named_map({"a" => 1, "b" => 2, "c" => 3})))
    io.inspect((named_vector([1, 2, 3]), named_vector([1, 2, 3, 4])))
    io.inspect((named_set(["a", "b"]), named_set(["a", "b", "c"])))
    io.inspect(ids(Ids[4, 5]))
    io.inspect(path(Path[6, 7]))
    io.inspect(kvs(Kvs{"a" => 8}))
end
`)
	if err != nil {
		t.Fatalf("the front end rejects this, or the builder declines it: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`1`,
		`7`,
		`"v"`,
		`3`,
		`1`,
		`2`,
		`[1]`,
		`Point{x: 9, y: 2}`,
		`4.0`,
		`0.0`,
		`0.5`,
		`4`,
		`4`,
		`7`,
		`4`,
		`[1, 6]`,
		`"bc"`,
		`4`,
		`(3, 7, -1, -1)`,
		`(4, 0)`,
		`(7, -1)`,
		`(1, -1)`,
		`(Some("a"), None)`,
		`(9, -1)`,
		`(4, -1)`,
		`(1, -1)`,
		`4`,
		`6`,
		`8`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}
