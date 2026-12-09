package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// typeBodyShapes declares a generic struct and an enum with their
// functions and once bindings in their bodies.
const typeBodyShapes = `pub struct Pair<T>
    left: T
    right: T

    pub fn swap(p: Pair<T>) -> Pair<T>
        Pair{left: p.right, right: p.left}
    end

    pub fn first(p: Pair<T>) -> T
        p.left
    end

    private fn hidden(p: Pair<T>) -> T
        p.right
    end

    pub fn second(p: Pair<T>) -> T
        Pair.hidden(p)
    end
end

pub enum Shape
    Dot
    Ring Int

    pub once unit: Shape = Shape.Ring(1)

    pub fn size(s: Shape) -> Int
        case s
            .Dot -> 0
            .Ring(n) -> n
        end
    end
end
`

// A function in a type's body is the type's own, as one in `impl Type` is:
// another module calls it through the type, a generic type's parameter is
// in scope in it, and a `private` one is the declaring file's alone.
func TestTypeBody_ItemsBelongToTheType(t *testing.T) {
	p := incrementalProject{name: "type body", entry: "main", texts: map[string]string{
		"shapes": typeBodyShapes,
		"main": `import
    std::io
    shapes.{Pair, Shape}
end

fn main()
    p = Pair.swap(Pair{left: 1, right: 2})
    n: Int = Pair.first(p)
    io.print(n + Pair.second(p) + Shape.size(Shape.unit))
end
`,
	}}
	if errs := errorsOfProgram(fullCheck(p, p.texts)); errs != "" {
		t.Fatalf("the program is refused:\n%s", errs)
	}
	if diff := fromInterfacesDiff(p, p.texts); diff != "" {
		t.Errorf("checked against interfaces, the program differs:\n%s", diff)
	}

	p.texts["main"] = `import
    std::io
    shapes.{Pair}
end

fn main()
    io.print(Pair.hidden(Pair{left: 1, right: 2}))
end
`
	full := fullCheck(p, p.texts)
	found := false
	for _, e := range full.Errors["main"] {
		if e.Code == analysis.PrivateDeclarationCode {
			found = true
		}
	}
	if !found {
		t.Fatalf("a private body function is called from another file, and no %s error says so:\n%s",
			analysis.PrivateDeclarationCode, errorsOfProgram(full))
	}
}

// A type whose body holds functions takes no `impl Type` block too: the
// error is at the block.
func TestTypeBody_AnImplBlockBesideABodyIsRefused(t *testing.T) {
	p := incrementalProject{name: "type body beside", entry: "main", texts: map[string]string{
		"main": `struct Star
    size: Int

    fn grow(s: Star) -> Star
        Star{size: s.size + 1}
    end
end

impl Star
    fn shrink(s: Star) -> Star
        Star{size: s.size - 1}
    end
end

fn main()
    _ = Star.shrink(Star.grow(Star{size: 1}))
end
`,
	}}
	full := fullCheck(p, p.texts)
	for _, e := range full.Errors["main"] {
		if e.Code != analysis.ImplBesideTypeBodyCode {
			continue
		}
		if e.Line != 9 || e.Col != 1 {
			t.Errorf("the error is at %d:%d, want 9:1 (the impl)", e.Line, e.Col)
		}
		want := "`Star` already has functions in its body: move the functions of this `impl Star` into the body of `Star`"
		if e.Message != want {
			t.Errorf("message = %q, want %q", e.Message, want)
		}
		return
	}
	t.Fatalf("an impl block beside a type body is accepted:\n%s", errorsOfProgram(full))
}

// A struct or enum declared in a function body has no functions of its
// own: each item in its body is an error at the item.
func TestTypeBody_ALocalTypeWithItemsIsRefused(t *testing.T) {
	p := incrementalProject{name: "type body local", entry: "main", texts: map[string]string{
		"main": `import std::io

fn main()
    struct Local
        n: Int

        fn twice(l: Local) -> Int
            l.n * 2
        end
    end

    io.print(Local{n: 1}.n)
end
`,
	}}
	full := fullCheck(p, p.texts)
	for _, e := range full.Errors["main"] {
		if e.Code != analysis.LocalTypeFunctionsCode {
			continue
		}
		if e.Line != 7 || e.Col != 9 {
			t.Errorf("the error is at %d:%d, want 7:9 (the function)", e.Line, e.Col)
		}
		if len(e.Args) != 2 || e.Args[0] != "Local" || e.Args[1] != "twice" {
			t.Errorf("args = %v, want [Local twice]", e.Args)
		}
		return
	}
	t.Fatalf("a local type with a function in its body is accepted:\n%s", errorsOfProgram(full))
}
