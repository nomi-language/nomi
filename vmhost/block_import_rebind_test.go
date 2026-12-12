package vmhost_test

import (
	"bytes"
	"context"
	"testing"
)

// A block import binds its name for the rest of the block over a
// declaration of the same name the file makes, whatever kind each is: a
// struct, enum, distinct type, generic struct, interface, type alias, enum
// variant or `once`, another file's or std's. Each use of the name (a
// literal, an annotation, a lambda's and a nested fn's parameters, a
// qualified call, a bound, a pattern, an interpolation through Display, a
// read) is the imported one, and outside the block the name is the file's
// own. The builder admits these rebindings because each such use reads the
// checker's record (testImport, rebindsByRecord).
func TestRun_ABlockImportRebindsANameTheFileDeclares(t *testing.T) {
	p := loadProject(t, "main.nomi", map[string]string{
		"right.nomi": `pub struct Box
    s: String

    pub fn size(b: Box) -> Int
        String.length(b.s)
    end
end

pub enum Kind
    A
    B
end

impl Display for Kind
    fn to_string(k: Kind) -> String
        case k
            .A -> "right A"
            .B -> "right B"
        end
    end
end

pub type Id Int end

pub fn total(boxes: List<Box>) -> Int
    boxes |> Iter.map(Box.size) |> Iter.sum()
end

pub struct Pair<T>
    a: T
    b: T

    pub fn swap(p: Pair<T>) -> Pair<T>
        Pair{a: p.b, b: p.a}
    end
end

pub interface Named
    fn name(value: self) -> String
end

impl Named for Int
    fn name(n: Int) -> String
        "int ${n}"
    end
end

pub typealias Count Int

pub enum Shape
    Wrap Int
    Dot
end

pub once level = 9
`,
		"main.nomi": `import std::io

struct Box
    n: Int

    fn size(b: Box) -> Int
        b.n
    end
end

enum Kind
    C
end

impl Display for Kind
    fn to_string(Kind) -> String
        "local C"
    end
end

type Id String end

struct Pair<T>
    x: T
end

interface Named
    fn label(value: self) -> String
end

impl Named for String
    fn label(s: String) -> String
        s
    end
end

typealias Count String

struct Wrap
    side: String
end

once idle = 3

once level = "own"

fn boxes()
    import right.{Box, total}

    b = Box{s: "abc"}
    c: Box = {s: "xy"}
    all: List<Box> = [b, c, {s: "z"}]

    fn longer(x: Box, y: Box) -> Box
        if Box.size(x) >= Box.size(y) then x else y
    end

    io.print("${Box.size(b)} ${total(all)} ${longer(b, c).s} ${{..b, s: "q"}.s}")
    io.print(all |> Iter.map(fn x: Box -> x.s) |> String.join(""))
end

fn kinds()
    import right.Kind

    k = Kind.A
    j: Kind = .B
    n =
        case j
            Kind.A -> 1
            .B     -> 2
        end
    io.print("${k} ${j} ${n} ${k == j}")
end

fn ids()
    import right.Id

    Id(n) = Id(5)
    all: List<Id> = [Id(1), Id(2)]
    io.print("${n + 1} ${all |> Iter.map(fn Id(m) -> m) |> Iter.sum()}")
end

fn pairs()
    import right.Pair

    p = Pair{a: 1, b: 2}
    q: Pair<String> = {a: "x", b: "y"}
    Pair{a:, b:} = q

    fn sum(r: Pair<Int>) -> Int
        r.a + r.b
    end

    io.print("${sum(p)} ${a}${b} ${Pair.swap(q).a}")
end

fn names()
    import right.{Named, Count}

    shown: List<Named> = [1, 2]

    fn twice<T>(v: T) -> String where T: Named
        T.name(v) + T.name(v)
    end

    c: Count = 4
    io.print("${Named.name(c)} ${shown |> Iter.map(fn n: Named -> Named.name(n)) |> String.join(",")} ${twice(3)}")
end

fn wraps()
    import right.Shape.Wrap

    w = Wrap(2)
    n =
        case w
            Wrap(r) -> r
            _       -> 0
        end
    io.print("${n}")
end

fn idles()
    import std::canvas.idle
    import right.level

    io.print("${idle.pointer_x} ${Set.size(idle.keys)} ${level + 1}")
end

fn main()
    boxes()
    kinds()
    ids()
    pairs()
    names()
    wraps()
    idles()
    Id(s) = Id("own")
    c: Count = "count"
    io.print("${Box.size(Box{n: 7})} ${Kind.C} ${s} ${Pair{x: 1}.x} ${Named.label(c)} ${Wrap{side: "w"}.side} ${idle} ${level}")
end
`,
	})
	var out bytes.Buffer
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v\noutput so far:\n%s", err, out.String())
	}
	want := "3 6 abc q\nabcxyz\nright A right B 2 False\n6 3\n3 xy y\nint 4 int 1,int 2 int 3int 3\n2\n0.0 0 10\n" +
		"7 local C own 1 count w 3 own\n"
	if out.String() != want {
		t.Errorf("output:\n%s\nwant:\n%s", out.String(), want)
	}
}
