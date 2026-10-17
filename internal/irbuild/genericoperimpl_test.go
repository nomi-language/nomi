package irbuild

import "testing"

// An operator impl on a generic receiver lowers at the left operand's
// instance. A user type's block is registered per instance and selected from
// operOrder; a std container's is the impl body instantiated at the element
// type, as `Add.add(a, b)` is.

func TestIRGenericOperImpl_UserType(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

struct Box<T> {
    items: List<T>
}

impl Add<T, Box<T>> for Box<T> {
    fn add(b: Box<T>, rhs: T) -> Box<T> {
        Box{items: b.items + [rhs]}
    }
}

fn grow<T>(b: Box<T>, x: T) -> Box<T> {
    b + x
}

fn main() {
    io.print((Box{items: [1]} + 2).items)
    io.print((Box{items: ["a"]} + "b").items)
    io.print(grow(Box{items: [True]}, False).items)
}
`, "[1, 2]\n[a, b]\n[True, False]\n")
}

func TestIRGenericOperImpl_StdSet(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

fn plus<T>(a: Set<T>, b: Set<T>) -> Set<T> where T: Hashable {
    a + b
}

fn left() -> Set<Int> {
    io.print("left")
    Set[1, 2]
}

fn main() {
    io.print(Set[1, 2] + Set[2, 3])
    io.print(Set[1, 2] + Set[])
    io.print(Set["a"] + Set["b"])
    io.print(Set[1, 2, 3] - Set[2])
    io.print(Set[1, 2] - Set[9])
    io.print(Add.add(Set[1], Set[2]))
    io.print(Subtract.subtract(Set[1, 2], Set[1]))
    io.print(plus(Set["x"], Set["y"]))
    io.print(left() + Set[3] - Set[1])
}
`, "Set[1, 2, 3]\nSet[1, 2]\nSet[a, b]\nSet[1, 3]\nSet[1, 2]\nSet[1, 2]\nSet[2]\nSet[x, y]\nleft\nSet[2, 3]\n")
}

// A std operator body that calls a bare host member of its receiver's inherent
// block (`concat(lhs, rhs)` in Vector's and List's `Add` impls) lowers that
// call as the owner-qualified `Vector.concat` / `List.concat` it names.
func TestIRGenericOperImpl_StdBareHostSibling(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

struct Point {
    x: Int
}

fn join<T>(a: Vector<T>, b: Vector<T>) -> Vector<T> {
    a + b
}

fn main() {
    a = Vector[1, 2]
    io.print(a + Vector[3])
    io.print(Add.add(a, Vector[3]))
    io.print(Vector["x"] + Vector["y", "z"])
    io.print(join(Vector[True], Vector[False]))
    io.print(Vector.length(Vector[Point{x: 1}] + Vector[Point{x: 2}]))
    io.print(Add.add([1], [2]))
}
`, "Vector[1, 2, 3]\nVector[1, 2, 3]\nVector[x, y, z]\nVector[True, False]\n2\n[1, 2]\n")
}

// `Map + Map` lowers through std/maps' generic `Add` instance, whose body is
// the owner-qualified `Map.merge`: the right-hand map wins on a shared key.
func TestIRGenericOperImpl_StdMap(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

struct Point {
    x: Int
}

derive Hashable for Point

fn merged<K, V>(a: Map<K, V>, b: Map<K, V>) -> Map<K, V> {
    a + b
}

fn main() {
    io.print(Map{"a" => 1} + Map{"a" => 9, "b" => 2})
    io.print(Add.add(Map{"a" => 1}, Map{"b" => 2}))
    io.print(merged(Map{1 => "x"}, Map{2 => "y", 1 => "z"}))
    io.print(Map.size(Map{Point{x: 1} => True} + Map{Point{x: 2} => False}))
    io.print(Map{"p" => Point{x: 1}} + Map{"p" => Point{x: 2}} == Map{"p" => Point{x: 2}})
    e: Map<String, Int> = Map.empty()
    io.print(e + e)
}
`, "Map{a => 9, b => 2}\nMap{a => 1, b => 2}\nMap{1 => z, 2 => y}\n2\nTrue\nMap{}\n")
}

// Instant has two `Subtract` impls, told apart by the right operand: `Instant -
// Duration` is an Instant and `Instant - Instant` is a Duration. Operator and
// interface-qualified calls each select the impl by the right operand's type.
func TestIRGenericOperImpl_InstantSubtract(t *testing.T) {
	verifyLambdaProgram(t, `import std/duration.Duration
import std/instant.Instant
import std/io

fn main() {
    a = Instant.from_seconds(15)
    b = Instant.from_seconds(10)
    io.print(Duration.as_nanos(a - b))
    io.print(Duration.as_nanos(b - a))
    io.print(Instant.to_seconds(a - Duration.seconds(5)))
    io.print(Duration.as_nanos(Subtract.subtract(a, b)))
    io.print(Instant.to_seconds(Subtract.subtract(a, Duration.seconds(1))))
    io.print(Instant.to_seconds(a + Duration.seconds(1)))
    io.print(b + (a - b) == a)
}
`, "5000000000\n-5000000000\n10\n5000000000\n14\n16\nTrue\n")
}
