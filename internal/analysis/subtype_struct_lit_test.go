package analysis_test

import (
	"slices"
	"strings"
	"testing"
)

// A subtype of a struct takes the struct's literal, and a subtype of an
// enum one of the enum's variants (spec §3 *Literal forms*, §4 *Literals and
// `option_from`*): a struct literal whose every field is a
// literal, written with the struct's name, with no name, or with the
// subtype's own name in front of the braces, and a variant with literal
// payloads, each where the subtype is expected or in the subtype's call
// form. Each is recorded for the check of the rules on the subtype's chain
// (FileAnalysis.SubtypeLiterals), a validated struct's first.

const subtypeOfStructDecls = `struct Point
    x: Int
    y: Int = 7
end

subtype Right Point
    when fn p -> p.x >= 0
end

subtype Far Right
    when fn p -> p.x > 100
end

struct Span
    low:  Int
    high: Int
    when fn s -> s.low <= s.high
end

subtype Tight Span
    when fn s -> s.high - s.low < 3
end

struct Box<T>
    item: T
    n:    Int
end

subtype Full<T> Box<T>
    when fn b -> b.n > 0
end

subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

struct Server
    port: Port
    name: String
end

subtype Local Server
    when fn s -> s.name == "localhost"
end

type Wrapped Point end

subtype Good Wrapped
    when fn Wrapped(p) -> p.x == p.y
end

type Checked Point
    when fn p -> p.y > 0
end

type Kept Right end

subtype Line List<Point>
    when fn ps -> List.length(ps) < 3
end

subtype Named Map<String, Point>
    when fn m -> Map.size(m) < 3
end

subtype Twin (Point, Point)
    when fn t -> t.first.x == t.second.x
end

struct Segment
    from: Point
    to:   Point
    when fn s -> s.from != s.to
end

enum Shape
    Circle(Float)
    Square {side: Float}
    Dot
end

subtype Round Shape
    when fn s -> not (s is .Square{..})
end

subtype Shapes List<Shape>
    when fn ss -> List.length(ss) < 4
end

subtype Present<T> Option<T>
    when fn o -> Option.some?(o)
end

struct Other
    x: Int
end

fn take(r: Right) -> Int
    r.x
end

fn held<T>(b: Full<T>) -> T
    b.item
end

`

// Each form of a literal of a subtype of a struct checks, and is recorded
// once, on one node, for every rule on the subtype's chain.
func TestSubtypeOfStruct_EachLiteralFormIsRecordedForItsRules(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		want       []string
	}{
		{"the subtype's name in front of the braces", "_a = Right{x: 1, y: 2}", []string{"Right: Right"}},
		{"the struct's literal where the subtype is expected", "_a: Right = Point{x: 1, y: 2}", []string{"Right: Right"}},
		{"the unnamed literal where the subtype is expected", "_a: Right = {x: 1, y: 2}", []string{"Right: Right"}},
		{"the struct's literal in the call form", "_a = Right(Point{x: 1, y: 2})", []string{"Right: Right"}},
		{"the unnamed literal in the call form", "_a = Right({x: 1, y: 2})", []string{"Right: Right"}},
		{"the subtype's named literal in its call form", "_a = Right(Right{x: 1, y: 2})", []string{"Right: Right"}},
		{"a field left to its default", "_a = Right{x: 1}", []string{"Right: Right"}},
		{"an argument", "_a = take(Point{x: 1})", []string{"Right: Right"}},
		{"an unnamed argument", "_a = take({x: 1})", []string{"Right: Right"}},
		{"an element", "_a: List<Right> = [Point{x: 1}, {x: 2}, Right{x: 3}]", []string{"Right: Right", "Right: Right", "Right: Right"}},
		{"an argument of a generic call", "_a: Option<Right> = Some(Point{x: 1})", []string{"Right: Right"}},
		{"a subtype of a subtype of a struct", "_a = Far{x: 101}", []string{"Far: Right, Far"}},
		{"a subtype of a subtype, from the struct's literal", "_a: Far = Point{x: 101}", []string{"Far: Right, Far"}},
		{"a subtype of a validated struct, both rules", "_a = Tight{low: 1, high: 2}", []string{"Tight: Span, Tight"}},
		{"a validated struct's literal where its subtype is expected", "_a: Tight = Span{low: 1, high: 2}", []string{"Tight: Span, Tight"}},
		{"a validated struct's literal in its subtype's call form", "_a = Tight(Span{low: 1, high: 2})", []string{"Tight: Span, Tight"}},
		{"a generic struct, its argument from the fields", `_a = Full{item: "a", n: 1}`, []string{"Full<String>: Full<String>"}},
		{"a generic struct's literal where an instance is expected", "_a: Full<Int> = Box{item: 1, n: 1}", []string{"Full<Int>: Full<Int>"}},
		{"a generic struct's literal in the call form", "_a = Full(Box{item: 1.5, n: 1})", []string{"Full<Float>: Full<Float>"}},
		{"a generic struct's literal as a generic call's argument", `_a = held(Box{item: "a", n: 1})`, []string{"Full<String>: Full<String>"}},
		{"a field of a subtype type is checked too", `_a = Local{port: 8080, name: "localhost"}`, []string{"Local: Local", "Port: Port"}},
		{"the base a type over a struct", "_a: Good = Wrapped(Point{x: 1, y: 1})", []string{"Good: Good"}},
		{"the base a type over a struct, in the call form", "_a = Good(Wrapped(Point{x: 1, y: 1}))", []string{"Good: Good"}},
		{"a validated type over a struct", "_a = Checked(Point{x: 1, y: 1})", []string{"Checked: Checked"}},
		{"a validated type over a struct, from the unnamed literal", "_a = Checked({x: 1, y: 1})", []string{"Checked: Checked"}},
		{"a type over a subtype of a struct, as the subtype's literal", "_a = Kept(Point{x: 1})", []string{"Right: Right"}},
		{"a subtype of a type over a struct, under its name", "_a = Good{x: 1, y: 1}", []string{"Good: Good"}},
		{"a validated type over a struct, under its name", "_a = Checked{x: 1, y: 1}", []string{"Checked: Checked"}},
		{"a type over a subtype of a struct, under its name", "_a = Kept{x: 1}", []string{"Kept: Right"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(subtypeOfStructDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedChecks(fa); !slices.Equal(got, tc.want) {
				t.Fatalf("recorded %q, want %q", got, tc.want)
			}
		})
	}
}

// A struct literal and a variant are literals as a part of a literal, at
// any depth: an element, a map's value, a tuple's item, a struct's field.
func TestSubtypeOfStruct_AStructLiteralAndAVariantAreLiteralParts(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		want       []string
	}{
		{"struct literals as elements", "_a: Line = [Point{x: 1, y: 2}, {x: 3}]", []string{"Line: Line"}},
		{"struct literals under the subtype's name", "_a = Line[Point{x: 1}]", []string{"Line: Line"}},
		{"a struct literal as a map's value", `_a: Named = {"a" => Point{x: 1}}`, []string{"Named: Named"}},
		{"struct literals as a tuple's items", "_a: Twin = (Point{x: 1}, Point{x: 1, y: 9})", []string{"Twin: Twin"}},
		{"struct literals as a validated struct's fields", "_a = Segment{from: Point{x: 1}, to: {x: 2}}", []string{"Segment: Segment"}},
		{"variants as elements", "_a: Shapes = [.Dot, .Circle(1.0), Shape.Square{side: 2.0}, Shape.Dot]", []string{"Shapes: Shapes"}},
		{"a variant under the subtype's name", "_a = Shapes[.Square{side: 1.0}]", []string{"Shapes: Shapes"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(subtypeOfStructDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedChecks(fa); !slices.Equal(got, tc.want) {
				t.Fatalf("recorded %q, want %q", got, tc.want)
			}
		})
	}
}

// A literal of a subtype of an enum is one of the enum's variants with
// literal payloads, where the subtype is expected or in its call form. A
// subtype of an enum has no named literal: a variant names its enum or
// takes it from its position, and neither is a bracket or a brace after a
// type's name.
func TestSubtypeOfEnum_AVariantIsItsLiteral(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		want       []string
	}{
		{"a dot-leading variant with a payload", "_a: Round = .Circle(1.0)", []string{"Round: Round"}},
		{"a qualified variant with a payload", "_a: Round = Shape.Circle(1.0)", []string{"Round: Round"}},
		{"a dot-leading variant with no payload", "_a: Round = .Dot", []string{"Round: Round"}},
		{"a qualified variant with no payload", "_a: Round = Shape.Dot", []string{"Round: Round"}},
		{"a dot-leading variant in the call form", "_a = Round(.Circle(1.0))", []string{"Round: Round"}},
		{"a qualified variant in the call form", "_a = Round(Shape.Circle(1.0))", []string{"Round: Round"}},
		{"a variant with no payload in the call form", "_a = Round(.Dot)", []string{"Round: Round"}},
		{"a struct-shaped variant", "_a: Round = .Square{side: 1.0}", []string{"Round: Round"}},
		{"a qualified struct-shaped variant in the call form", "_a = Round(Shape.Square{side: 1.0})", []string{"Round: Round"}},
		{"a generic enum's variant where an instance is expected", "_a: Present<Int> = Some(3)", []string{"Present<Int>: Present<Int>"}},
		{"a generic enum's variant in the call form", `_a = Present(Some("x"))`, []string{"Present<String>: Present<String>"}},
		{"an element", "_a: List<Round> = [.Dot, Shape.Circle(2.0)]", []string{"Round: Round", "Round: Round"}},
		{"an argument of a generic call", "_a: Option<Round> = Some(.Circle(2.0))", []string{"Round: Round"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(subtypeOfStructDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedChecks(fa); !slices.Equal(got, tc.want) {
				t.Fatalf("recorded %q, want %q", got, tc.want)
			}
		})
	}
}

// A field that is no literal is the one error, which names the field, and
// whose help names `option_from` and the subtype's pattern. A punned field
// reads a binding, so it is none.
func TestSubtypeOfStruct_AFieldThatIsNoLiteralIsNamed(t *testing.T) {
	fields := func(name, kind, field string) string {
		return name + " is " + kind + ": a literal of it is checked when the program is compiled, so each of its fields is a literal, and `" + field + "` is not"
	}
	const optionFrom = "build a Right from values known only when the program runs with `Right.option_from(...)`, an `Option<Right>`, which checks `fn p -> p.x >= 0`"
	const pattern = "or test a value with the pattern `Right(name)`: in a `case` arm, as `if Right(name) = value`, or as `value is Right(_)`"
	for _, tc := range []struct {
		name, body, want string
		hints            []string
	}{
		{"under the subtype's name", "_a = Right{x: n}", fields("Right", "a subtype", "x"), []string{optionFrom, pattern}},
		{"in the struct's literal where the subtype is expected", "_a: Right = Point{x: n}", fields("Right", "a subtype", "x"), []string{optionFrom, pattern}},
		{"in the unnamed literal where the subtype is expected", "_a: Right = {x: 1, y: n}", fields("Right", "a subtype", "y"), []string{optionFrom, pattern}},
		{"in the call form", "_a = Right(Point{x: n})", fields("Right", "a subtype", "x"), []string{optionFrom, pattern}},
		{"a punned field", "_a = Right{x:}", fields("Right", "a subtype", "x"), []string{optionFrom, pattern}},
		{"a computed part of a nested field", "_a: Line = [Point{x: n}]", "Line is a subtype: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not", nil},
		{"a field of a struct-shaped variant", "_a: Round = .Square{side: fl}", fields("Round", "a subtype", "side"), nil},
		{"a field of a subtype of a validated struct", "_a = Tight{low: n, high: 2}",
			"Span is a validated struct: a literal of it is checked when the program is compiled, so each field is a literal, and `low` is not", nil},
		{"a field given to a validated type over a struct", "_a = Checked(Point{x: n, y: 1})",
			"Checked(...) takes a literal: Checked is a validated type, and a value computed when the program runs may not satisfy its rule `fn p -> p.y > 0`", nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(subtypeOfStructDecls + "fn f(n: Int, x: Int, fl: Float)\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
			for _, hint := range tc.hints {
				if !slices.Contains(errs[0].Hints, hint) {
					t.Errorf("hints %q, want %q among them", errs[0].Hints, hint)
				}
			}
			if got := recordedChecks(fa); len(got) != 0 {
				t.Errorf("recorded %q, want no literal", got)
			}
		})
	}
}

// What is no literal of the struct or the enum is the error it was: a
// value computed when the program runs, a struct update, another struct's
// literal, a variant called on a computed value, and a name in front of
// the braces that names no struct.
func TestSubtypeOfStruct_WhatIsNoLiteralOfTheBaseIsRefused(t *testing.T) {
	const computed = "Right(...) takes a literal: Right is a subtype, and a Point computed when the program runs may not satisfy its rule"
	for _, tc := range []struct{ name, body, want string }{
		{"a value of the struct where the subtype is expected", "_a: Right = p", "type mismatch: expected Right, got Point"},
		{"a value of the struct in the call form", "_a = Right(p)", computed},
		{"a struct update where the subtype is expected", "_a: Right = {..r, x: 1}", "type mismatch: expected Right, got Point"},
		{"a struct update in the call form", "_a = Right({..r, x: 1})", computed},
		{"another struct's literal where the subtype is expected", "_a: Right = Other{x: 1}", "type mismatch: expected Right, got Other"},
		{"another struct's literal in the call form", "_a = Right(Other{x: 1})", "type mismatch: expected Right, got Other"},
		{"a field the struct lacks", "_a = Right{x: 1, z: 2}", "Point has no field 'z'"},
		{"a field of another type", `_a = Right{x: "s"}`, "field 'x' of Point: expected Int, got String"},
		{"a field with no default left out", "_a = Right{y: 2}", "missing field 'x' of Point"},
		{"a generic struct's literal of another instance", `_a: Full<Int> = Box{item: "a", n: 1}`, "type mismatch: expected Full<Int>, got Box<String>"},
		{"the name of a subtype of an Int", "_a = Port{x: 1}", "`Port` is a subtype of Int, not a struct, so a struct literal cannot build it"},
		{"a variant called on a computed value where the subtype is expected", "_a: Round = .Circle(fl)", "type mismatch: expected Round, got Shape"},
		{"a qualified variant called on a computed value", "_a: Round = Shape.Circle(fl)", "type mismatch: expected Round, got Shape"},
		{"a variant called on a computed value in the call form", "_a = Round(.Circle(fl))",
			"Round(...) takes a literal: Round is a subtype, and a Shape computed when the program runs may not satisfy its rule"},
		{"a value of the enum where the subtype is expected", "_a: Round = s", "type mismatch: expected Round, got Shape"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(subtypeOfStructDecls + "fn f(n: Int, p: Point, r: Right, fl: Float, s: Shape)\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || !strings.Contains(errs[0].Message, tc.want) {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
}
