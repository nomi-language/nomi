package irbuild

import "testing"

// An iter-sensitive function acts on an iteration only as its callback
// itself, passed positionally, by name or piped; a seeded iteration takes
// its starting value as `from:`. Its `continue` skips the element, its bare
// `break` stops, and its `break v` answers v and stops, as the callback's own
// would. The checker rejects every call of it
// (internal/analysis/iter_sensitive_call_test.go); `Iter.loop` over a named
// step is the one call the builder lowers (irsignalcall.go).

// The function itself as the callback of every iteration function that
// takes one without a seed, positional, by name and piped.
func TestIRSignalCall_TheCallbackItself(t *testing.T) {
	verifyLambdaProgram(t, `import std::io

fn skip(x: Int) -> Int
  if x == 2 then continue
  if x == 4 then break
  x * 10
end

fn decide?(x: Int) -> Bool
  if x == 2 then continue
  if x == 5 then break True
  Int.remainder(x, 2) == 1
end

fn grow(n: Int) -> Int
  if n > 20 then break
  n * 2
end

fn pair(x: Int) -> List<Int>
  if x == 2 then continue
  if x == 4 then break
  [x, x]
end

fn show(x: Int)
  if x == 2 then continue
  if x == 4 then break
  io.print("each ${x}")
end

fn main()
  io.print(Debug.inspect(Iter.map([1, 2, 3, 4, 5], skip) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.filter([1, 2, 3, 4, 5, 6, 7], decide?) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.take_while([1, 2, 3, 4, 5, 6, 7], decide?) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.drop_while([1, 2, 3, 4, 5, 6], decide?) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.flat_map([1, 2, 3, 4, 5], pair) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.iterate(1, grow) |> Iter.to_list()))
  Iter.each([1, 2, 3, 4, 5], show)
  io.print(Debug.inspect(Iter.find([1, 2, 3, 4, 5, 6], decide?)))
  io.print(Debug.inspect(Iter.any_match?([2, 4, 6, 5, 7], decide?)))
  io.print(Debug.inspect(Iter.all_match?([1, 2, 3, 5, 6], decide?)))
  io.print(Debug.inspect(Map.map_values({"a" => 1, "b" => 2, "c" => 3, "d" => 4, "e" => 5}, skip)))
  io.print(Debug.inspect(Map.map_keys({1 => "a", 2 => "b", 3 => "c", 4 => "d", 5 => "e"}, skip)))
  io.print(Debug.inspect(Iter.find([1, 2, 3, 4, 5, 6], f: decide?)))
  io.print(Debug.inspect([1, 2, 3, 4, 5] |> Iter.map(skip) |> Iter.to_list()))
end
`, "[10, 30]\n[1, 3, 5]\n[1, 3]\n[4, 5, 6]\n[1, 1, 3, 3]\n[1, 2, 4, 8, 16]\neach 1\neach 3\nSome(1)\nTrue\nTrue\n{\"a\" => 10, \"c\" => 30}\n{10 => \"a\", 30 => \"c\"}\nSome(1)\n[10, 30]\n")
}

// The function itself as the callback of every seeded iteration function,
// its starting value given as `from:`: positional, piped, by name, with
// `from:` written first, and `Iter.loop` over a named step whose `break`,
// `break v` and `continue` are the loop's.
func TestIRSignalCall_ASeededCallWithFrom(t *testing.T) {
	verifyLambdaProgram(t, `import std::io

fn add(acc: Int, x: Int) -> Int
  if x == 2 then continue
  if x == 4 then break acc * 100
  acc + x
end

fn emit(s: Int, x: Int) -> (Int, Int)
  if x == 2 then continue
  if x == 4 then break
  (s + x, x * 10)
end

fn tick(n: Int) -> Int
  if n == 5 then break n * 10
  n + 1
end

fn halt(n: Int) -> Int
  if n == 3 then break
  n + 1
end

fn odd_steps(n: Int) -> Int
  if Int.remainder(n, 2) == 0 then
    return n + 3
  end
  if n > 10 then break n
  n + 1
end

fn main()
  io.print(Debug.inspect(Iter.reduce([1, 2, 3, 4, 5], 0, add)))
  io.print(Debug.inspect(Iter.reduce([1, 2, 3], 10, add)))
  io.print(Debug.inspect([1, 2, 3] |> Iter.reduce(0, add)))
  io.print(Debug.inspect(Iter.reduce([1, 2, 3], f: add, from: 0)))
  io.print(Debug.inspect(Iter.reduce([1, 2, 3], 0, add)))
  io.print(Debug.inspect(Iter.scan([1, 2, 3, 4, 5], 0, add) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.map_reduce([1, 2, 3, 4, 5], 0, emit)))
  io.print(Debug.inspect(Iter.loop(0, tick)))
  io.print(Debug.inspect(Iter.loop(0, halt)))
  io.print(Debug.inspect(Iter.loop(1, odd_steps)))
  io.print(Debug.inspect(Iter.loop(f: tick, from: 2)))
end
`, "400\n14\n4\n4\n4\n[1, 4, 400]\n(4, [10, 30])\n50\n3\n13\n50\n")
}

// `from:` with a callback that is not an iter-sensitive function: an ordinary
// named function, an owner's function, a capture, and a lambda without a
// default whose own `break` and `continue` act on the fold or the loop.
func TestIRSignalCall_FromWithAnyCallback(t *testing.T) {
	verifyLambdaProgram(t, `import std::io

fn plus(a: Int, b: Int) -> Int
  a + b
end

fn main()
  io.print(Debug.inspect(Iter.reduce([1, 2, 3], 0, plus)))
  io.print(Debug.inspect(Iter.reduce([1, 2, 3], 100, Int.add)))
  io.print(Debug.inspect(Iter.reduce([1, 2, 3], 0, fn a, b -> a * 10 + b)))
  io.print(Debug.inspect(Iter.reduce([1, 2, 3, 4], 0, fn acc, x ->
    if x == 2 then continue
    if x == 4 then break acc * 10
    acc + x
  end)))
  io.print(Debug.inspect(Iter.scan([1, 2, 3], 1, plus) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.map_reduce(["a", "bb"], 0, fn n, s -> (n + 1, s + s))))
  io.print(Debug.inspect(Iter.loop(1, fn n ->
    if n > 4 then break n
    n + 2
  end)))
  io.print(Debug.inspect(Iter.loop(0, fn x -> if x > 3 then break else x + 1)))
  io.print(Debug.inspect(Iter.reduce([1, 2, 3], 0, fn a, b -> if b == 2 then continue else a + b)))
  empty: List<Int> = []
  io.print(Debug.inspect(Iter.reduce(empty, 7, plus)))
end
`, "6\n106\n123\n40\n[2, 4, 7]\n(2, [\"aa\", \"bbbb\"])\n5\n4\n4\n7\n")
}

// A loop over a function value that cannot signal never ends, and lowers as
// a loop with no `break` does: a partial capture, a struct field's function,
// a local function value and a named function.
func TestIRSignalCall_ALoopOverAnyFunctionValueLowers(t *testing.T) {
	const src = `import std::io

struct Cfg
  step: (Int) -> Int
end

fn up(n: Int) -> Int
  n + 1
end

fn bump(n: Int, by: Int) -> Int
  n + by
end

fn partial() -> Int
  Iter.loop(1, fn x -> bump(x, 4))
end

fn field() -> Int
  cfg = Cfg{step: up}
  Iter.loop(0, cfg.step)
end

fn local() -> Int
  f = fn n: Int -> n + 2
  Iter.loop(0, f)
end

fn named() -> Int
  Iter.loop(0, up)
end

fn main()
  io.print(partial() + field() + local() + named())
end
`
	if declined := irDeclinesOf(t, src); len(declined) != 0 {
		t.Fatalf("declined %v; want every body lowered", declined)
	}
}

// A pattern-bound starting value, a tuple and a struct, given as `from:`.
func TestIRSignalCall_PatternSeedFrom(t *testing.T) {
	verifyLambdaProgram(t, `import std::io

struct Acc
  total: Int
  items: List<Int>
end

fn keep(acc: (Int, List<Int>), x: Int) -> (Int, List<Int>)
  if x == 2 then continue
  (acc.first + x, acc.second + [x])
end

fn add(acc: Acc, x: Int) -> Acc
  if x == 2 then continue
  if x == 4 then break
  Acc{total: acc.total + x, items: acc.items + [x]}
end

fn main()
  a = Iter.reduce([1, 2, 3], (0, []), keep)
  io.print(Debug.inspect(a))
  b = Iter.reduce([1, 2, 3, 4, 5], Acc{total: 0, items: []}, add)
  io.print(Debug.inspect(b))
  c = Iter.reduce([1, 2, 3], (0, []), fn (n, xs), x -> (n + x, xs + [x]))
  io.print(Debug.inspect(c))
end
`, "(4, [1, 3])\nAcc{total: 4, items: [1, 3]}\n(6, [1, 2, 3])\n")
}

// A `defer` in the function runs as it leaves, whatever it leaves with, as
// an iteration's callback and as a loop's named step.
func TestIRSignalCall_DefersRunAsTheFunctionLeaves(t *testing.T) {
	verifyLambdaProgram(t, `import std::io

fn inner(x: Int) -> Int
  defer io.print("inner ${x}")
  if x == 2 then continue
  if x == 3 then break x * 10
  x
end

fn step(n: Int) -> Int
  defer io.print("step ${n}")
  if n == 1 then return 2
  if n == 3 then break n * 10
  n + 1
end

fn main()
  out = Iter.map([1, 2, 3, 4], inner) |> Iter.to_list()
  io.print(Debug.inspect(out))
  io.print(Debug.inspect(Iter.loop(0, step)))
end
`, "inner 1\ninner 2\ninner 3\n[1, 30]\nstep 0\nstep 1\nstep 2\nstep 3\n30\n")
}

// A generic iter-sensitive function as the callback.
func TestIRSignalCall_AGenericFunction(t *testing.T) {
	verifyLambdaProgram(t, `import std::io

fn head_or_skip<T>(xs: List<T>) -> T
  case List.first(xs)
    Some(x) -> x
    None -> continue
  end
end

fn main()
  io.print(Debug.inspect(Iter.map([[1], [], [2]], head_or_skip) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.map([["a"], [], ["b"]], head_or_skip) |> Iter.to_list()))
end
`, "[1, 2]\n[\"a\", \"b\"]\n")
}

// Another file's iter-sensitive function: `pub`, passed qualified and by a
// selective import, to an unseeded iteration, a fold with `from:` and a
// loop with `from:`.
func TestIRSignalCall_AnotherFilesFunction(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
import lib
import lib.{keep, add, step}

fn main()
  io.print(Debug.inspect(Iter.map([3, -1, 4, 500, 6], lib.keep) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.map([3, -1, 4, 500, 6], keep) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.reduce([1, -5, 2], 0, lib.add)))
  io.print(Debug.inspect(Iter.reduce([1, -5, 2], 0, add)))
  io.print(Debug.inspect(Iter.loop(0, lib.step)))
  io.print(Debug.inspect(Iter.loop(1, step)))
end
`, "[6, 8, 500]\n[6, 8, 500]\n3\n3\n300\n300\n", map[string]string{"lib.nomi": `pub fn keep(n: Int) -> Int
  if n < 0 then continue
  if n > 100 then break n
  n * 2
end

pub fn add(acc: Int, n: Int) -> Int
  if n < 0 then continue
  acc + n
end

pub fn step(n: Int) -> Int
  if n >= 3 then break n * 100
  n + 1
end
`})
}
