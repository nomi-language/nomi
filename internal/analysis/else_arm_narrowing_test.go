package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// An arm of a binding's `else` is checked as a `case` arm is (spec §10
// *Bindings with `else`*): its guard narrows its body, and a pattern that
// matches one `embeds` variant narrows the value's name in it, with the
// binding's own pattern an earlier arm that did not match.

// The arm's body runs where its guard is true.
func TestNarrowing_AnElseArmsGuardNarrowsItsBody(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"a guard on another binding", "    [_, _] = xs else\n        _ when n != 0 -> return nz(n)\n        _             -> return 0\n    end\n\n    1"},
		{"a guard on the value", "    [_, _] = xs else\n        _ when xs != [] -> return ne_list(xs)\n        _               -> return 0\n    end\n\n    1"},
		{"a guard with the arm's own pattern", "    [] = xs else\n        [first, ..] when first > 0 -> return ne_list(xs) + pos(first)\n        _                          -> return 0\n    end\n\n    1"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, narrowingSource(tc.body))
		})
	}
	t.Run("the next arm knows nothing of a guard that failed", func(t *testing.T) {
		_, errs := checkSourceWithStdlib(narrowingSource("    [_, _] = xs else\n        _ when n != 0 -> return 0\n        _             -> return nz(n)\n    end\n\n    1"))
		expectOnlyError(t, errs, "expected NonZeroInt, got Int")
	})
}

// A read of the value in an `else` arm whose pattern matches one `embeds`
// variant is recorded with the embedded type, as in a `case` arm, which
// the IR builder reads; past the binding the name keeps the enum.
func TestNarrowing_AnElseArmNarrowsToAnEmbeddedType(t *testing.T) {
	src := `struct Circle
    radius: Float
end

struct Square
    side: Float
end

enum Shape
    embeds Circle
    embeds Square
    Point
end

fn area(c: Circle) -> Float
    c.radius
end

fn side(s: Square) -> Float
    s.side
end

fn measure(shape: Shape) -> Float
    .Point = shape else
        .Circle{radius: _} -> return area(shape)
        .Square{side: _}   -> return side(shape)
    end

    _ = shape
    0.0
end
`
	if _, err := parser.Parse(lexer.Lex(src)); err != nil {
		t.Fatalf("the source does not parse: %v", err)
	}
	fa, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
	got := map[int]string{}
	for node, ty := range fa.ExprTypes {
		if id, ok := node.(*ast.Ident); ok && ty != nil && id.Name == "shape" {
			got[id.Line] = ty.String()
		}
	}
	want := map[int]string{24: "Shape", 25: "Circle", 26: "Square", 29: "Shape"}
	for line, ty := range want {
		if got[line] != ty {
			t.Fatalf("read types by line = %v; want %v", got, want)
		}
	}
}
