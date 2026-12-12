package vmhost

import (
	"context"
	"slices"
	"strings"
	"testing"
)

// typeBodyProgram declares a struct, an enum, a distinct type and a
// subtype, each with its functions and once bindings in its body.
const typeBodyProgram = `import std::io

pub struct Pair<T>
    left: T
    right: T

    /// The pair with its sides swapped.
    pub fn swap(p: Pair<T>) -> Pair<T>
        Pair{left: p.right, right: p.left}
    end

    fn first(p: Pair<T>) -> T
        p.left
    end
end

enum Shape
    Dot
    Ring Int

    once unit: Shape = Shape.Ring(1)

    private fn rings(s: Shape) -> Int
        case s
            .Dot -> 0
            .Ring(n) -> n
        end
    end

    fn size(s: Shape) -> Int
        Shape.rings(s) * 2
    end
end

type Meters Int
    fn doubled(m: Meters) -> Meters
        Meters(v) = m
        Meters(v * 2)
    end
end

subtype Port Int
    when fn p -> p >= 1 and p <= 65535

    once http: Port = 80

    fn next(p: Port) -> Option<Port>
        Port.option_from(p + 1)
    end
end

fn main()
    p = Pair.swap(Pair{left: 1, right: 2})
    io.print(Pair.first(p))
    io.print(Shape.size(Shape.unit))
    io.print(Shape.size(Shape.Dot))
    Meters(m) = Meters.doubled(Meters(3))
    io.print(m)
    io.inspect(Port.next(Port.http))
    io.inspect(Port.next(65535))
end
`

// Functions written in a type's body are the type's own: the program
// lowers a function for each and runs them, beside the option_from a
// subtype's rule provides.
func TestTypeBody_FunctionsInEveryKindOfTypeRun(t *testing.T) {
	p, err := LoadSource("main", typeBodyProgram)
	if err != nil {
		t.Fatalf("the front end rejects the program: %v", err)
	}
	var names []string
	for _, f := range p.entry.Funcs() {
		names = append(names, f.Name())
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	if want := "2\n2\n0\n6\nSome(81)\nNone\n"; out.String() != want {
		t.Errorf("the program prints %q, want %q", out.String(), want)
	}
	for _, want := range []string{"swap", "first", "rings", "size", "doubled", "next"} {
		if !slices.ContainsFunc(names, func(n string) bool { return strings.Contains(n, want) }) {
			t.Errorf("no lowered function for %s in %v", want, names)
		}
	}
}
