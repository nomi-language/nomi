package analysis_test

import (
	"testing"
)

// A value of a subtype is its base's value for reads and patterns (spec §4
// *Subtypes*, *Subtype patterns*): a field read, a struct, variant, tuple
// and string prefix pattern, the base distinct type's own pattern, a
// struct update, and coverage over a subtype of an enum each read the
// value as its base. A subtype of a collection is named in front of a
// bracket or brace pattern as it is in front of the literal.

const subtypeBaseDecls = `struct Point
    x: Int
    y: Int
end

subtype Right Point
    when fn p -> p.x >= 0
end

subtype Upper Right
    when fn p -> p.y >= 0
end

enum Shape
    Circle(Float)
    Rect {w: Float, h: Float}
    Dot
end

subtype Round Shape
    when fn s -> not (s is .Rect{})
end

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

type Id Int end

subtype SmallId Id
    when fn id -> id != Id(0)
end

subtype Short<T> List<T>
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

subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

type Ids NonEmptyList<Int> end

type Path NonEmptyVector<Int> end

type Kvs NonEmptyMap<String, Int> end

type Meters Int end

fn short(xs: Short<Int>) -> Int
    List.length(xs)
end

fn first(xs: NonEmptyList<Int>) -> Int
    NonEmptyList.first(xs)
end

fn text(s: String) -> Int
    String.length(s)
end

`

// Each read and pattern takes a value of a subtype apart as its base's.
func TestSubtypeBase_ReadsAndPatternsTakeTheBasesValue(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"a field read", "fn f(r: Right) -> Int\n    r.x + r.y\nend\n"},
		{"a field read through two subtypes", "fn f(u: Upper) -> Int\n    u.x\nend\n"},
		{"a field accessor", "fn f(rs: List<Right>) -> List<Int>\n    Iter.map(rs, .x) |> Iter.to_list()\nend\n"},
		{"a tuple item", "fn f(a: Asc) -> Int\n    a.second - a.first\nend\n"},
		{"a struct pattern", "fn f(r: Right) -> Int\n    Point{x:, y:} = r\n    x + y\nend\n"},
		{"an anonymous struct pattern", "fn f(r: Right) -> Int\n    {x:, ..} = r\n    x\nend\n"},
		{"a struct pattern in a parameter", "fn f(Point{x:, y:}: Right) -> Int\n    x + y\nend\n"},
		{"a variant pattern, every variant of the enum", "fn f(r: Round) -> Float\n    case r\n        .Circle(radius) -> radius\n        .Rect{w:, h:}   -> w * h\n        .Dot            -> 0.0\n    end\nend\n"},
		{"a qualified variant pattern", "fn f?(r: Round) -> Bool\n    case r\n        Shape.Dot -> True\n        _         -> False\n    end\nend\n"},
		{"a variant pattern in an is test", "fn f?(r: Round) -> Bool\n    r is .Dot\nend\n"},
		{"a variant pattern with a fallback", "fn f(r: Round) -> Float\n    .Circle(radius) = r else 0.0\n    radius\nend\n"},
		{"a variant pattern under the subtype's name", "fn f(s: Shape) -> Int\n    case s\n        Round(.Circle(_)) -> 1\n        _                 -> 0\n    end\nend\n"},
		{"a tuple pattern", "fn f(a: Asc) -> Int\n    (low, high) = a\n    high - low\nend\n"},
		{"a tuple pattern in a parameter", "fn f((low, high): Asc) -> Int\n    high - low\nend\n"},
		{"a tuple pattern under the subtype's name", "fn f(a: Asc) -> Int\n    Asc((low, high)) = a\n    high - low\nend\n"},
		{"a tuple pattern under the name over the base", "fn f(t: (Int, Int)) -> Int\n    if Asc((low, high)) = t then high - low else 0\nend\n"},
		{"a string prefix pattern", "fn f(s: NonEmptyString) -> String\n    case s\n        \"a\" + rest -> rest\n        _          -> s\n    end\nend\n"},
		{"the base distinct type's pattern", "fn f(s: SmallId) -> Int\n    Id(n) = s\n    n\nend\n"},
		{"the base distinct type's pattern in a parameter", "fn f(Id(n): SmallId) -> Int\n    n\nend\n"},
		{"a literal pattern", "fn f(p: Port) -> Int\n    case p\n        80 -> 1\n        _  -> 0\n    end\nend\n"},
		{"a struct update gives the base", "fn f(r: Right) -> Point\n    {..r, x: 1}\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, subtypeBaseDecls+tc.src)
		})
	}
}

// What such a read or pattern cannot do is the base's error.
func TestSubtypeBase_ErrorsAreTheBases(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"a field the struct lacks", "fn f(r: Right) -> Int\n    r.z\nend\n", "struct 'Point' has no field 'z'"},
		{"a case that misses a variant of the enum", "fn f(r: Round) -> Float\n    case r\n        .Circle(radius) -> radius\n        .Dot            -> 0.0\n    end\nend\n",
			"non-exhaustive case on Round: missing Rect{..}"},
		{"a variant the enum lacks", "fn f(r: Round) -> Int\n    case r\n        .Square -> 1\n        _       -> 0\n    end\nend\n", "variant Square not found in enum Shape"},
		{"a variant pattern that can fail in a binding", "fn f(r: Round) -> Float\n    .Circle(radius) = r\n    radius\nend\n", "this pattern can fail to match a value of type Round"},
		{"a tuple pattern of another arity", "fn f(a: Asc) -> Int\n    (low, mid, high) = a\n    low + mid + high\nend\n", "tuple pattern has 3 elements but expected 2"},
		{"a tuple pattern over a subtype of an Int", "fn f(p: Port) -> Int\n    (a, b) = p\n    a + b\nend\n", "tuple pattern requires a tuple type, got Int"},
		{"a literal of another type", "fn f(p: Port) -> Int\n    case p\n        \"a\" -> 1\n        _   -> 0\n    end\nend\n", "pattern \"a\" is a String, but the value is an Int"},
		{"another distinct type's pattern", "fn f(s: SmallId) -> Int\n    Meters(n) = s\n    n\nend\n", "pattern names Meters, but the value is an Id"},
		{"a struct update is no value of the subtype", "fn f(r: Right) -> Right\n    {..r, x: 1}\nend\n", "expected Right, got Point"},
		{"a string prefix over a subtype of an Int", "fn f(p: Port) -> Int\n    case p\n        \"a\" + rest -> text(rest)\n        _          -> 0\n    end\nend\n", "string prefix pattern requires a String scrutinee, got Int"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(subtypeBaseDecls + tc.src)
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// A subtype of a struct named in front of a brace pattern is the subtype's
// pattern over the unnamed one, as it is in front of the literal: it tests
// the rule over a value of the struct and always passes it over a value of
// the subtype.
func TestSubtypeBase_ANamedStructPatternIsTheSubtypesPattern(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"over the subtype in a binding", "fn f(r: Right) -> Int\n    Right{x:, y:} = r\n    x + y\nend\n"},
		{"over the subtype in a parameter", "fn f(Right{x:, y:}: Right) -> Int\n    x + y\nend\n"},
		{"a parameter typed by its pattern's head", "fn f(Right{x:, y:}) -> Int\n    x + y\nend\n"},
		{"over the struct in a case", "fn f(p: Point) -> Int\n    case p\n        Right{x:, y: 0} -> x\n        Right{x:, y:}   -> x + y\n        {x:, y: _}      -> x\n    end\nend\n"},
		{"over the struct in a pattern if", "fn f(p: Point) -> Int\n    if Right{x:, y: _} = p then x else 0\nend\n"},
		{"over the struct in a binding with else", "fn f(p: Point) -> Int\n    Right{x:, y: _} = p else return 0\n    x\nend\n"},
		{"over the struct in an is test", "fn f?(p: Point) -> Bool\n    p is Right{x: 1, y: _}\nend\n"},
		{"it narrows the value in its arm", "fn f(p: Point) -> Int\n    case p\n        Right{x: _, y: _} -> right(p)\n        _                 -> 0\n    end\nend\n"},
		{"its as name is the subtype", "fn f(p: Point) -> Int\n    case p\n        Right{x: _, y: _} as r -> right(r)\n        _                      -> 0\n    end\nend\n"},
		{"a subtype of a subtype over the struct", "fn f(p: Point) -> Int\n    if Upper{x:, y:} = p then x + y else 0\nend\n"},
		{"a subtype of a subtype over the subtype between", "fn f(r: Right) -> Int\n    if Upper{x:, y:} = r then x + y else 0\nend\n"},
		{"over a subtype below it, always", "fn f(u: Upper) -> Int\n    Right{x:, y:} = u\n    x + y\nend\n"},
		{"nested in a variant", "fn f(m: Option<Point>) -> Int\n    case m\n        Some(Right{x:, y: _}) -> x\n        _                     -> 0\n    end\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, subtypeBaseDecls+"fn right(r: Right) -> Int\n    r.x\nend\n\n"+tc.src)
		})
	}
	for _, tc := range []struct{ name, src, want string }{
		{"over the struct it can fail", "fn f(p: Point) -> Int\n    Right{x:, y:} = p\n    x + y\nend\n", "this pattern can fail to match a value of type Point"},
		{"alone in a case over the struct", "fn f(p: Point) -> Int\n    case p\n        Right{x:, y: _} -> x\n    end\nend\n", "non-exhaustive case"},
		{"in a parameter over the struct", "fn f(Right{x:, y: _}: Point) -> Int\n    x\nend\n", "refutable pattern in parameter"},
		{"over the subtype it needs no else", "fn f(r: Right) -> Int\n    Right{x:, y: _} = r else return 0\n    x\nend\n", "this pattern always matches; remove the else"},
		{"where it did not match it proves nothing", "fn f(p: Point) -> Int\n    case p\n        Right{x: 0, y: _} -> 0\n        _                 -> right(p)\n    end\nend\n", "expected Right, got Point"},
		{"a field the struct lacks", "fn f(p: Point) -> Int\n    if Right{z:} = p then z else 0\nend\n", "field z not found in type Point"},
		{"a subtype of another struct", "fn f(o: Other) -> Int\n    Right{x:, y: _} = o\n    x\nend\n", "struct pattern names Right, but the value is a Other"},
		{"a subtype of an enum over the enum", "fn f(s: Shape) -> Int\n    if Round{w:} = s then 1 else 0\nend\n", "struct pattern requires a struct type, got Shape"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(subtypeBaseDecls + "struct Other\n    x: Int\n    y: Int\nend\n\nfn right(r: Right) -> Int\n    r.x\nend\n\n" + tc.src)
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// A subtype of a collection named in front of a bracket or brace pattern
// is the subtype's pattern over the unnamed one: it tests the rule over a
// value of the base and always passes it over a value of the subtype.
func TestSubtypeBase_ANamedCollectionPatternIsTheSubtypesPattern(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"a list over the base", "fn f(xs: List<Int>) -> Int\n    case xs\n        Short[a, b]      -> a + b\n        Short[first, ..] -> first\n        _                -> 0\n    end\nend\n"},
		{"a list over the subtype, covered by length", "fn f(xs: Short<Int>) -> Int\n    case xs\n        Short[]          -> 0\n        Short[first, ..] -> first\n    end\nend\n"},
		{"it narrows the value in its arm", "fn f(xs: List<Int>) -> Int\n    case xs\n        Short[_, ..] -> short(xs) + first(xs)\n        _            -> 0\n    end\nend\n"},
		{"it narrows the value of a pattern if", "fn f(xs: List<Int>) -> Int\n    if Short[a, _] = xs then a + short(xs) else 0\nend\n"},
		{"its as name is the subtype", "fn f(xs: List<Int>) -> Int\n    case xs\n        Short[_, ..] as s -> short(s)\n        _                 -> 0\n    end\nend\n"},
		{"a generic subtype at a type parameter", "fn f<T>(xs: List<T>) -> Option<T>\n    case xs\n        NonEmptyList[head, ..] -> Some(head)\n        _                      -> None\n    end\nend\n"},
		{"a map", "fn f(m: Map<String, Int>) -> Int\n    case m\n        Scores{\"a\" => v} -> v\n        _                -> 0\n    end\nend\n"},
		{"a vector", "fn f(v: Vector<Int>) -> Int\n    case v\n        Row[a, .., z] -> a + z\n        _             -> 0\n    end\nend\n"},
		{"a set", "fn f(s: Set<String>) -> Int\n    case s\n        Tags[\"a\", ..rest] -> Set.size(rest)\n        _                 -> 0\n    end\nend\n"},
		{"nested in a variant", "fn f(m: Option<List<Int>>) -> Int\n    case m\n        Some(Short[a]) -> a\n        _              -> 0\n    end\nend\n"},
		{"a type over a subtype of a list", "fn f(ids: Ids) -> Int\n    case ids\n        Ids[x, ..] -> x\n        Ids[]      -> 0\n    end\nend\n"},
		{"a type over a subtype of a list, unnamed", "fn f(ids: Ids) -> Int\n    [x, ..] = ids else return 0\n    x\nend\n"},
		{"a type over a subtype of a vector", "fn f(p: Path) -> Int\n    Path[a, ..] = p else return 0\n    a\nend\n"},
		{"a type over a subtype of a map", "fn f(k: Kvs) -> Int\n    Kvs{\"a\" => v} = k else return 0\n    v\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, subtypeBaseDecls+tc.src)
		})
	}
	for _, tc := range []struct{ name, src, want string }{
		{"over the base it can fail", "fn f(xs: List<Int>) -> Int\n    Short[a, b] = xs\n    a + b\nend\n", "this pattern can fail to match a value of type List<Int>"},
		{"over the subtype it can fail by length", "fn f(xs: Short<Int>) -> Int\n    Short[a, b] = xs\n    a + b\nend\n", "this pattern can fail to match a value of type Short<Int>"},
		{"alone in a case over the base", "fn f(xs: List<Int>) -> Int\n    case xs\n        Short[..] -> 1\n    end\nend\n", "non-exhaustive case: add a `_` arm"},
		{"a case over the subtype that misses a length", "fn f(xs: Short<Int>) -> Int\n    case xs\n        Short[a] -> a\n        Short[]  -> 0\n    end\nend\n", "non-exhaustive case on Short<Int>: missing [_, _, ..]"},
		{"in a parameter", "fn f(Short[a]: List<Int>) -> Int\n    a\nend\n", "refutable pattern in parameter"},
		{"a subtype of another collection", "fn f(v: Vector<Int>) -> Int\n    case v\n        Short[a] -> a\n        _        -> 0\n    end\nend\n", "vector pattern `Short[...]` requires a type over a vector, got Vector<Int>"},
		{"where it did not match it proves nothing", "fn f(xs: List<Int>) -> Int\n    case xs\n        Short[] -> 0\n        _       -> first(xs)\n    end\nend\n", "expected NonEmptyList<Int>, got List<Int>"},
		{"an element of another type", "fn f(xs: List<Int>) -> Int\n    case xs\n        Short[\"a\"] -> 1\n        _          -> 0\n    end\nend\n", "pattern \"a\" is a String, but the value is an Int"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(subtypeBaseDecls + tc.src)
			expectOnlyError(t, errs, tc.want)
		})
	}
}
