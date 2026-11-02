package irbuild

import "testing"

// A std interface with no rt table, held as a value (stdprogiface.go):
// Hashable at an annotated binding, a list element, a struct field, a
// parameter and a return, over program structs and over Int, whose std impl
// is a retained Nomi body.
func TestStdProgIface_HashableHeldAsAValue(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	irRunSource(t, `import std/io

struct P {
    n: Int
}

impl Hashable for P {
    fn hash(value: P) -> Int {
        value.n * 10
    }
}

struct Q {
    s: String
}

impl Hashable for Q {
    fn hash(value: Q) -> Int {
        String.length(value.s)
    }
}

struct Holder {
    h: Hashable
}

fn pick(flag: Bool) -> Hashable {
    if flag {
        return P{n: 4}
    }
    Q{s: "abc"}
}

fn total(hs: List<Hashable>) -> Int {
    hs |> Iter.map(&Hashable.hash(&1)) |> Iter.sum()
}

fn main() {
    h: Hashable = P{n: 3}
    io.print(Int.to_string(Hashable.hash(h)))
    io.print(Int.to_string(total([P{n: 1}, Q{s: "xy"}])))
    holder = Holder{h: Q{s: "a"}}
    io.print(Int.to_string(Hashable.hash(holder.h)))
    io.print(Int.to_string(Hashable.hash(pick(True))))
    io.print(Int.to_string(Hashable.hash(pick(False))))
    s: Hashable = 7
    io.print(Int.to_string(Hashable.hash(s)))
    io.print(Int.to_string(total([P{n: 2}, 5])))
}
`, "30\n12\n1\n40\n3\n7\n25\n")
}

// A std GENERIC interface held at its instantiation: Contains<Int> over two
// program structs, dispatched by a qualified call and by the `in` operator
// whose lambda parameter's type the checker inferred, and Contains<String>
// over a String, whose std impl at that argument is chosen.
func TestStdProgIface_ContainsHeldAtAnInstantiation(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	irRunSource(t, `import std/io

struct Bag {
    n: Int
}

impl Contains<Int> for Bag {
    fn contains(c: Bag, x: Int) -> Bool {
        x <= c.n
    }
}

struct Exactly {
    v: Int
}

impl Contains<Int> for Exactly {
    fn contains(c: Exactly, x: Int) -> Bool {
        x == c.v
    }
}

fn holders(x: Int, cs: List<Contains<Int>>) -> Int {
    cs |> Iter.filter(fn c -> x in c) |> Iter.count()
}

fn main() {
    b: Contains<Int> = Bag{n: 3}
    io.print(Bool.to_string(2 in b))
    io.print(Bool.to_string(Contains.contains(b, 5)))
    io.print(Int.to_string(holders(3, [Bag{n: 5}, Exactly{v: 3}, Exactly{v: 4}])))
    t: Contains<String> = "hello"
    io.print(Bool.to_string("ell" in t))
    io.print(Bool.to_string("z" in t))
}
`, "True\nFalse\n2\nTrue\nFalse\n")
}

// A String held as Matcher, whose std impl is a set of host functions,
// dispatched through the trampolines the program builds for them.
func TestStdProgIface_HostImplsDispatchThroughTrampolines(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	irRunSource(t, `import std/io
import std/matcher.Matcher

fn main() {
    m: Matcher = "a"
    io.print(Bool.to_string(Matcher.is_contained_in(m, "cat")))
    io.print(Bool.to_string(Matcher.is_prefix_of(m, "cat")))
}
`, "True\nFalse\n")
}

// A value boxed in one file dispatches to an impl recorded in another, and a
// sibling's function taking a std existential is called with this file's.
func TestStdProgIface_AcrossFiles(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	typeCycleRun(t, map[string]string{
		"nomi.toml": "[module]\nname = \"held\"\nentry_points = [\"main\"]\n",
		"main.nomi": `import shapes.{Square, Bag, total, holds}
import std/io

struct Local {
    v: Int
}

impl Hashable for Local {
    fn hash(l: Local) -> Int {
        l.v
    }
}

fn main() {
    h: Hashable = Square{side: 2}
    io.print(Int.to_string(Hashable.hash(h)))
    io.print(Int.to_string(total([Square{side: 1}, Local{v: 5}, 3])))
    io.print(Bool.to_string(holds(Bag{n: 4}, 2)))
    c: Contains<Int> = Bag{n: 1}
    io.print(Bool.to_string(2 in c))
}
`,
		"shapes.nomi": `pub struct Square {
    side: Int
}

impl Hashable for Square {
    fn hash(s: Square) -> Int {
        s.side * 100
    }
}

pub struct Bag {
    n: Int
}

impl Contains<Int> for Bag {
    fn contains(c: Bag, x: Int) -> Bool {
        x <= c.n
    }
}

pub fn total(hs: List<Hashable>) -> Int {
    hs |> Iter.map(&Hashable.hash(&1)) |> Iter.sum()
}

pub fn holds(c: Contains<Int>, x: Int) -> Bool {
    x in c
}
`,
	}, "200\n108\nTrue\nFalse\n")
}
