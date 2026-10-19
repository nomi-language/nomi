package irbuild

import "testing"

// An iter-sensitive function acts on an iteration only as its callback: passed
// as the callback itself, or as the whole body of a callback lambda or
// capture that forwards its parameters (irsignalcall.go). Its `continue`
// skips the element, its bare `break` stops, and its `break v` answers v and
// stops, as the callback's own would. The checker rejects every other call
// (internal/analysis/iter_sensitive_call_test.go).

// The function itself as the callback of every iteration function that
// takes one without a seed, positional, by name and as a capture.
func TestIRSignalCall_TheCallbackItself(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

fn skip(x: Int) -> Int {
  if x == 2 { continue }
  if x == 4 { break }
  x * 10
}

fn decide(x: Int) -> Bool {
  if x == 2 { continue }
  if x == 5 { break True }
  x % 2 == 1
}

fn grow(n: Int) -> Int {
  if n > 20 { break }
  n * 2
}

fn pair(x: Int) -> List<Int> {
  if x == 2 { continue }
  if x == 4 { break }
  [x, x]
}

fn show(x: Int) {
  if x == 2 { continue }
  if x == 4 { break }
  io.print("each ${x}")
}

fn main() {
  io.print(Debug.inspect(Iter.map([1, 2, 3, 4, 5], skip) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.filter([1, 2, 3, 4, 5, 6, 7], decide) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.take_while([1, 2, 3, 4, 5, 6, 7], decide) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.drop_while([1, 2, 3, 4, 5, 6], decide) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.flat_map([1, 2, 3, 4, 5], pair) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.iterate(1, grow) |> Iter.to_list()))
  Iter.each([1, 2, 3, 4, 5], show)
  io.print(Debug.inspect(Iter.find([1, 2, 3, 4, 5, 6], decide)))
  io.print(Debug.inspect(Iter.any?([2, 4, 6, 5, 7], decide)))
  io.print(Debug.inspect(Iter.all?([1, 2, 3, 5, 6], decide)))
  io.print(Debug.inspect(Map.map_values(%{"a" => 1, "b" => 2, "c" => 3, "d" => 4, "e" => 5}, skip)))
  io.print(Debug.inspect(Map.map_keys(%{1 => "a", 2 => "b", 3 => "c", 4 => "d", 5 => "e"}, skip)))
  io.print(Debug.inspect(Iter.find([1, 2, 3, 4, 5, 6], f: decide)))
  io.print(Debug.inspect([1, 2, 3, 4, 5] |> Iter.map(skip) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.map([1, 2, 3, 4, 5], &skip(&1)) |> Iter.to_list()))
}
`, "[10, 30]\n[1, 3, 5]\n[1, 3]\n[4, 5, 6]\n[1, 1, 3, 3]\n[1, 2, 4, 8, 16]\neach 1\neach 3\nSome(1)\nTrue\nTrue\n%{\"a\" => 10, \"c\" => 30}\n%{10 => \"a\", 30 => \"c\"}\nSome(1)\n[10, 30]\n[10, 30]\n")
}

// A lambda whose whole body forwards its parameters to the function, for
// every iteration function, the seeded ones and Iter.loop included: the
// lambda answers what the function answers, its signals included.
func TestIRSignalCall_AForwardingLambda(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

fn skip(x: Int) -> Int {
  if x == 2 { continue }
  if x == 4 { break }
  x * 10
}

fn decide(x: Int) -> Bool {
  if x == 2 { continue }
  if x == 5 { break True }
  x % 2 == 1
}

fn add(acc: Int, x: Int) -> Int {
  if x == 2 { continue }
  if x == 4 { break acc * 100 }
  acc + x
}

fn emit(s: Int, x: Int) -> #(Int, Int) {
  if x == 2 { continue }
  if x == 4 { break }
  #(x * 10, s + x)
}

fn tick(n: Int) -> Int {
  if n == 5 { break n * 10 }
  n + 1
}

fn halt(n: Int) -> Int {
  if n == 3 { break }
  n + 1
}

fn main() {
  io.print(Debug.inspect(Iter.map([1, 2, 3, 4, 5], fn x -> skip(x)) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.filter([1, 2, 3, 4, 5, 6, 7], fn x -> decide(x)) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.take_while([1, 2, 3, 4, 5, 6, 7], fn x -> decide(x)) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.drop_while([1, 2, 3, 4, 5, 6], fn x -> decide(x)) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.iterate(1, fn n -> tick(n)) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.find([1, 2, 3, 4, 5, 6], fn x -> decide(x))))
  io.print(Debug.inspect(Iter.any?([2, 4, 6, 5, 7], fn x -> decide(x))))
  io.print(Debug.inspect(Iter.all?([1, 2, 3, 5, 6], fn x -> decide(x))))
  io.print(Debug.inspect(Map.map_values(%{"a" => 1, "b" => 2, "c" => 3, "d" => 4}, fn v -> skip(v))))
  io.print(Debug.inspect(Iter.reduce([1, 2, 3, 4, 5], fn acc = 0, x -> add(acc, x))))
  io.print(Debug.inspect(Iter.reduce([1, 2, 3], fn acc = 0, x -> add(acc, x))))
  io.print(Debug.inspect(Iter.scan([1, 2, 3, 4, 5], fn s = 0, x -> add(s, x)) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.map_reduce([1, 2, 3, 4, 5], fn s = 0, x -> emit(s, x))))
  io.print(Debug.inspect(Iter.loop(fn n = 0 -> tick(n))))
  io.print(Debug.inspect(Iter.loop(fn n = 0 -> halt(n))))
  io.print(Debug.inspect(Iter.find([1, 2, 3, 4, 5, 6], f: fn x -> decide(x))))
}
`, "[10, 30]\n[1, 3, 5]\n[1, 3]\n[4, 5, 6]\n[1, 2, 3, 4, 50]\nSome(1)\nTrue\nTrue\n%{\"a\" => 10, \"c\" => 30}\n400\n4\n[1, 4, 400]\n#([10, 30], 4)\n50\n3\nSome(1)\n")
}

// A pattern-bound seed forwarded as the same pattern rebuilt, a tuple and a
// struct.
func TestIRSignalCall_RebuiltPatternSeed(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

struct Acc {
  total: Int
  items: List<Int>
}

fn keep(acc: #(Int, List<Int>), x: Int) -> #(Int, List<Int>) {
  if x == 2 { continue }
  #(acc.0 + x, acc.1 + [x])
}

fn add(acc: Acc, x: Int) -> Acc {
  if x == 2 { continue }
  if x == 4 { break }
  #Acc{total: acc.total + x, items: acc.items + [x]}
}

fn main() {
  a = Iter.reduce([1, 2, 3], fn #(n, xs) = #(0, []), x -> keep(#(n, xs), x))
  io.print(Debug.inspect(a))
  b = Iter.reduce([1, 2, 3, 4, 5], fn #Acc{total, items} = #Acc{total: 0, items: []}, x -> add(#Acc{total, items}, x))
  io.print(Debug.inspect(b))
}
`, "#(4, [1, 3])\n#Acc{total: 4, items: [1, 3]}\n")
}

// A `defer` in the function runs as it leaves, whatever it leaves with.
func TestIRSignalCall_DefersRunAsTheFunctionLeaves(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

fn inner(x: Int) -> Int {
  defer io.print("inner ${x}")
  if x == 2 { continue }
  if x == 3 { break x * 10 }
  x
}

fn main() {
  out = Iter.map([1, 2, 3, 4], fn x -> inner(x)) |> Iter.to_list()
  io.print(Debug.inspect(out))
}
`, "inner 1\ninner 2\ninner 3\n[1, 30]\n")
}

// A generic iter-sensitive function, as the callback and forwarded to.
func TestIRSignalCall_AGenericFunction(t *testing.T) {
	verifyLambdaProgram(t, `import std/io

fn head_or_skip<T>(xs: List<T>) -> T {
  case List.head(xs) {
    Some(x) -> x
    None -> continue
  }
}

fn main() {
  io.print(Debug.inspect(Iter.map([[1], [], [2]], head_or_skip) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.map([["a"], [], ["b"]], fn xs -> head_or_skip(xs)) |> Iter.to_list()))
}
`, "[1, 2]\n[\"a\", \"b\"]\n")
}

// Another file's iter-sensitive function: `pub`, passed qualified and by a
// selective import, and forwarded to.
func TestIRSignalCall_AnotherFilesFunction(t *testing.T) {
	verifyLambdaProgram(t, `import std/io
import lib
import lib.{keep, add}

fn main() {
  io.print(Debug.inspect(Iter.map([3, -1, 4, 500, 6], lib.keep) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.map([3, -1, 4, 500, 6], keep) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.map([3, -1, 4, 500, 6], fn n -> lib.keep(n)) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.map([3, -1, 4, 500, 6], fn n -> keep(n)) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.map([3, -1], &lib.keep(&1)) |> Iter.to_list()))
  io.print(Debug.inspect(Iter.reduce([1, -5, 2], fn acc = 0, n -> lib.add(acc, n))))
  io.print(Debug.inspect(Iter.reduce([1, -5, 2], fn acc = 0, n -> add(acc, n))))
  io.print(Debug.inspect(Iter.loop(fn n = 0 -> lib.step(n))))
}
`, "[6, 8, 500]\n[6, 8, 500]\n[6, 8, 500]\n[6, 8, 500]\n[6]\n3\n3\n300\n", map[string]string{"lib.nomi": `pub fn keep(n: Int) -> Int {
  if n < 0 { continue }
  if n > 100 { break n }
  n * 2
}

pub fn add(acc: Int, n: Int) -> Int {
  if n < 0 { continue }
  acc + n
}

pub fn step(n: Int) -> Int {
  if n >= 3 { break n * 100 }
  n + 1
}
`})
}
