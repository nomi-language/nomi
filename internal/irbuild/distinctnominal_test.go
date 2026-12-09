package irbuild

import "testing"

// A distinct over a declared type runs: over a struct, an enum (Option and
// Result included), another distinct, a std Set or Vector, and a list of
// declared values. Each is built, destructured in a binding, a parameter
// and a `case`, shown, compared with `==`, held in a struct field and a
// list, used as a map key and as a generic type argument, and declared in
// a block.
func TestIRDistinctOverNominalType_Runs(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	const src = `import std::io

type Meters Int end

type Twice Meters end

type Wrapped Option<Int> end

type Res Result<Int, String> end

struct P
    x: Int
end

type WP P end

type Twice2 WP end

enum Color
    Red
    Green
end

type C Color end

type Ids Set<Int> end

type Vs Vector<Int> end

type Ms List<Meters> end

struct H
    p: WP
    w: Wrapped
end

impl Display for WP
    fn to_string(w: WP) -> String
        WP(p) = w
        "wp ${p.x}"
    end
end

fn first<T>(xs: List<T>) -> Option<T>
    List.first(xs)
end

fn get(w: Wrapped) -> Int
    case w
        Wrapped(Some(v)) -> v
        Wrapped(None) -> 0
    end
end

fn unwrap(Wrapped(m): Wrapped) -> Option<Int>
    m
end

fn main()
    io.inspect(Wrapped(Some(1)))
    io.inspect(Wrapped(None))
    io.inspect(unwrap(Wrapped(Some(5))))
    io.inspect(get(Wrapped(Some(9))))
    io.inspect(get(Wrapped(None)))
    io.inspect(Wrapped(Some(1)) == Wrapped(Some(1)))
    io.inspect(Wrapped(Some(1)) == Wrapped(Some(2)))
    io.inspect(Res(Err("no")))
    t = Twice(Meters(3))
    io.inspect(t)
    Twice(Meters(n)) = t
    io.inspect(n)
    io.inspect(Twice2(WP(P{x: 1})))
    Twice2(WP(p)) = Twice2(WP(P{x: 7}))
    io.inspect(p.x)
    io.inspect(C(Color.Green))
    io.print(Display.to_string(WP(P{x: 4})))
    io.inspect(Ids(Set[1, 2]) == Ids(Set[2, 1]))
    io.inspect(Vs(Vector[1, 2]))
    io.inspect(Ms([Meters(1)]))
    io.inspect(first([Wrapped(Some(1))]))
    io.inspect([1, 2] |> Iter.map(fn n -> Wrapped(Some(n))) |> Iter.to_list())
    io.inspect(Map.get({Wrapped(Some(1)) => "a"}, Wrapped(Some(1))))
    h = H{p: WP(P{x: 2}), w: Wrapped(None)}
    io.inspect(h)
    io.inspect(h == H{p: WP(P{x: 2}), w: Wrapped(Some(1))})
    begin
        type Local Option<String> end
        io.inspect(Local(Some("a")))
    end
end
`
	const want = "Wrapped(Some(1))\n" +
		"Wrapped(None)\n" +
		"Some(5)\n" +
		"9\n" +
		"0\n" +
		"True\n" +
		"False\n" +
		"Res(Err(\"no\"))\n" +
		"Twice(Meters(3))\n" +
		"3\n" +
		"Twice2(WP(P{x: 1}))\n" +
		"7\n" +
		"C(Green)\n" +
		"wp 4\n" +
		"True\n" +
		"Vs(Vector[1, 2])\n" +
		"Ms([Meters(1)])\n" +
		"Some(Wrapped(Some(1)))\n" +
		"[Wrapped(Some(1)), Wrapped(Some(2))]\n" +
		"Some(\"a\")\n" +
		"H{p: WP(P{x: 2}), w: Wrapped(None)}\n" +
		"False\n" +
		"Local(Some(\"a\"))\n"
	irRunSource(t, src, want)
}

// A distinct whose inner reaches the distinct back runs: `type Link Node`
// where Node holds an `Option<Link>`, `type B W` where W holds an `Option<B>`,
// a distinct reached through a struct's List, and one an enum's variant
// carries. The distinct and the types it reaches are decided together,
// co-inductively (irDistinctCoinductive), as a recursive struct is. Each is
// built, destructured, matched, compared and rendered.
func TestIRDistinctOverNominalType_CycleRuns(t *testing.T) {
	const src = `import std::io

struct Node
    v: Int
    next: Option<Link>
end

type Link Node end

struct W
    b: Option<B>
end

type B W end

struct Tree
    kids: List<Branch>
end

type Branch Tree end

enum Expr
    Lit(Int)
    Neg(Boxed)
end

type Boxed Expr end

fn total(n: Node) -> Int
    case n.next
        Some(Link(m)) -> n.v + total(m)
        None -> n.v
    end
end

fn main()
    chain = Node{v: 1, next: Some(Link(Node{v: 2, next: None}))}
    io.print(total(chain))
    io.inspect(chain)
    inner = B(W{b: None})
    B(w) = B(W{b: Some(inner)})
    case w.b
        Some(_) -> io.print("nested")
        None -> io.print("flat")
    end
    _ = dbg w
    io.print(inner == B(W{b: None}))
    io.print(B(w) == inner)
    t = Tree{kids: [Branch(Tree{kids: []})]}
    io.inspect(t)
    io.print(t == Tree{kids: [Branch(Tree{kids: []})]})
    e = Expr.Neg(Boxed(Expr.Lit(3)))
    io.inspect(e)
    io.print(e == Expr.Neg(Boxed(Expr.Lit(3))))
end
`
	want := "3\n" +
		"Node{v: 1, next: Some(Link(Node{v: 2, next: None}))}\n" +
		"nested\n" +
		"dbg line 46: w = W{b: Some(B(W{b: None}))}\n" +
		"True\n" +
		"False\n" +
		"Tree{kids: [Branch(Tree{kids: []})]}\n" +
		"True\n" +
		"Neg(Boxed(Lit(3)))\n" +
		"True\n"
	irRunSource(t, src, want)
}
