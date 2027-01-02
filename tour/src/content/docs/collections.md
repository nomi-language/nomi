---
title: Collections
description: Lists, vectors, maps, sets and ranges, and the Iter functions that work on all of them.
---

Nomi has four collection types: [`List<T>`](/reference/lists/#type-list),
[`Vector<T>`](/reference/vectors/#type-vector), [`Map<K, V>`](/reference/maps/#type-map)
and [`Set<T>`](/reference/sets/#struct-set). It also has
[`Range<T>`](/reference/ranges/#struct-range), the values between a start and an
end.

A collection never changes. An operation that adds, removes or replaces
something gives you a new collection, and the original stays as it was.

## Lists

```nomi-run
fn main()
    prices = [5, 12, 30]

    prices
    |> Iter.filter(fn n -> n > 10)
    |> Iter.map(fn n -> n * 2)
    |> Iter.to_list()
    |> dbg

    dbg Iter.sum(prices)
    dbg List.first(prices)
    dbg ["tea", "rice"] + ["salt"]
end
```
<!-- expect
dbg line 8:
  prices
  |> Iter.filter(fn n -> n > 10)
  |> Iter.map(fn n -> n * 2)
  |> Iter.to_list()
  = [24, 60]
dbg line 10: Iter.sum(prices) = 47
dbg line 11: List.first(prices) = Some(5)
dbg line 12: ["tea", "rice"] + ["salt"] = ["tea", "rice", "salt"]
-->

You write a list as `[a, b, c]`. `xs + ys` joins two.

The functions that work on any collection belong to
[`Iter`](/reference/iter/#interface-iter): `Iter.map`, `Iter.filter`,
`Iter.take`, `Iter.sort`, `Iter.sum`, `Iter.count`, `Iter.max` and more. The
ones only a list has belong to [`List`](/reference/lists/#type-list), such as
`List.first`. It returns an `Option`, since a list may be empty.

`Iter.map` and `Iter.filter` don't build a list. To get one, end with
[`Iter.to_list`](/reference/iter/#iterto_list). [Iter](#iter) below says why.

### Combining items with `Iter.reduce`

[`Iter.reduce`](/reference/iter/#iterreduce) combines every item into one
value. It takes a value to start from and a function of two parameters, the
result so far and the next item. What the function returns is the next result:

```nomi-run
fn main()
    words = ["go", "north", "now"]
    dbg Iter.reduce(words, 0, fn total, word -> total + String.length(word))
end
```
<!-- expect
dbg line 3: Iter.reduce(words, 0, fn total, word -> total + String.length(word)) = 10
-->

The total starts at 0. It is 2 after `"go"`, 7 after `"north"` and 10 after
`"now"`. `Iter.sum` and `Iter.count` are ready-made reductions.

## Vectors

```nomi-run
fn main()
    names = Vector.push(Vector["Ada", "Grace"], "Katherine")

    dbg names
    dbg Vector.length(names)
    dbg Vector.get(names, 1)
    dbg Vector.get(names, 5)
    dbg must Vector.get(names, 1)
end
```
<!-- expect
dbg line 4: names = Vector["Ada", "Grace", "Katherine"]
dbg line 5: Vector.length(names) = 3
dbg line 6: Vector.get(names, 1) = Some("Grace")
dbg line 7: Vector.get(names, 5) = None
dbg line 8: must Vector.get(names, 1) = "Grace"
-->

A vector is a sequence you can read by position. Use a vector when you look
items up by index or add them at the end. Use a list when you add items at the
front.

Indexes start at 0. [`Vector.get`](/reference/vectors/#vectorget) returns
`Some(item)` when the index is inside the vector and `None` when it is not. When
your code guarantees the index, `must Vector.get(names, 1)` gives the item
itself. [`Vector.set`](/reference/vectors/#vectorset) replaces the item at an
index and returns an `Option` the same way.

## Maps

```nomi-run
fn main()
    config = {"host" => "localhost", "port" => "8080"}

    dbg Map.get(config, "host")
    dbg Map.get(config, "user")
    dbg Map.put(config, "user", "ada")
    dbg Map.remove(config, "port")
    dbg config + {"port" => "9090"}
end
```
<!-- expect
dbg line 4: Map.get(config, "host") = Some("localhost")
dbg line 5: Map.get(config, "user") = None
dbg line 6: Map.put(config, "user", "ada") = {"host" => "localhost", "port" => "8080", "user" => "ada"}
dbg line 7: Map.remove(config, "port") = {"host" => "localhost"}
dbg line 8: config + {"port" => "9090"} = {"host" => "localhost", "port" => "9090"}
-->

You write a map as `{"key" => value, ...}`, and the empty map as `{}`.
[`Map.get`](/reference/maps/#mapget) returns an `Option`. `a + b` merges two
maps, and where both have a key, the value from `b` wins.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A key can be any value with equality, at any depth: a tuple, a list, a
  struct. Keys match by `==`. A function, an `Iter` and a handle to running
  work have no equality, so they can't be keys or set elements.
- Map keys in a literal are expressions: `{key => 1}` reads the binding
  `key`. A string key is quoted.
- To change a value that depends on the old one, as in a counter, use
  [`Map.update`](/reference/maps/#mapupdate).

Spec: [Hashing and keys](/spec/type-relations/#hashing-and-keys),
[Literal forms](/spec/literals/#literal-forms).

</div>

## Sets

```nomi-run
fn main()
    s = Set[1, 2, 3]

    dbg 2 in s
    dbg not 9 in s
    dbg s + [4, 5]
    dbg s - [1]
    dbg Iter.to_set([1, 2, 3, 2, 1])
end
```
<!-- expect
dbg line 4: 2 in s = True
dbg line 5: not 9 in s = True
dbg line 6: s + [4, 5] = Set[1, 2, 3, 4, 5]
dbg line 7: s - [1] = Set[2, 3]
dbg line 8: Iter.to_set([1, 2, 3, 2, 1]) = Set[1, 2, 3]
-->

A set holds each value once, in the order each one first appeared. `a + b` is
every value in either set, and `a - b` is the values of `a` that are not in `b`.
To add or remove one value, use [`Set.insert`](/reference/sets/#setinsert) and
[`Set.remove`](/reference/sets/#setremove).

`x in c` tests whether a collection holds a value. It works for a list, vector,
set, range and string, and for a map's keys.

### What `[...]` builds

`[1, 2]` is the list, vector or set its place expects. In `s + [4, 5]` it is a
set, since `s` is one, and a binding, parameter or field of type `Vector<Int>`
makes it a vector. Where nothing expects a collection, it is a list, and you
name the other two: `Vector[1, 2]`, `Set[1, 2]`.

An empty one on a binding needs its type written: `seen: Set<Int> = []`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A value written twice in a set literal, as in `Set[1, 2, 1]`, or a key
  written twice in a map literal is an error. Keys equal only at run time are
  allowed: the later value wins, and the key keeps the earlier position.
- A list literal and a map literal have no name in front, so `List[1, 2]`
  and `Map{"a" => 1}` are errors.

Spec: [Repeated keys](/spec/literals/#repeated-keys),
[Literal forms](/spec/literals/#literal-forms).

</div>

## Spreads

A spread, written `..`, builds a new collection from an existing one:

```nomi-run
fn main()
    xs = ["Bo"]
    v = Vector["Bo"]
    m = {"host" => "localhost", "port" => "8080"}

    dbg ["Ada", ..xs]
    dbg [..v, "Cy"]
    dbg {..m, "port" => "9090", "user" => "ada"}
end
```
<!-- expect
dbg line 6: ["Ada", ..xs] = ["Ada", "Bo"]
dbg line 7: [..v, "Cy"] = Vector["Bo", "Cy"]
dbg line 8: {..m, "port" => "9090", "user" => "ada"} = {"host" => "localhost", "port" => "9090", "user" => "ada"}
-->

A spread can go anywhere in the literal, and a literal can have several:
`[..xs, "Cy", ..ys]`. Where nothing expects a collection, the literal is the
collection its spread is, so `[..v, "Cy"]` is a vector. In a map a later key
wins, so `{..m, "port" => "9090"}` replaces `m`'s port.

When you update a map whose values are collections, a `..` with nothing after it
is the collection already under that key:

```nomi-run
fn main()
    teams = {"red" => ["Ada", "Bo"]}
    dbg {..teams, "red" => [.., "Cy"], "blue" => [.., "Di"]}
end
```
<!-- expect
dbg line 3: {..teams, "red" => [.., "Cy"], "blue" => [.., "Di"]} = {"red" => ["Ada", "Bo", "Cy"], "blue" => ["Di"]}
-->

`"red"` keeps its two names and gains one. `"blue"` is not in the map yet, so its
`..` is empty.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A list, vector or set spread can be any `Iter` of the elements, such as
  `[0, ..xs |> Iter.map(f)]`. An `Option` is not one:
  `[1, ..Option.to_list(m)]` adds its value, or nothing for `None`.
- A map spread must be a map of the literal's type.
- A literal holding one spread of its own type and nothing else is an
  error: `[..xs]` asks you to write `xs`.
- To use the whole value under a key in its new value, write `old`:
  `{..teams, "red" => Iter.sort(old)}`. It works for collections only.

Spec: [Spreads](/spec/literals/#spreads).

</div>

## Ranges

`1..5` is a range that leaves out its end: 1, 2, 3 and 4. `1..=5` includes its
end. A range of whole numbers can be walked through like a list, and so can a
range of code points:

```nomi-run
fn main()
    dbg Iter.to_list(1..5)
    dbg Iter.to_list(1..=5)
    dbg Iter.to_list(Range.step_by(5..=1, -2))
    dbg 0.5 in 0.0..=1.0

    'a'..='d'
    |> Iter.map(Codepoint.to_string)
    |> String.join()
    |> dbg
end
```
<!-- expect
dbg line 2: Iter.to_list(1..5) = [1, 2, 3, 4]
dbg line 3: Iter.to_list(1..=5) = [1, 2, 3, 4, 5]
dbg line 4: Iter.to_list(Range.step_by(5..=1, -2)) = [5, 3, 1]
dbg line 5: 0.5 in 0.0..=1.0 = True
dbg line 10:
  'a'..='d'
  |> Iter.map(Codepoint.to_string)
  |> String.join()
  = "abcd"
-->

[`Range.step_by`](/reference/ranges/#rangestep_by) walks in steps of the size
you give, and a negative step counts down. Without one, a range whose end is
below its start, such as `5..=1`, is empty.

A range of strings or floats can't be walked through, because there is no single
next value after `"a"` or `0.5`. You can still ask whether a value is inside it
with `in`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- Both bounds are required and have one type: `..5` and `1..2.0` are errors.
- `..` binds looser than arithmetic and tighter than comparison:
  `1 + 2..5 + 1` is `3..6`.
- A function that needs a range with something in it takes a type for that:
  `Int.clamp(n, 0..=10)` takes a [`ClosedRange`](/reference/ranges/), so
  `Int.clamp(n, 10..=0)` doesn't compile.

Spec: [Range literals](/spec/literals/#range-literals).

</div>

## Iter

Every collection is an [`Iter`](/reference/iter/#interface-iter): something you
can walk through one value at a time. So is a range of whole numbers, and so is
what `Iter.map` returns.

```nomi-run
import std::io

fn main()
    result =
        Range.naturals()
        |> Iter.map(fn n ->
            io.print("squaring ${n}")
            n * n
        end)
        |> Iter.filter(fn n -> n > 10)
        |> Iter.take(2)
        |> Iter.to_list()

    dbg result
end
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
starts when a last call asks for values, here `Iter.to_list`. Others that do are
`Iter.to_vector`, `Iter.to_set`, `Iter.to_map`, `String.join`, `Iter.reduce`,
`Iter.sum`, `Iter.count` and `Iter.each`.

Each value goes through every step before the next value starts, and the work
stops as soon as the last call has what it needs. `Iter.take(2)` has its two
values once 25 arrives, so nothing after 5 is squared.

Without the `Iter.take(2)`, the program would never finish, so Nomi doesn't
compile it:

```console
error: `Iter.to_list` of an infinite iterator (`Range.naturals`) never finishes; limit it with `Iter.take` or `Iter.take_while`
```

When the compiler can't see where the values come from, as for a parameter, the
program stops at the `Iter.to_list` line with a similar message.

## See it in action

<div class="tour-examples">
<a href="/examples/matching-brackets/"><span class="tour-example-name">Matching Brackets</span><span class="tour-example-what">Check every bracket closes in order.</span></a>
<a href="/examples/isogram/"><span class="tour-example-name">Isogram</span><span class="tour-example-what">Find a word that repeats no letter.</span></a>
<a href="/examples/binary-search/"><span class="tour-example-name">Binary Search</span><span class="tour-example-what">Find a value by halving its range.</span></a>
</div>

<a class="tour-examples-all" href="/examples/?chapter=collections">Every example that uses Collections</a>

[Iteration & Loops](/iteration-and-loops/) is next. It covers loops that carry a
value, and how to stop one early.
