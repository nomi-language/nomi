package vmhost_test

import "testing"

// A capture of a distinct type's call form runs as the function it is
// (spec §7 *Constructors as Function Values*): a callback, piped, bound
// with and without a type, over a tuple with one element or both left open
// and given whole, over a list, a generic type, and beside the forms that
// already ran.
func TestCapture_ADistinctTypesCallFormRunsAsAFunction(t *testing.T) {
	out := runOutput(t, `import std::io

type Id Int end

type Pair (Int, Int) end

type Ids List<Int> end

type Wrap<T> T end

type Triple (Int, String, Bool) end

enum E
    embeds Id
end

fn apply(f: (Int) -> Id, n: Int) -> Id
    f(n)
end

fn main()
    io.inspect(Iter.map([1, 2], &Id(&1)) |> Iter.to_list())
    io.inspect([1, 2] |> Iter.map(&Id(&1)) |> Iter.to_list())
    io.inspect(Iter.map([1, 2], &Pair(&1, 0)) |> Iter.to_list())
    io.inspect(Iter.map([1, 2], &Pair(0, &1)) |> Iter.to_list())
    io.inspect(Iter.map([(1, 2)], &Pair(&1)) |> Iter.to_list())
    io.inspect(Iter.map([[1], [2]], &Ids(&1)) |> Iter.to_list())
    io.inspect(Iter.map(["a", "b"], &Wrap(&1)) |> Iter.to_list())
    io.inspect(Iter.map([1, 2], &Id(&1 + 1)) |> Iter.to_list())
    io.inspect(Iter.map([1, 2], &E.Id(&1)) |> Iter.to_list())
    f: (Int) -> Id = &Id(&1)
    io.inspect(f(3))
    g = &Pair(&1, &2)
    io.inspect(g(1, 2))
    h = &Id(&1)
    io.inspect(h(4))
    io.inspect(apply(&Id(&1), 5))
    t = &Triple(&1, &2, True)
    io.inspect(t(1, "a"))
    io.inspect(Option.map(Some(7), &Id(&1)))
end
`)
	want := "[Id(1), Id(2)]\n" +
		"[Id(1), Id(2)]\n" +
		"[Pair(1, 0), Pair(2, 0)]\n" +
		"[Pair(0, 1), Pair(0, 2)]\n" +
		"[Pair(1, 2)]\n" +
		"[Ids([1]), Ids([2])]\n" +
		"[Wrap(\"a\"), Wrap(\"b\")]\n" +
		"[Id(2), Id(3)]\n" +
		"[Id(1), Id(2)]\n" +
		"Id(3)\n" +
		"Pair(1, 2)\n" +
		"Id(4)\n" +
		"Id(5)\n" +
		"Triple(1, \"a\", True)\n" +
		"Some(Id(7))\n"
	if out != want {
		t.Fatalf("got:\n%s\nwant:\n%s", out, want)
	}
}
