package irbuild

import "testing"

// A call to an iter-sensitive function from inside an iteration callback:
// the callee's `continue` and bare `break` leave the callback as its own
// would, and its `break v` is `return v` then stop, so the callback runs on
// with v and the iteration stops once it answers.

// The three reduce shapes: a lambda that only forwards, one whose seed is a
// pattern, and one that computes before calling.
func TestIRSignalCall_ReduceShapes(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

fn keep(acc: #(Int, List<Int>), x: Int) -> #(Int, List<Int>) {
  if x == 2 { continue }
  #(acc.0 + x, acc.1 + [x])
}

fn main() {
  a = Iter.reduce([1, 2, 3], fn acc = #(0, []), x -> keep(acc, x))
  b = Iter.reduce([1, 2, 3], fn #(n, xs) = #(0, []), x -> keep(#(n, xs), x))
  c = Iter.reduce([1, 2, 3], fn acc = #(0, []), x -> {
    y = x - 1
    keep(acc, y)
  })
  io.print(Debug.inspect(a))
  io.print(Debug.inspect(b))
  io.print(Debug.inspect(c))
}
`, "#(4, [1, 3])\n#(4, [1, 3])\n#(1, [0, 1])\n")
}

// A binding of the call followed by more code: a `continue` from the callee
// skips the element, so nothing after the binding runs for it.
func TestIRSignalCall_BindingThenCode(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

fn skip2(x: Int) -> Int {
  if x == 2 { continue }
  x
}

fn main() {
  out = Iter.map([1, 2, 3], fn x -> {
    y = skip2(x)
    io.print("after ${y}")
    y * 10
  }) |> Iter.to_list()
  io.print(Debug.inspect(out))
}
`, "after 1\nafter 3\n[10, 30]\n")
}

// The call in `if` and `case` arms, piped, through a capture, and as a
// callback given by name.
func TestIRSignalCall_ArmsAndForms(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

fn skip2(x: Int) -> Int {
  if x == 2 { continue }
  x
}

fn is_big(n: Int) -> Bool {
  if n > 100 { break True }
  n > 2
}

fn main() {
  arms = Iter.map([1, 2, 3], fn x -> if x > 1 { skip2(x) } else { 0 }) |> Iter.to_list()
  io.print(Debug.inspect(arms))
  cases = Iter.map([1, 2, 3], fn x -> case x {
    1 -> skip2(x) * 100
    _ -> skip2(x)
  }) |> Iter.to_list()
  io.print(Debug.inspect(cases))
  piped = [1, 2, 3] |> Iter.map(fn x -> skip2(x)) |> Iter.to_list()
  io.print(Debug.inspect(piped))
  captured = Iter.map([1, 2, 3], &skip2(&1)) |> Iter.to_list()
  io.print(Debug.inspect(captured))
  io.print(Debug.inspect(Iter.find([1, 200, 3], f: is_big)))
  io.print(Debug.inspect(Iter.find([1, 200, 3], f: fn n -> is_big(n))))
}
`, "[0, 3]\n[100, 3]\n[1, 3]\n[1, 3]\nSome(200)\nSome(200)\n")
}

// `break v` through a call: the caller goes on with v and the iteration
// stops after it answers. A bare `break` stops at once.
func TestIRSignalCall_BreakValue(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

fn stop_at(x: Int) -> Int {
  if x == 3 { break x * 1000 }
  if x == 5 { break }
  x
}

fn main() {
  valued = Iter.map([1, 2, 3, 4], fn x -> {
    y = stop_at(x)
    io.print("got ${y}")
    y + 1
  }) |> Iter.to_list()
  io.print(Debug.inspect(valued))
  bare = Iter.map([1, 2, 4, 5, 6], fn x -> stop_at(x) + 1) |> Iter.to_list()
  io.print(Debug.inspect(bare))
}
`, "got 1\ngot 2\ngot 3000\n[2, 3, 3001]\n[2, 3, 5]\n")
}

// A two-level chain: the callback calls middle, which calls inner. Each
// `defer` runs as its own function leaves, innermost first, whether the
// signal is a `continue` or a `break v`.
func TestIRSignalCall_ChainAndDefers(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

fn inner(x: Int) -> Int {
  defer io.print("inner ${x}")
  if x == 2 { continue }
  if x == 3 { break x * 10 }
  x
}

fn middle(x: Int) -> Int {
  defer io.print("middle ${x}")
  inner(x) + 1
}

fn main() {
  out = Iter.map([1, 2, 3, 4], fn x -> {
    defer io.print("callback ${x}")
    middle(x) + 1000
  }) |> Iter.to_list()
  io.print(Debug.inspect(out))
}
`, "inner 1\nmiddle 1\ncallback 1\ninner 2\nmiddle 2\ncallback 2\ninner 3\nmiddle 3\ncallback 3\n[1002, 1031]\n")
}

// A struct-pattern seed whose callback calls an iter-sensitive function.
func TestIRSignalCall_StructPatternSeed(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

struct Acc {
  total: Int
  items: List<Int>
}

fn add(acc: Acc, x: Int) -> Acc {
  if x == 2 { continue }
  if x == 4 { break }
  #Acc{total: acc.total + x, items: acc.items + [x]}
}

fn main() {
  out = Iter.reduce([1, 2, 3, 4, 5], fn #Acc{total, items} = #Acc{total: 0, items: []}, x -> add(#Acc{total: total, items: items}, x))
  io.print(Debug.inspect(out))
}
`, "#Acc{total: 4, items: [1, 3]}\n")
}

// Every iteration function, its callback calling an iter-sensitive helper
// that is not its tail.
func TestIRSignalCall_EveryIterationFunction(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

fn skip(x: Int) -> Int {
  if x == 2 { continue }
  if x == 4 { break }
  x
}

fn decide(x: Int) -> Bool {
  if x == 2 { continue }
  if x == 5 { break True }
  x % 2 == 1
}

fn step(n: Int) -> Int {
  if n > 20 { break }
  n * 2
}

fn add(acc: Int, x: Int) -> Int {
  if x == 2 { continue }
  if x == 4 { break acc * 100 }
  acc + x
}

fn tick(n: Int) -> Int {
  if n == 5 { break n * 10 }
  n
}

fn halt(n: Int) -> Int {
  if n == 3 { break }
  n
}

fn main() {
  io.print(Debug.inspect(Iter.map([1, 2, 3, 4, 5], fn x -> skip(x) * 10) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.scan([1, 2, 3, 4, 5], fn s = 0, x -> add(s, x) + 1) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.filter([1, 2, 3, 4, 5, 6, 7], fn x -> decide(x) and True) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.take_while([1, 2, 3, 4, 5, 6, 7], fn x -> decide(x) or x > 2) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.drop_while([1, 2, 3, 4, 5, 6], fn x -> decide(x) and x < 4) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.flat_map([1, 2, 3, 4, 5], fn x -> [skip(x), x]) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.iterate(1, fn n -> step(n) + 0) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.reduce([1, 2, 3, 4, 5], fn acc = 0, x -> add(acc, x) + 1)))
  io.print(Debug.inspect(Iter.map_reduce([1, 2, 3, 4, 5], fn s = 0, x -> #(skip(x), s + x))))
  Iter.each([1, 2, 3, 4, 5], fn x -> io.print("each ${skip(x)}"))
  io.print(Debug.inspect(Iter.find([1, 2, 3, 4, 5, 6], fn x -> decide(x) and x > 3)))
  io.print(Debug.inspect(Iter.any?([2, 4, 6, 5, 7], fn x -> decide(x) and x > 6)))
  io.print(Debug.inspect(Iter.all?([1, 2, 3, 5, 6], fn x -> decide(x) or True)))
  io.print(Debug.inspect(Map.map_values(%{"a" => 1, "b" => 2, "c" => 3, "d" => 4, "e" => 5}, fn v -> skip(v) * 10)))
  io.print(Debug.inspect(Map.map_keys(%{1 => "a", 2 => "b", 3 => "c", 4 => "d", 5 => "e"}, fn k -> skip(k) + 100)))
  io.print(Debug.inspect(Iter.loop(fn n = 0 -> {
    m = tick(n + 1)
    m
  })))
  io.print(Debug.inspect(Iter.loop(fn n = 0 -> halt(n) + 1)))
}
`, "[10, 30]\n[2, 6, 601]\n[1, 3, 5]\n[1, 3, 4, 5]\n[4, 5, 6]\n[1, 1, 3, 3]\n[1, 2, 4, 8, 16]\n601\n#([1, 3], 4)\neach 1\neach 3\nSome(5)\nFalse\nTrue\n%{\"a\" => 10, \"c\" => 30}\n%{101 => \"a\", 103 => \"c\"}\n50\n3\n")
}
