---
title: Collections
description: Lists, vectors, maps, sets and ranges. Collections never change; each operation gives you a new one.
---

Nomi has four collection types: [`List<T>`](/reference/lists/#type-list),
[`Vector<T>`](/reference/vectors/#type-vector), [`Map<K, V>`](/reference/maps/#type-map)
and [`Set<T>`](/reference/sets/#struct-set). It also has
[`Range<T>`](/reference/ranges/#struct-range), the values between a start and an
end.

A collection never changes. An operation that adds, removes or replaces
something gives you a new collection, and the original stays as it was.
Collections that work this way are called persistent.

A collection literal names its type: `Vector[1, 2]`, `Set[1, 2]` and
`Map{"a" => 1}`. A list, the commonest, is written without a name, `[1, 2]`.
A literal with no type name of its own is marked with `#`: a tuple `#(1, "a")`
and a struct `#{x: 1}` ([Structs, Enums and Distinct
Types](/structs-enums-distinct/)).

Every stdlib function takes the collection it works on as its first argument.
That is what lets you chain calls with pipes.

## Iter

Every collection is an [`Iter`](/reference/iter/#interface-iter): something you
can walk through one value at a time. So is a range of whole numbers or
codepoints, and so is a `String`, which gives one character at a time.

The general operations live on `Iter` and work on all of them: `Iter.map`,
`Iter.filter`, `Iter.take`, `Iter.reduce`, `Iter.sum`, `Iter.count`,
`Iter.min`, `Iter.max` and more. Each collection type keeps only the operations specific to
it, such as `Map.get` or `List.head`.

```nomi-run
import std/io

fn main() {
    result =
        Range.naturals()
        |> Iter.map(fn n -> {
            io.print("squaring ${n}")
            n * n
        })
        |> Iter.filter(fn sq -> sq > 10)
        |> Iter.take(2)
        |> Iter.to_list()

    dbg result
}

```
<!-- expect
squaring 0
squaring 1
squaring 2
squaring 3
squaring 4
squaring 5
dbg line 14: result = [16, 25]
-->

`Range.naturals()` counts 0, 1, 2 and on without end. The program still
finishes, and it squares only 0 through 5.

That is because `Iter.map`, `Iter.filter` and `Iter.take` are lazy. Each one
describes a step but runs nothing, and no list is built between steps. The work
starts when a final call asks for values. Here that is `Iter.to_list`. Others
are `Iter.to_vector`, `Iter.to_set`, `Iter.to_map`, `String.join`,
`Iter.reduce`, `Iter.sum`, `Iter.count` and `Iter.each`.

Each value goes through every step before the next value starts. The work stops
as soon as the final call has what it needs. `Iter.take(2)` has its two values
once 25 arrives, so nothing after 5 is squared.

## Lists

```nomi-run
fn main() {
    xs = [1, 2, 3, 4, 5]

    xs
    |> Iter.filter(fn n -> n > 2)
    |> Iter.map(fn n -> n * n)
    |> Iter.sum()
    |> dbg
}

```
<!-- expect
dbg line 8:
  xs
  |> Iter.filter(fn n -> n > 2)
  |> Iter.map(fn n -> n * n)
  |> Iter.sum()
  = 50
-->

You write a list as `[a, b, c]`. The [`List`](/reference/lists/#type-list) type
has the functions specific to lists, such as `concat`, `head` and `tail`.

To transform a list, use the `Iter` functions, as above. When you want a list
back at the end, finish with [`Iter.to_list()`](/reference/iter/#iterto_list).

`[x, ..xs]` is a new list with `x` in front of `xs`. [Spreads](#spreads) covers
this.

## Vectors

```nomi-run
fn main() {
    names =
        Vector["Ada", "Grace"]
        |> Vector.push("Katherine")

    dbg names
    dbg Vector.length(names)
    dbg Vector.get(names, 1)
    dbg Vector.get(names, 5)
    dbg Vector.at(names, 1)
    dbg names + Vector["Dorothy"]
    Unit
}

```
<!-- expect
dbg line 6: names = Vector["Ada", "Grace", "Katherine"]
dbg line 7: Vector.length(names) = 3
dbg line 8: Vector.get(names, 1) = Some("Grace")
dbg line 9: Vector.get(names, 5) = None
dbg line 10: Vector.at(names, 1) = "Grace"
dbg line 11: names + Vector["Dorothy"] = Vector["Ada", "Grace", "Katherine", "Dorothy"]
-->

You write a vector as `Vector[a, b, c]`.
[`Iter.to_vector`](/reference/iter/#iterto_vector) builds one from any `Iter`.

A vector is a sequence you can read by position. Use a vector when you look
items up by index or add them at the end. Use a list when you add items at the
front or take it apart with patterns.

Indexes start at 0.
[`Vector.get`](/reference/vectors/#vectorget) answers `None` when the index is
outside the vector, so use it when the index comes from data.
[`Vector.at`](/reference/vectors/#vectorat) returns the item itself and stops
the program when the index is outside, so use it when your code guarantees the
index. [`Vector.set`](/reference/vectors/#vectorset) replaces the item at an
index and stops the program the same way.

`xs + ys` joins two lists, or two vectors.
[`List.concat`](/reference/lists/#listconcat) and
[`Vector.concat`](/reference/vectors/#vectorconcat) do the same thing by name.

## Maps

```nomi-run
fn main() {
    config = Map{"host" => "localhost", "port" => "8080"}

    dbg Map.size(config)
    dbg Map.get(config, "host")
    dbg Map.get(config, "user")
}

```
<!-- expect
dbg line 4: Map.size(config) = 2
dbg line 5: Map.get(config, "host") = Some("localhost")
dbg line 6: Map.get(config, "user") = None
-->

You write a map as `Map{"key" => value, ...}`, and the empty map as `Map{}`.

[`Map.get`](/reference/maps/#mapget) returns a [`Maybe<V>`](/reference/maybe/).
That is `Some(value)` when the key is there and `None` when it is not.
[Pattern Matching](/pattern-matching/) shows how to get the value out.

`a + b` merges two maps. When both have the same key, the value from `b` wins.
[`Map.merge`](/reference/maps/#mapmerge) does the same thing by name. To add or
replace a few entries, use a spread, shown [below](#spreads).

## Sets

```nomi-run
fn main() {
    s = Iter.to_set([1, 2, 3, 2, 1])

    dbg Set.size(s)
    dbg Set.contains?(s, 2)
    dbg Set.contains?(s, 9)
    dbg s + Set[4, 5]
    dbg s - Set[1]
}

```
<!-- expect
dbg line 4: Set.size(s) = 3
dbg line 5: Set.contains?(s, 2) = True
dbg line 6: Set.contains?(s, 9) = False
dbg line 7: s + Set[4, 5] = Set[1, 2, 3, 4, 5]
dbg line 8: s - Set[1] = Set[2, 3]
-->

You write a set as `Set[a, b, c]`. A set holds each value once, so the set built
from `[1, 2, 3, 2, 1]` has three values. It keeps them in the order each one
first appeared.

If you write the same value twice in a set literal, as in `Set[1, 2, 1]`, the
compiler reports an error. It does the same for a key written twice in a map
literal.

An empty set takes its element type from where it is used. On a binding with no
other use to go by, write the type: `empty: Set<Int> = Set[]`.

`a + b` is every value in either set, and `a - b` is the values of `a` that are
not in `b`. [`Set.union`](/reference/sets/#setunion) and
[`Set.difference`](/reference/sets/#setdifference) do the same by name. To add
or remove one value, use [`Set.insert`](/reference/sets/#setinsert) and
[`Set.remove`](/reference/sets/#setremove).

## Spreads

A spread, written `..`, builds a new collection from an existing one:

```nomi-run
fn main() {
    xs = ["Bo"]
    v = Vector["Bo"]
    s = Set["red"]
    m = Map{"host" => "localhost", "port" => "8080"}

    dbg ["Ada", ..xs]
    dbg Vector[..v, "Cy"]
    dbg Vector["Ada", ..v]
    dbg Set[..s, "blue"]
    dbg Map{..m, "port" => "9090", "user" => "ada"}
}

```
<!-- expect
dbg line 7: ["Ada", ..xs] = ["Ada", "Bo"]
dbg line 8: Vector[..v, "Cy"] = Vector["Bo", "Cy"]
dbg line 9: Vector["Ada", ..v] = Vector["Ada", "Bo"]
dbg line 10: Set[..s, "blue"] = Set["red", "blue"]
dbg line 11: Map{..m, "port" => "9090", "user" => "ada"} = Map{"host" => "localhost", "port" => "9090", "user" => "ada"}
-->

Where the spread goes depends on the collection:

- In a list it goes last, so you add items at the front.
- In a vector it can go first or last.
- In a set or a map it goes first. `Set[..s, x]` is `s` with `x` added.
  `Map{..m, k => v}` is `m` with the entry `k => v` added or replaced.

A spread also works inside a struct or a map that you are updating. There, a
`..` with nothing after it means the value that is already there:

```nomi-run
struct Team {
    members: List<String>
    roster: Vector<String>
    tags: Set<String>
}

fn main() {
    team = Team{members: ["Bo"], roster: Vector["Bo"], tags: Set["red"]}
    dbg #{..team, members: ["Ada", ..], roster: Vector[.., "Cy"], tags: Set[.., "blue"]}

    teams = Map{"hawks" => Map{"name" => "Hawks"}}
    scores = Map{"ada" => [3]}
    dbg Map{..teams, "hawks" => Map{.., "city" => "Atlanta"}, "kites" => Map{.., "city" => "Leeds"}}
    dbg Map{..scores, "ada" => [5, ..], "bob" => [1, ..]}
}

```
<!-- expect
dbg line 9: #{..team, members: ["Ada", ..], roster: Vector[.., "Cy"], tags: Set[.., "blue"]} = Team{members: ["Ada", "Bo"], roster: Vector["Bo", "Cy"], tags: Set["red", "blue"]}
dbg line 13: Map{..teams, "hawks" => Map{.., "city" => "Atlanta"}, "kites" => Map{.., "city" => "Leeds"}} = Map{"hawks" => Map{"name" => "Hawks", "city" => "Atlanta"}, "kites" => Map{"city" => "Leeds"}}
dbg line 14: Map{..scores, "ada" => [5, ..], "bob" => [1, ..]} = Map{"ada" => [5, 3], "bob" => [1]}
-->

`members: ["Ada", ..]` puts `"Ada"` in front of the members the team already
has. Without the `..`, the new list would replace the old one.

For a map key that is not there yet, `..` starts from an empty collection. That
is why `"kites"` and `"bob"` come out with only the new values.

## Ranges

`1..5` is a range that leaves out its end: 1, 2, 3 and 4. `1..=5` includes its
end. The type of the start and end decides the type of the range: `1..5` is a
`Range<Int>`, `"a".."m"` is a `Range<String>` and `0.0..=1.0` is a
`Range<Float>`.

Any range can tell you whether a value falls inside it. Some ranges can also be
walked through one value at a time, like a list. A range of whole numbers can,
because each number has a next one:

```nomi-run
fn main() {
    dbg Iter.to_list(1..5)
    dbg Iter.to_list(1..=5)

    // Unbounded ranges work too; bound them with Iter.take downstream.
    Range.naturals()
    |> Iter.take(3)
    |> Iter.to_list()
    |> dbg
}

```
<!-- expect
dbg line 2: Iter.to_list(1..5) = [1, 2, 3, 4]
dbg line 3: Iter.to_list(1..=5) = [1, 2, 3, 4, 5]
dbg line 9:
  Range.naturals()
  |> Iter.take(3)
  |> Iter.to_list()
  = [0, 1, 2]
-->

So does a range of [`Codepoint`](/reference/codepoints/) values. A codepoint is
the number of one character. An ASCII character in single quotes, such as
`'a'`, is a codepoint:

```nomi-run
fn main() {
    'a'..='d'
    |> Iter.map(Codepoint.to_string)
    |> Iter.to_list()
    |> dbg
}

```
<!-- expect
dbg line 5:
  'a'..='d'
  |> Iter.map(Codepoint.to_string)
  |> Iter.to_list()
  = ["a", "b", "c", "d"]
-->

A range of strings or floats cannot be walked through, because there is no
single next value. There is no obvious string that comes right after `"a"`.
You can still ask whether a value is inside it:

```nomi-run
fn main() {
    dbg Range.contains?("a".."m", "h")
    dbg Range.contains?(0.0..=1.0, 1.0)
}

```
<!-- expect
dbg line 2: Range.contains?("a".."m", "h") = True
dbg line 3: Range.contains?(0.0..=1.0, 1.0) = True
-->

[`Range.step_by`](/reference/ranges/#rangestep_by) walks through a range in
steps of the size you give. It works on a range of any
[`Steppable`](/reference/steppable/) type. Below, that type is `Decimal`,
written with a `d` suffix. Like `Iter.map`, `Range.step_by` is lazy:

```nomi-run
fn main() {
    1.0d..=1.3d
    |> Range.step_by(0.1d)
    |> Iter.to_list()
    |> dbg
}

```
<!-- expect
dbg line 5:
  1.0d..=1.3d
  |> Range.step_by(0.1d)
  |> Iter.to_list()
  = [1.0d, 1.1d, 1.2d, 1.3d]
-->

## Persistent immutability

```nomi-run
fn main() {
    m1 = Map{"a" => 1, "b" => 2}
    m2 = Map.put(m1, "c", 3)

    dbg Map.size(m1)
    dbg Map.size(m2)
}

```
<!-- expect
dbg line 5: Map.size(m1) = 2
dbg line 6: Map.size(m2) = 3
-->

`Map.put` returns a new map with the extra entry. `m1` still has its two
entries.

The next chapter, [Iteration & Loops](/iteration-and-loops/), covers
[`Iter.loop`](/reference/iter/#iterloop) for loops that carry state. It also
covers what `break`, `continue` and `return` do inside the functions you pass
to `Iter.map` and the others.
