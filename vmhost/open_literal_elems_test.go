package vmhost_test

import (
	"strings"
	"testing"
)

// A map literal whose keys or values are still open in a type variable on
// one side (`None`, `[]`, `Ok(1)`) takes the other entries' type, annotated
// or not, and runs. The checker rejected each map below ("map key type
// mismatch: expected Option<Int>, got Option<?1>"), and the builder declined
// `{1 => [], 2 => [1]}`, whose value kinds join only through the checked
// type.
func TestOpenLiteralElems_MapsRun(t *testing.T) {
	src := `import std::io

fn main()
    a = {Some(1) => 1, None => 2}
    b: Map<Option<Int>, Int> = {Some(1) => 1, None => 2}
    c = {None => 1, Some(2) => 3}
    d = {1 => None, 2 => Some(1)}
    e = {1 => [], 2 => [1]}
    f = {[] => 1, [1] => 2}
    g = {Ok(1) => 1, Err("e") => 2}
    h = {1 => {None => [Some(1)]}, 2 => {Some(2) => [None]}}
    i: Map<Int, Option<Int>> = {1 => None, 2 => Some(3)}
    l = [None, Some(1)]
    io.print(Debug.inspect((a, b, c, d)))
    io.print(Debug.inspect((e, f, g)))
    io.print(Debug.inspect((h, i, l)))
    io.print("${Map.get(a, None)} ${Map.get(e, 1)}")
end
`
	want := strings.Join([]string{
		"({Some(1) => 1, None => 2}, {Some(1) => 1, None => 2}, {None => 1, Some(2) => 3}, {1 => None, 2 => Some(1)})",
		`({1 => [], 2 => [1]}, {[] => 1, [1] => 2}, {Ok(1) => 1, Err("e") => 2})`,
		"({1 => {None => [Some(1)]}, 2 => {Some(2) => [None]}}, {1 => None, 2 => Some(3)}, [None, Some(1)])",
		"Some(2) Some([])",
		"",
	}, "\n")
	if got := runSourceOutput(t, src); got != want {
		t.Errorf("output\n%s\nwant\n%s", got, want)
	}
}

// A set or vector literal whose items differ by an empty collection
// (`[[], [1]]`, `[[], [1]]`) takes the checked element type, annotated
// or not, and runs; so does one whose items are all empty where the checked
// type gives the element (`[[]]` inside `[[[]], [[1]]]`). The checker
// accepted each, and the IR builder declined it: the item kinds (an empty
// list beside a List<Int>) have no embeds join. An embedded value beside
// an empty collection still widens into its enum.
func TestOpenLiteralElems_SetsAndVectorsRun(t *testing.T) {
	src := `import std::io

struct Circle
  r: Int
end

enum Shape
  embeds Circle
  Dot
end

derive Equatable for Circle
derive Hashable for Circle
derive Equatable for Shape
derive Hashable for Shape

fn main()
    a = Set[[], [1]]
    b = Vector[[1], []]
    c: Set<List<Int>> = Set[[], [1]]
    d: Vector<List<Int>> = Vector[[], [1]]
    e = Set[Set[], Set[1]]
    f = Vector[Vector[], Vector[1]]
    g: Set<Set<Int>> = Set[Set[], Set[1]]
    h = Vector[{}, {1 => 2}]
    i = Set[Set[[]], Set[[1]]]
    j = Vector[Vector[[]], Vector[[1]]]
    k: Set<List<Int>> = Set[[]]
    l = {1 => Set[[]], 2 => Set[[1]]}
    m = Set[None, Some(1)]
    n = Vector[Ok(1), Err("e")]
    o = Vector[None, Some([]), Some([1])]
    ci = Circle{r: 1}
    s: Shape = .Dot
    p = Vector[[ci], [], [s]]
    q = Set[Set[ci], Set[], Set[s]]
    io.print(Debug.inspect((a, b, c, d)))
    io.print(Debug.inspect((e, f, g, h)))
    io.print(Debug.inspect((i, j, k, l)))
    io.print(Debug.inspect((m, n, o)))
    io.print(Debug.inspect((p, q)))
    io.print("${Set.contains?(a, [])} ${Set.contains?(i, Set[[1]])} ${Vector.get(b, 1)}")
end
`
	want := strings.Join([]string{
		"(Set[[], [1]], Vector[[1], []], Set[[], [1]], Vector[[], [1]])",
		"(Set[Set[], Set[1]], Vector[Vector[], Vector[1]], Set[Set[], Set[1]], Vector[{}, {1 => 2}])",
		"(Set[Set[[]], Set[[1]]], Vector[Vector[[]], Vector[[1]]], Set[[]], {1 => Set[[]], 2 => Set[[1]]})",
		`(Set[None, Some(1)], Vector[Ok(1), Err("e")], Vector[None, Some([]), Some([1])])`,
		"(Vector[[Circle{r: 1}], [], [Dot]], Set[Set[Circle{r: 1}], Set[], Set[Dot]])",
		"True True Some([])",
		"",
	}, "\n")
	if got := runSourceOutput(t, src); got != want {
		t.Errorf("output\n%s\nwant\n%s", got, want)
	}
}

// A literal whose items differ by an empty collection below their top runs:
// one inside a tuple (`[(1, []), (2, [3])]`), a variant payload
// (`[Some([]), Some([1])]`), a record or struct field, or a nested
// collection (`[[], [[]], [[1]]]`), in a list, set, vector or map. The
// checker accepted each, and the IR builder declined it: an item such as
// `(1, [])` was lowered without the literal's checked element type, so its
// `[]` kept the empty-list kind and the items did not join. Each item is now
// lowered against the checked element type, so the empty collection is
// typed where it sits.
func TestOpenLiteralElems_NestedEmptyCollectionsRun(t *testing.T) {
	src := `import std::io

struct P
  a: List<Int>
end

struct Box<T>
  v: T
end

fn main()
    a = Vector[(1, []), (2, [3])]
    b = [[], [[]], [[1]]]
    c = {1 => (None, []), 2 => (Some(1), [2])}
    d = [Some([]), Some([1])]
    e = [P{a: []}, P{a: [1]}]
    f = [Box{v: []}, Box{v: [1]}]
    g = [{a: [], b: 1}, {a: [2], b: 3}]
    h = Set[(1, []), (2, [3])]
    i = Set[Set[[]], Set[[1]]]
    j = Vector[[Set[]], [Set[1]]]
    k = Vector[Some(Vector[]), Some(Vector[1])]
    l = {1 => [[]], 2 => [[1]]}
    m = {(1, []) => 1, (2, [3]) => 2}
    n = [(1, {}), (2, {"a" => 1})]
    o = [([], 1), ([2], 3)]
    io.print(Debug.inspect((a, b, c)))
    io.print(Debug.inspect((d, e, f, g)))
    io.print(Debug.inspect((h, i, j, k)))
    io.print(Debug.inspect((l, m, n, o)))
    io.print("${a == Vector[(1, []), (2, [3])]} ${Set.contains?(h, (1, []))} ${Map.get(m, (2, [3]))}")
    case b
        [[], [[]], [[x]]] -> io.print("${x}")
        _ -> io.print("no")
    end
end
`
	want := strings.Join([]string{
		`(Vector[(1, []), (2, [3])], [[], [[]], [[1]]], {1 => (None, []), 2 => (Some(1), [2])})`,
		`([Some([]), Some([1])], [P{a: []}, P{a: [1]}], [Box{v: []}, Box{v: [1]}], [{a: [], b: 1}, {a: [2], b: 3}])`,
		`(Set[(1, []), (2, [3])], Set[Set[[]], Set[[1]]], Vector[[Set[]], [Set[1]]], Vector[Some(Vector[]), Some(Vector[1])])`,
		`({1 => [[]], 2 => [[1]]}, {(1, []) => 1, (2, [3]) => 2}, [(1, {}), (2, {"a" => 1})], [([], 1), ([2], 3)])`,
		"True True Some(2)",
		"1",
		"",
	}, "\n")
	if got := runSourceOutput(t, src); got != want {
		t.Errorf("output\n%s\nwant\n%s", got, want)
	}
}
