package vmhost_test

import (
	"bytes"
	"context"
	"testing"
)

// A named-argument call into another file whose omitted defaults that file
// computes takes a written operand of an embedded type where the parameter
// is the enum that embeds it (`Shape.area(s: c)` for a Circle `c`): the
// operand enters the parameter's kind as a positional call's does
// (namedQualCall's conversion before the declaring file's accessors).
func TestRun_ANamedCallPassesAnEmbeddedValueToAnotherFilesEnum(t *testing.T) {
	p := loadProject(t, "main.nomi", map[string]string{
		"shapes.nomi": `pub struct Circle
    r: Int
end

pub enum Shape
    embeds Circle
    Dot
end

fn seed() -> Int
    7
end

pub fn describe(a: Int = seed(), s: Shape, b: Int = 2) -> Int
    n =
        case s
            .Circle{r:} -> r
            .Dot        -> 0
        end
    a + n + b
end

impl Shape
    pub fn area(a: Int = seed(), s: Shape, b: Int = 2) -> Int
        case s
            .Circle{r:} -> a + r + b
            .Dot        -> a + b
        end
    end
end
`,
		"main.nomi": `import std::io
import shapes.{self, Circle, Shape}

fn main()
    c = Circle{r: 3}
    io.inspect(shapes.describe(s: c, b: 1))
    io.inspect(Shape.area(s: c))
    io.inspect(Shape.area(s: c, b: 5))
    io.inspect(Shape.area(s: Shape.Dot))
end
`,
	})
	var out bytes.Buffer
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v\noutput so far:\n%s", err, out.String())
	}
	if want := "11\n12\n15\n9\n"; out.String() != want {
		t.Fatalf("the program printed %q, want %q", out.String(), want)
	}
}
