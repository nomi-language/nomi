package irbuild

import "testing"

// `Iter.flat_map` and `Iter.flatten` view an inner part that is a source
// rather than a List or an Iter (Bytes, a Range, a Set, a Vector, a Map, a
// user source) as the Iter it is, and a flat_map callback
// that signals still skips or stops.
func TestIRFlatMapAndFlattenOverInnerSources_Run(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	const src = `import std::io

struct Pair
    a: Int
    b: Int
end

impl Iter for Pair
    fn each_while?(p: Pair, yield: (Int) -> Bool) -> Bool
        if yield(p.a) then yield(p.b) else False
    end
end

fn main()
    io.inspect(["ab", "cd"] |> Iter.flat_map(fn s -> String.graphemes(s)) |> Iter.to_list())
    io.inspect([1, 3] |> Iter.flat_map(fn n -> n..n + 2) |> Iter.to_list())
    io.inspect([1, 3] |> Iter.flat_map(fn n -> Set[n]) |> Iter.to_list())
    io.inspect([1, 3] |> Iter.flat_map(fn n -> Vector[n, n]) |> Iter.to_list())
    io.inspect([1, 3] |> Iter.flat_map(fn n -> {n => n * 2}) |> Iter.to_list())
    io.inspect([1, 3] |> Iter.flat_map(fn n -> Pair{a: n, b: n}) |> Iter.count())
    io.inspect([1, 2, 3] |> Iter.flat_map(fn n -> if n == 2 then continue else Vector[n, n]) |> Iter.to_list())
    io.inspect([1, 2, 3] |> Iter.flat_map(fn n -> if n == 2 then break Vector["z", "z"] else Vector["x"]) |> Iter.to_list())
    io.inspect(Iter.flatten([String.graphemes("ab"), String.graphemes("cd")]) |> Iter.to_list())
    io.inspect(Iter.flatten([1..3, 5..=6]) |> Iter.to_list())
    io.inspect(Iter.flatten([Set[1], Set[2]]) |> Iter.to_list())
    io.inspect(Iter.flatten([Vector[1, 2], Vector[3]]) |> Iter.to_list())
    io.inspect(Iter.flatten(Vector[String.graphemes("ab"), String.graphemes("c")]) |> Iter.to_list())
    io.inspect(Iter.flatten([String.to_bytes("hi")]) |> Iter.to_list())
    io.inspect(Iter.flatten([Pair{a: 1, b: 2}, Pair{a: 3, b: 4}]) |> Iter.to_list())
end
`
	const want = "[\"a\", \"b\", \"c\", \"d\"]\n" +
		"[1, 2, 3, 4]\n" +
		"[1, 3]\n" +
		"[1, 1, 3, 3]\n" +
		"[(1, 2), (3, 6)]\n" +
		"4\n" +
		"[1, 1, 3, 3]\n" +
		"[\"x\", \"z\", \"z\"]\n" +
		"[\"a\", \"b\", \"c\", \"d\"]\n" +
		"[1, 2, 5, 6]\n" +
		"[1, 2]\n" +
		"[1, 2, 3]\n" +
		"[\"a\", \"b\", \"c\"]\n" +
		"[104, 105]\n" +
		"[1, 2, 3, 4]\n"
	irRunSource(t, src, want)
}
