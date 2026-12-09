package vmhost

import (
	"context"
	"slices"
	"strings"
	"testing"
)

// typeBodySpellings are one program written twice: its types' functions
// and once bindings in the types' bodies, and in `impl Type` blocks.
var typeBodySpellings = map[string]string{
	"in the body": `import std::io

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

fn main()
    p = Pair.swap(Pair{left: 1, right: 2})
    io.print(Pair.first(p))
    io.print(Shape.size(Shape.unit))
    io.print(Shape.size(Shape.Dot))
end
`,
	"in impl blocks": `import std::io

pub struct Pair<T>
    left: T
    right: T
end

impl Pair<T>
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
end

impl Shape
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

fn main()
    p = Pair.swap(Pair{left: 1, right: 2})
    io.print(Pair.first(p))
    io.print(Shape.size(Shape.unit))
    io.print(Shape.size(Shape.Dot))
end
`,
}

// Functions written in a struct's or enum's body are the functions an
// `impl Type` block of the same text declares: the program lowers to the
// same functions, by name, and prints the same output.
func TestTypeBody_LowersAsAnImplBlockDoes(t *testing.T) {
	type lowered struct {
		names []string
		out   string
	}
	got := map[string]lowered{}
	for spelling, src := range typeBodySpellings {
		p, err := LoadSource("main", src)
		if err != nil {
			t.Fatalf("%s: the front end rejects the program: %v", spelling, err)
		}
		var names []string
		for _, f := range p.entry.Funcs() {
			names = append(names, f.Name())
		}
		slices.Sort(names)
		var out strings.Builder
		if err := p.Run(context.Background(), &out, nil, false); err != nil {
			t.Fatalf("%s: %v", spelling, err)
		}
		got[spelling] = lowered{names, out.String()}
	}
	body, impl := got["in the body"], got["in impl blocks"]
	if want := "2\n2\n0\n"; body.out != want {
		t.Errorf("in the body, the program prints %q, want %q", body.out, want)
	}
	if body.out != impl.out {
		t.Errorf("the output differs: in the body %q, in impl blocks %q", body.out, impl.out)
	}
	if !slices.Equal(body.names, impl.names) {
		t.Errorf("the lowered functions differ:\nin the body:    %v\nin impl blocks: %v", body.names, impl.names)
	}
	for _, want := range []string{"swap", "first", "rings", "size"} {
		if !slices.ContainsFunc(body.names, func(n string) bool { return strings.Contains(n, want) }) {
			t.Errorf("no lowered function for %s in %v", want, body.names)
		}
	}
}
