package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A variant with no payload is a value, so calling it is an error at the
// callee in every spelling: qualified, dot-leading, a bare prelude variant,
// and with an empty argument list. Before, all but the dot-leading form were
// accepted and the IR builder declined the call.
func TestBareVariantCall_IsAnErrorAtTheCallee(t *testing.T) {
	errs := checkWithStdlib(`
enum Shape
  Circle
  Square Int
  Dot
end

fn dot() -> Shape
  .Circle(0)
end

fn main()
  _ = Shape.Circle(0)
  _ = Shape.Dot()
  m: Option<Int> = None(1)
  _ = m
  _ = dot()
  _ = Shape.Square(1)
  _ = Shape.Circle
  sq: (Int) -> Shape = Shape.Square
  _ = sq
end
`)
	var got []string
	for _, e := range errs {
		got = append(got, fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message))
	}
	want := []string{
		"9:3 variant .Circle carries no data; write .Circle without parentheses",
		"13:7 variant Shape.Circle carries no data; write Shape.Circle without parentheses",
		"14:7 variant Shape.Dot carries no data; write Shape.Dot without parentheses",
		"15:20 variant None carries no data; write None without parentheses",
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("errors:\n%s\nwant:\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// A variant with no payload written with braces after it, as a struct-shaped
// variant is, is the same error with braces, in every spelling of its head:
// qualified, dot-leading and a bare prelude variant, empty or with a field.
// Each carries NoDataVariantCode and the variant as written, as the call
// form's error does.
func TestBareVariantBraces_IsAnErrorAtTheLiteral(t *testing.T) {
	errs := checkWithStdlib(`
enum Shape
  Circle {radius: Int}
  Dot
end

fn main()
  _ = Shape.Dot{}
  s: Shape = .Dot{}
  _ = s
  _ = Shape.Dot{radius: 1}
  m: Option<Int> = None{}
  _ = m
  _ = Shape.Dot()
  _ = Shape.Circle{radius: 1}
end
`)
	var got []string
	for _, e := range errs {
		if e.Code != analysis.NoDataVariantCode || len(e.Args) != 1 {
			t.Errorf("%d:%d %s: code %q args %q, want %q and the variant", e.Line, e.Col, e.Message, e.Code, e.Args, analysis.NoDataVariantCode)
		}
		got = append(got, fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message))
	}
	want := []string{
		"8:7 variant Shape.Dot carries no data; write Shape.Dot without braces",
		"9:14 variant .Dot carries no data; write .Dot without braces",
		"11:7 variant Shape.Dot carries no data; write Shape.Dot without braces",
		"12:20 variant None carries no data; write None without braces",
		"14:7 variant Shape.Dot carries no data; write Shape.Dot without parentheses",
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("errors:\n%s\nwant:\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// A variant with a payload that is not struct-shaped (a positional payload,
// a struct as one positional payload, an embedded distinct) has no brace
// form, so a brace literal of it is an error whose help names its call
// form. A struct-shaped variant, inline or embedded, keeps its brace form.
func TestPayloadVariantBraces_IsAnErrorAtTheLiteral(t *testing.T) {
	errs := checkWithStdlib(`
struct Point
  x: Int
end

type Id Int end

enum Shape
  Seg Int
  Wrap Point
  embeds Id
  embeds Point
  Rect {w: Int}
end

fn main()
  _ = Shape.Seg{}
  _ = Shape.Wrap{x: 1}
  _ = Shape.Id{}
  _ = Shape.Point{x: 1}
  _ = Shape.Rect{w: 1}
end
`)
	var got []string
	for _, e := range errs {
		got = append(got, fmt.Sprintf("%d:%d %s (%s)", e.Line, e.Col, e.Message, strings.Join(e.Hints, "; ")))
	}
	want := []string{
		"17:7 `Shape.Seg` is a variant with a payload, not a struct, so a struct literal cannot build it (write `Shape.Seg(...)`)",
		"18:7 `Shape.Wrap` is a variant with a payload, not a struct, so a struct literal cannot build it (write `Shape.Wrap(...)`)",
		"19:7 `Shape.Id` is a variant with a payload, not a struct, so a struct literal cannot build it (write `Shape.Id(...)`)",
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("errors:\n%s\nwant:\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// A variant whose payload type does not resolve reports that type once; its
// patterns and constructor calls add no "carries no data" error, since the
// variant does carry data.
func TestUnresolvedVariantPayload_ReportsOnlyTheType(t *testing.T) {
	errs := checkWithStdlib(`
enum Shape
  Circle Squre
  Dot
end

fn area(s: Shape) -> Int
  case s
    .Circle(_) -> 1
    .Dot -> 0
  end
end

fn main()
  _ = area(Shape.Circle(0))
end
`)
	var got []string
	for _, e := range errs {
		got = append(got, fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message))
	}
	want := []string{`3:10 unknown type "Squre"`}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("errors:\n%s\nwant:\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}
