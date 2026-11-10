package vmhost_test

import "testing"

// A derived Equatable compares a Range field through `Equatable.equal`, and
// a derived Hashable hashes it through `Hashable.hash`, neither of which
// std's Range declares an impl of: they are Range's structural equality,
// as `==` on two Ranges is, and the hash that agrees with it.
func TestRun_DerivedEqualityOverARangeField(t *testing.T) {
	out := runOutput(t, `import std::io

struct Drv {
    v: Range<Int>
}

derive Equatable for Drv
derive Hashable for Drv

fn main() {
    d = Drv{v: 1..4}
    io.print(Debug.inspect(d == d))
    io.print(Debug.inspect(d == Drv{v: 1..5}))
    io.print(Debug.inspect(Equatable.equal(1..4, 2..4)))
    io.print(Debug.inspect(Hashable.hash(d) == Hashable.hash(Drv{v: 1..4})))
}
`)
	if want := "True\nFalse\nFalse\nTrue\n"; out != want {
		t.Fatalf("got %q, want %q", out, want)
	}
}

// A derived ToJson and FromJson over a Map keyed by an alias of String: the
// derive's check sees the alias's target, and the round trip runs.
func TestRun_DerivedJsonOverAMapKeyedByAnAlias(t *testing.T) {
	out := runOutput(t, `import std::io
import std::json.{FromJson, ToJson}

typealias Key String

struct Bag {
    m: Map<Key, Int>
}

derive Equatable for Bag
derive ToJson for Bag
derive FromJson for Bag

fn main() {
    b = Bag{m: %{"a" => 1}}
    io.print(Debug.inspect(FromJson.from_json<Bag>(ToJson.to_json(b)) == Ok(b)))
}
`)
	if want := "True\n"; out != want {
		t.Fatalf("got %q, want %q", out, want)
	}
}

// An owner function's generic argument written as a struct literal whose
// field is a value an enum embeds, where the call's result is expected as
// the enum: the checker instantiates the function at the enum, and the
// literal is built at that instance, its field widened into the enum.
func TestRun_OwnerGenericFunctionResultWidenedIntoItsEnum(t *testing.T) {
	out := runOutput(t, `import std::io

struct Spot {
    n: Int
}

enum Shape {
    embeds Spot
    Dot
}

struct Own<A> {
    v: A
}

impl Own<A> {
    pub fn get<A>(o: Own<A>) -> A {
        o.v
    }
}

fn take(a: Shape) -> Shape {
    a
}

fn main() {
    io.print(Debug.inspect(take(Own.get(Own{v: Spot{n: 3}}))))
    s: Shape = Own.get(Own{v: Spot{n: 4}})
    io.print(Debug.inspect(s is Shape.Dot))
}
`)
	if want := "Spot{n: 3}\nFalse\n"; out != want {
		t.Fatalf("got %q, want %q", out, want)
	}
}
