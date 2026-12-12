package analysis_test

import (
	"strings"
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

// `impl Name` takes an interface: one that names a type its file declares
// is an error at the block, whether or not the type's body holds
// functions.
func TestTypeBody_AnImplOfATypeIsRefused(t *testing.T) {
	p := incrementalProject{name: "impl of a type", entry: "main", texts: map[string]string{
		"main": `struct Star
    size: Int
end

impl Star
    fn shrink(s: Star) -> Star
        Star{size: s.size - 1}
    end
end

fn main()
    _ = Star.shrink(Star{size: 1})
end
`,
	}}
	full := fullCheck(p, p.texts)
	for _, e := range full.Errors["main"] {
		if e.Code != analysis.ImplOfTypeCode {
			continue
		}
		if e.Line != 5 || e.Col != 1 {
			t.Errorf("the error is at %d:%d, want 5:1 (the impl)", e.Line, e.Col)
		}
		if len(e.Args) != 1 || e.Args[0] != "Star" {
			t.Errorf("args = %v, want [Star]", e.Args)
		}
		want := "`Star` is a type, and `impl Star` takes an interface: write these functions in the body of `Star`'s declaration, before its `end`"
		if e.Message != want {
			t.Errorf("message = %q, want %q", e.Message, want)
		}
		return
	}
	t.Fatalf("an `impl` of a type is accepted:\n%s", errorsOfProgram(full))
}

// A distinct type's and a subtype's bodies hold their functions and
// onces after the rule, and a subtype's body sits beside the `option_from` its
// rule provides: another file calls both through the type.
func TestTypeBody_DistinctTypesAndSubtypesHoldItems(t *testing.T) {
	p := incrementalProject{name: "type and subtype bodies", entry: "main", texts: map[string]string{
		"units": `pub type Meters Int
    pub fn double(m: Meters) -> Meters
        Meters(v) = m
        Meters(v * 2)
    end
end

pub subtype Port Int
    when fn p -> p >= 1 and p <= 65535

    pub once http: Port = 80

    pub fn next(p: Port) -> Option<Port>
        Port.option_from(p + 1)
    end
end

pub type Expired end
`,
		"main": `import
    std::io
    units.{Expired, Meters, Port}
end

fn main()
    Meters(m) = Meters.double(Meters(3))
    io.print(m)
    io.print(Port.next(Port.http) == Port.option_from(81))
    _ = Expired
end
`,
	}}
	if errs := errorsOfProgram(fullCheck(p, p.texts)); errs != "" {
		t.Fatalf("the program is refused:\n%s", errs)
	}
	if diff := fromInterfacesDiff(p, p.texts); diff != "" {
		t.Errorf("checked against interfaces, the program differs:\n%s", diff)
	}
}

// A type declared in a function body has no functions of its own: each
// item in its body is an error at the item, for a struct and for a
// distinct type.
func TestTypeBody_ALocalTypeWithItemsIsRefused(t *testing.T) {
	for _, decl := range []string{
		"    struct Local\n        n: Int\n",
		"    type Local Int\n",
	} {
		p := incrementalProject{name: "type body local", entry: "main", texts: map[string]string{
			"main": "import std::io\n\nfn main()\n" + decl + `
        fn twice(l: Local) -> Int
            2
        end
    end

    io.print(1)
end
`,
		}}
		line := 5 + strings.Count(decl, "\n")
		full := fullCheck(p, p.texts)
		found := false
		for _, e := range full.Errors["main"] {
			if e.Code != analysis.LocalTypeFunctionsCode {
				continue
			}
			found = true
			if e.Line != line || e.Col != 9 {
				t.Errorf("%q: the error is at %d:%d, want %d:9 (the function)", decl, e.Line, e.Col, line)
			}
			if len(e.Args) != 2 || e.Args[0] != "Local" || e.Args[1] != "twice" {
				t.Errorf("%q: args = %v, want [Local twice]", decl, e.Args)
			}
		}
		if !found {
			t.Errorf("%q: a local type with a function in its body is accepted:\n%s", decl, errorsOfProgram(full))
		}
	}
}
