package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

const repeatedFieldsDecls = `struct Point
    x: Int
    y: Int
end

enum Shape
    Rect{w: Int, h: Int}
    Dot
end

fn f(a: Int, b: Int) -> Int
    a + b
end

`

// The body starts on this line of every source below.
const repeatedFieldsBodyLine = 16

// TestRepeatedFields_RejectedAtTheSecondName pins that each place a field
// list appears rejects a field given twice, at the second name, with a
// message naming what the author wrote. Each of these was accepted before
// (the anonymous literal and Struct.update's patch with another message),
// and a named literal reached the IR builder, which declined it.
func TestRepeatedFields_RejectedAtTheSecondName(t *testing.T) {
	cases := []struct {
		name string
		body string
		line int // relative to the body's first line
		col  int
		msg  string
	}{
		{"named literal", "    _p = Point{x: 1, y: 1, y: 3}", 0, 28, "field 'y' is given twice in this Point literal"},
		{"call-form literal", "    _p = Point({x: 1, y: 1, y: 3})", 0, 29, "field 'y' is given twice in this struct literal"},
		{"target-typed literal", "    _p: Point = {x: 1, y: 1, y: 3}", 0, 30, "field 'y' is given twice in this struct literal"},
		{"anonymous literal", "    _p = {x: 1, x: 2}", 0, 17, "field 'x' is given twice in this struct literal"},
		{"dot variant literal", "    _s: Shape = .Rect{w: 1, w: 2, h: 3}", 0, 29, "field 'w' is given twice in this Rect literal"},
		{"qualified variant literal", "    _s = Shape.Rect{w: 1, w: 2, h: 3}", 0, 27, "field 'w' is given twice in this Shape.Rect literal"},
		{"spread update", "    p = Point{x: 1, y: 1}\n    _q = {..p, y: 1, y: 2}", 1, 22, "field 'y' is given twice in this struct literal"},
		{"nested patch under a spread", "    p = {a: {x: 1, y: 1}}\n    _q = {..p, a: {y: 1, y: 2}}", 1, 26, "field 'y' is given twice in this struct literal"},
		{"Struct.update patch", "    p = Point{x: 1, y: 1}\n    _q = Struct.update(p, {y: 1, y: 2})", 1, 34, "field 'y' is given twice in this struct literal"},
		{"named pattern", "    p = Point{x: 1, y: 1}\n    case p\n        Point{x: 1, x: 2} -> 1\n        _ -> 2\n    end", 2, 21, "field 'x' is given twice in this Point pattern"},
		{"named pattern with bindings", "    p = Point{x: 1, y: 1}\n    case p\n        Point{x: a, x: _b} -> a\n    end", 2, 21, "field 'x' is given twice in this Point pattern"},
		{"variant pattern", "    s: Shape = .Rect{w: 1, h: 3}\n    case s\n        .Rect{w: 1, w: 2, h:} -> h\n        _ -> 2\n    end", 2, 21, "field 'w' is given twice in this Rect pattern"},
		{"anonymous pattern", "    p = Point{x: 1, y: 1}\n    case p\n        {x: 1, x: 2} -> 1\n        _ -> 2\n    end", 2, 16, "field 'x' is given twice in this struct pattern"},
		{"destructuring binding", "    {x: a, x: _b} = Point{x: 1, y: 2}\n    a", 0, 12, "field 'x' is given twice in this struct pattern"},
		{"named argument", "    f(a: 1, a: 2, b: 3)", 0, 13, "parameter 'a' already has a value"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			src := repeatedFieldsDecls + "fn run() -> Int\n" + tc.body + "\nend\n"
			_, errs := checkSourceWithStdlib(src)
			line := repeatedFieldsBodyLine + tc.line
			var all []string
			for _, e := range errs {
				all = append(all, fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message))
				if e.Message == tc.msg && e.Line == line && e.Col == tc.col {
					return
				}
			}
			t.Fatalf("want %d:%d %q; the front end reported:\n  %s", line, tc.col, tc.msg, strings.Join(all, "\n  "))
		})
	}
}

// TestRepeatedFields_SpreadMayRepeatItsBase pins the one repetition that is
// the point of the syntax: a field after a spread replaces the base's.
func TestRepeatedFields_SpreadMayRepeatItsBase(t *testing.T) {
	src := repeatedFieldsDecls + `fn run() -> Int
    p = Point{x: 1, y: 1}
    q = {..p, y: 5}
    r = Struct.update(q, {y: 6})
    r.y
end
`
	_, errs := checkSourceWithStdlib(src)
	for _, e := range errs {
		t.Errorf("%d:%d %s", e.Line, e.Col, e.Message)
	}
}

// TestRepeatedFields_OnceForDeriveOptions pins that a repeated derive option
// keeps its own diagnostic and is not reported a second time as a field.
func TestRepeatedFields_OnceForDeriveOptions(t *testing.T) {
	src := `import std::json.{Json, ToJson}

struct User
    first_name: String
end

derive ToJson for User with ToJson.Options{rename_all: Json.Case.Camel, rename_all: Json.Case.Camel}
`
	// checkSourceWithStdlib drops LowerDerives' errors, where the derive
	// option's own diagnostic is, so they are gathered here.
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(src))
	_, errs := analysis.LowerDerives(nodes)
	_, checkErrs := checkSourceWithStdlib(src)
	errs = append(errs, checkErrs...)
	var got []analysis.TypeError
	for _, e := range errs {
		if strings.Contains(e.Message, "rename_all") {
			got = append(got, e)
		}
	}
	if len(got) != 1 || got[0].Message != "duplicate derive option `rename_all`" {
		t.Fatalf("want one `duplicate derive option` error, got %v", got)
	}
}

// TestRepeatedDeclaredNames_RejectedAtTheSecondName pins that a name declared
// twice in one declaration is rejected at the second name, with the first as
// a related location, top-level and block-local. Each was accepted before except the
// anonymous record type: a struct's repeated field reached the IR builder,
// which declined its literal, and the others kept one of the two silently.
func TestRepeatedDeclaredNames_RejectedAtTheSecondName(t *testing.T) {
	cases := []struct {
		name      string
		src       string
		line, col int
		msg       string
	}{
		{"struct field", "struct Point\n    x: Int\n    x: Int\n    y: Int\nend\n\nfn run() -> Point\n    Point{x: 3, y: 4}\nend\n",
			3, 5, "field 'x' is declared twice in struct `Point`; the first is at line 2"},
		{"block-local struct field", "test \"local\"\n    struct Point\n        x: Int\n        x: Int\n        y: Int\n    end\n\n    p = Point{x: 3, y: 4}\n    assert p.x + p.y == 7\nend\n",
			4, 9, "field 'x' is declared twice in struct `Point`; the first is at line 3"},
		{"enum variant field", "enum Shape\n    Rect {\n        w: Int\n        w: Int\n    }\n    Dot\nend\n\nfn run() -> Shape\n    Shape.Dot\nend\n",
			4, 9, "field 'w' is declared twice in variant `Shape.Rect`; the first is at line 3"},
		{"enum variant field on one line", "enum Shape\n    Rect { w: Int, w: Int }\n    Dot\nend\n\nfn run() -> Shape\n    Shape.Dot\nend\n",
			2, 20, "field 'w' is declared twice in variant `Shape.Rect`; the first is at line 2"},
		{"enum variant", "enum Color\n    Red\n    Red\nend\n\nfn run() -> Color\n    Color.Red\nend\n",
			3, 5, "variant 'Red' is declared twice in enum `Color`; the first is at line 2"},
		{"block-local enum variant", "fn run() -> Int\n    enum Color\n        Red\n        Red\n    end\n\n    _ = Color.Red\n    1\nend\n",
			4, 9, "variant 'Red' is declared twice in enum `Color`; the first is at line 3"},
		{"interface function", "interface Named\n    fn name(value: self) -> String\n    fn name(value: self) -> String\nend\n",
			3, 8, "function 'name' is declared twice in interface `Named`; the first is at line 2"},
		{"function parameter", "fn f(a: Int, a: Int) -> Int\n    a\nend\n",
			1, 14, "parameter 'a' is declared twice in `fn f`; the first is at line 1"},
		{"interface function parameter", "interface Named\n    fn name(value: self, value: Int) -> String\nend\n",
			2, 26, "parameter 'value' is declared twice in `fn name`; the first is at line 2"},
		{"lambda parameter", "fn run() -> Int\n    f = fn a: Int, a: Int -> a\n    f(1, 2)\nend\n",
			2, 20, "parameter 'a' is declared twice in this lambda; the first is at line 2"},
		{"anonymous record type", "fn f(_r: {a: Int, a: String}) -> Int\n    1\nend\n",
			1, 19, "duplicate field 'a' in anon struct type"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(tc.src)
			var all []string
			for _, e := range errs {
				// The first name is a related location; the cases write its
				// line after the message.
				msg := e.Message
				for _, r := range e.Related {
					if r.Message == "the first is here" {
						msg += fmt.Sprintf("; the first is at line %d", r.Line)
					}
				}
				all = append(all, fmt.Sprintf("%d:%d %s", e.Line, e.Col, msg))
				if msg == tc.msg && e.Line == tc.line && e.Col == tc.col {
					return
				}
			}
			t.Fatalf("want %d:%d %q; the front end reported:\n  %s", tc.line, tc.col, tc.msg, strings.Join(all, "\n  "))
		})
	}
}

// TestRepeatedDeclaredNames_OneErrorForADerivedType pins that a type with a
// repeated field or variant gets the declaration's error and nothing from
// the code derives synthesize from it (universal Debug's pattern bound a
// variant's field twice, at the enum's name).
func TestRepeatedDeclaredNames_OneErrorForADerivedType(t *testing.T) {
	src := `enum Shape
    Rect {
        w: Int
        w: Int
    }
    Dot
    Dot
end

struct Point
    x: Int
    x: Int
end

derive Equatable for Shape
derive Hashable for Shape
derive Comparable for Shape
derive Display for Shape
derive Equatable for Point
derive Hashable for Point
derive Comparable for Point
derive Display for Point

fn run() -> Shape
    _ = Point{x: 1}
    Shape.Dot
end
`
	_, errs := checkSourceWithStdlib(src)
	var got []string
	for _, e := range errs {
		line := fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message)
		for _, r := range e.Related {
			line += fmt.Sprintf(" (%s: %d:%d)", r.Message, r.Line, r.Col)
		}
		got = append(got, line)
	}
	want := []string{
		"4:9 field 'w' is declared twice in variant `Shape.Rect` (the first is here: 3:9)",
		"7:5 variant 'Dot' is declared twice in enum `Shape` (the first is here: 6:5)",
		"12:5 field 'x' is declared twice in struct `Point` (the first is here: 11:5)",
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("want:\n  %s\ngot:\n  %s", strings.Join(want, "\n  "), strings.Join(got, "\n  "))
	}
}
