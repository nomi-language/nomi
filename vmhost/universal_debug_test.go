package vmhost_test

import "testing"

// `T.inspect(x)` renders x as `Debug.inspect(x)` does for every type: a
// module-level type and one declared in a body, generic or not, with a
// written Debug or none, and named as a value.
func TestUniversalDebug_TypeQualifiedInspectRendersEveryType(t *testing.T) {
	got := runSourceOutput(t, `import std::io

struct Point
    x: Int
    y: Int
end

struct Box<T>
    v: T
end

struct Shown
    n: Int
end

impl Debug for Shown
    fn inspect(value: Shown) -> String
        "S${value.n}"
    end
end

fn main()
    struct Pair<T>
        a: T
        b: Shown
    end

    enum Tree
        Leaf
        Node(Tree, Int, Tree)
    end

    opaque struct Hidden
        n: Int
    end

    type Meters Int

    io.print(Point.inspect(Point{x: 1, y: 2}))
    io.print(Box.inspect(Box{v: Point{x: 3, y: 4}}))
    io.print(Shown.inspect(Shown{n: 5}))
    io.print(Pair.inspect(Pair{a: "x", b: Shown{n: 6}}))
    io.print(Tree.inspect(Tree.Node(Tree.Leaf, 7, Tree.Leaf)))
    io.print(Hidden.inspect(Hidden{n: 8}))
    io.print(Meters.inspect(Meters(9)))
    f = Point.inspect
    io.print(f(Point{x: 10, y: 11}))
    g = Tree.inspect
    io.print(g(Tree.Leaf))
    texts = [Meters(12), Meters(13)] |> Iter.map(Meters.inspect) |> Iter.to_list()
    io.print(String.join(texts, ", "))
    io.print(String.join([Box{v: 14}] |> Iter.map(Box.inspect) |> Iter.to_list(), ", "))
    io.print(Hidden{n: 1}.n == 1)
end
`)
	want := `Point{x: 1, y: 2}
Box{v: Point{x: 3, y: 4}}
S5
Pair{a: "x", b: S6}
Node(Leaf, 7, Leaf)
<opaque Hidden>
Meters(9)
Point{x: 10, y: 11}
Leaf
Meters(12), Meters(13)
Box{v: 14}
True
`
	if got != want {
		t.Fatalf("output:\n%s\nwant:\n%s", got, want)
	}
}
