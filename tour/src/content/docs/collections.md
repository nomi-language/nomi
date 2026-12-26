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

Brackets hold a list, a vector or a set. `[1, 2]` is a vector where a vector
is expected and a set where a set is expected. Where nothing expects a
collection, it is a list. To make a vector or a set there, name it:
`Vector[1, 2]`, `Set[1, 2]`. Braces hold a map, `{"a" => 1}`. Parentheses
with a comma inside hold a tuple, `(1, "a")`, a fixed group of values that
[Tuples](/structs-enums-distinct/#tuples) covers.

A function that works on a collection takes it as its first argument. That is
what lets you chain calls with pipes.

## Iter

Every collection is an [`Iter`](/reference/iter/#interface-iter): something you
can walk through one value at a time. So is a range of whole numbers or codepoints.
`String.graphemes(text)` gives an `Iter` of a `String`'s characters.

The general operations live on `Iter` and work on all of them: `Iter.map`,
`Iter.filter`, `Iter.take`, `Iter.reduce`, `Iter.sum`, `Iter.count`,
`Iter.min`, `Iter.max`, `Iter.mean` and more. Each collection type keeps
only the operations specific to it, such as `Map.get` or `List.first`.
`Iter.min`, `Iter.max` and `Iter.mean` return `None` for an empty source,
and the mean of Ints is a Float: `Iter.mean([1, 2])` is `Some(1.5)`.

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
starts when a final call asks for values. Here that is `Iter.to_list`. Others
are `Iter.to_vector`, `Iter.to_set`, `Iter.to_map`, `String.join`,
`Iter.reduce`, `Iter.sum`, `Iter.count` and `Iter.each`.

Each value goes through every step before the next value starts. The work stops
as soon as the final call has what it needs. `Iter.take(2)` has its two values
once 25 arrives, so nothing after 5 is squared.

Without the `Iter.take(2)`, the program would never finish, so Nomi doesn't
compile it. The compiler can see that `Range.naturals()` never ends, that
`Iter.map` and `Iter.filter` don't change that, and that `Iter.to_list`
needs every value:

```console
error: `Iter.to_list` of an infinite iterator (`Range.naturals`) never finishes; limit it with `Iter.take` or `Iter.take_while`
```

Sometimes the compiler can't see where the values come from, for example
when an endless iterator is passed in as a parameter. Then the program stops
with a similar message at the `Iter.to_list` line, before it squares
anything, instead of running until it runs out of memory. An iterator says
that it never ends through
[`Iter.infinite?`](/reference/iter/#iterinfinite-q).

## Lists

```nomi-run
fn main()
    xs = [1, 2, 3, 4, 5]

    xs
    |> Iter.filter(fn n -> n > 2)
    |> Iter.map(fn n -> n * n)
    |> Iter.sum()
    |> dbg
end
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
has the functions specific to lists, such as `concat`, `first` and `tail`.

To transform a list, use the `Iter` functions, as above. When you want a list
back at the end, finish with [`Iter.to_list()`](/reference/iter/#iterto_list).

`[x, ..xs]` is a new list with `x` in front of `xs`. [Spreads](#spreads) covers
this.

A function that needs at least one element takes a
[`NonEmptyList`](/validated-types-and-subtypes/#generic-subtypes), whose
`NonEmptyList.first` and `NonEmptyList.max` return the element rather than an
`Option`; `NonEmptyVector`, `NonEmptyMap` and `NonEmptySet` do the same for
the other collections. `Vector.push`, `Set.insert` and `Map.put` return
these types, since the result holds what they were given, and
`String.split` returns a `NonEmptyList`. `List.first` on a NonEmptyList is
still an `Option`, and the editor hints `NonEmptyList.first` there.

## Vectors

```nomi-run
fn main()
    names = Vector.push(Vector["Ada", "Grace"], "Katherine")

    dbg names
    dbg Vector.length(names)
    dbg Vector.get(names, 1)
    dbg Vector.get(names, 5)
    dbg must Vector.get(names, 1)
    dbg names + ["Dorothy"]
end
```
<!-- expect
dbg line 4: names = Vector["Ada", "Grace", "Katherine"]
dbg line 5: Vector.length(names) = 3
dbg line 6: Vector.get(names, 1) = Some("Grace")
dbg line 7: Vector.get(names, 5) = None
dbg line 8: must Vector.get(names, 1) = "Grace"
dbg line 9: names + ["Dorothy"] = Vector["Ada", "Grace", "Katherine", "Dorothy"]
-->

You write a vector as `[a, b, c]` wherever one is expected: beside another
vector, as in `names + ["Dorothy"]`, or for a binding, parameter or field of
type `Vector<String>`. Where nothing expects one, `Vector[a, b, c]` names it.
[`Iter.to_vector`](/reference/iter/#iterto_vector) builds one from any `Iter`.

A vector is a sequence you can read by position. Use a vector when you look
items up by index or add them at the end. Use a list when you add items at the
front.

Indexes start at 0.
[`Vector.get`](/reference/vectors/#vectorget) returns an
[`Option`](/reference/option/): `Some(item)` when the index is inside the
vector, `None` when it is not. Use it when the index comes from data.
`must Vector.get(names, 1)`, with
[`must`](/pattern-matching/#calls-that-cannot-fail) in front, returns the item
itself and stops the program when the index is outside, so use it when your
code guarantees the index.
[`Vector.set`](/reference/vectors/#vectorset) replaces the item at an index and
returns an `Option` the same way, so `must Vector.set(names, 1, "Bo")` is the new
vector when your code guarantees the index.

`xs + ys` joins two lists, or two vectors, as do
[`List.concat`](/reference/lists/#listconcat) and
[`Vector.concat`](/reference/vectors/#vectorconcat).
[`Vector.slice`](/reference/vectors/#vectorslice) takes a run of items and
[`Vector.pop`](/reference/vectors/#vectorpop) the last one, without copying.
A `case` can take a vector apart from either end, as [Pattern Matching](/pattern-matching/#lists-vectors-and-sets) shows.

## Maps

```nomi-run
fn main()
    config = {"host" => "localhost", "port" => "8080"}

    dbg Map.size(config)
    dbg Map.get(config, "host")
    dbg Map.get(config, "user")
end
```
<!-- expect
dbg line 4: Map.size(config) = 2
dbg line 5: Map.get(config, "host") = Some("localhost")
dbg line 6: Map.get(config, "user") = None
-->

You write a map as `{"key" => value, ...}`, and the empty map as `{}`.

[`Map.get`](/reference/maps/#mapget) also returns an `Option`: `Some(value)`
when the key is there and `None` when it is not.
[Pattern Matching](/pattern-matching/) shows how to get the value out.

`a + b` merges two maps. When both have the same key, the value from `b` wins.
[`Map.merge`](/reference/maps/#mapmerge) does the same thing by name. To add or
replace a few entries, use a spread, shown [below](#spreads).

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A key can be any value with equality, at any depth: a tuple, a list, a
  struct, a distinct value. Keys match by `==`.
- A function, an `Iter` and a handle to running state (a `Task`, an
  `Actor`) have no equality, so they can't be keys or set elements:
  `` `Iter<Int>` cannot be a Map key: an Iter has no equality or hashing ``.
- Map keys in a literal are expressions: `{key => 1}` reads the binding
  `key`. A string key is quoted.
- A key of a type with its own `impl Equatable` matches through it. Write a
  matching `impl Hashable` too, or all its keys share one bucket.

Spec: [Hashing and keys](/spec/type-relations/#hashing-and-keys),
[Literal forms](/spec/literals/#literal-forms).

</div>

## Sets

```nomi-run
fn main()
    s = Set[1, 2, 3]

    dbg Set.size(s)
    dbg 2 in s
    dbg not 9 in s
    dbg s + [4, 5]
    dbg s - [1]
end
```
<!-- expect
dbg line 4: Set.size(s) = 3
dbg line 5: 2 in s = True
dbg line 6: not 9 in s = True
dbg line 7: s + [4, 5] = Set[1, 2, 3, 4, 5]
dbg line 8: s - [1] = Set[2, 3]
-->

You write a set as `[a, b, c]` wherever one is expected, as beside `s`
above or for a binding, parameter or field of type `Set<Int>`, and as
`Set[a, b, c]` where nothing expects one, as for `s`. A set holds each value
once: [`Iter.to_set`](/reference/iter/#iterto_set) builds one from any `Iter`,
so `Iter.to_set([1, 2, 3, 2, 1])` has three values. It keeps them in the order
each one first appeared.

`x in c` tests whether a collection holds a value, for a list, vector, set,
range, string and map alike (a map holds its keys): it is
`Contains.contains?(c, x)` written as an operator.

If you write the same value twice in a set literal, as in `Set[1, 2, 1]`, the
compiler reports an error. It does the same for a key written twice in a map
literal.

An empty set takes its element type from where it is used. On a binding with no
other use to go by, write the type: `empty: Set<Int> = []`.

`a + b` is every value in either set, and `a - b` is the values of `a` that are
not in `b`. [`Set.union`](/reference/sets/#setunion) and
[`Set.difference`](/reference/sets/#setdifference) do the same by name. To add
or remove one value, use [`Set.insert`](/reference/sets/#setinsert) and
[`Set.remove`](/reference/sets/#setremove).

A `case` can ask whether a set holds certain values, as
[Pattern Matching](/pattern-matching/#lists-vectors-and-sets) shows.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The duplicate check covers constants only: literals, `True` and `False`,
  variants without a payload and tuples of those. `255` and `0xFF` are the
  same key, and so are `0.0` and `-0.0`.
- Keys equal only at run time are allowed. The later value wins and the key
  keeps the earlier position: with `x = 1` and `y = 1`,
  `{x => "a", 2 => "c", y => "b"}` is `{1 => "b", 2 => "c"}`.
- `[1, 2]` is a list wherever nothing expects a vector or a set.
  A list literal and a map literal have no name in front, so `List[1, 2]`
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
    s = Set["red"]
    m = {"host" => "localhost", "port" => "8080"}

    dbg ["Ada", ..xs]
    dbg [..v, "Cy"]
    dbg ["Ada", ..v]
    dbg [..s, "blue"]
    dbg {..m, "port" => "9090", "user" => "ada"}
end
```
<!-- expect
dbg line 7: ["Ada", ..xs] = ["Ada", "Bo"]
dbg line 8: [..v, "Cy"] = Vector["Bo", "Cy"]
dbg line 9: ["Ada", ..v] = Vector["Ada", "Bo"]
dbg line 10: [..s, "blue"] = Set["red", "blue"]
dbg line 11: {..m, "port" => "9090", "user" => "ada"} = {"host" => "localhost", "port" => "9090", "user" => "ada"}
-->

Where nothing expects a collection, a literal with a spread is the
collection its spread is, so `[..v, "Cy"]` is a vector and `[..s, "blue"]`
a set. A spread can go anywhere in the literal, and a literal can have several:
`[..xs, "Cy", ..ys]`. In a map a later key wins, so `{..m, "port" => "9090"}`
replaces `m`'s port, and `{"port" => "9090", ..m}` keeps it. In a list,
vector or set, a spread can be any `Iter`, such as `[0, ..xs |> Iter.map(f)]`.

In a map you are updating, a `..` with nothing after it keeps the value
already under that key:

```nomi-run
fn main()
    scores = {"ada" => [3, 1]}
    dbg {..scores, "ada" => [5, ..], "bob" => [1, ..]}
    dbg {..scores, "ada" => Iter.sort(old)}
end
```
<!-- expect
dbg line 3: {..scores, "ada" => [5, ..], "bob" => [1, ..]} = {"ada" => [5, 3, 1], "bob" => [1]}
dbg line 4: {..scores, "ada" => Iter.sort(old)} = {"ada" => [1, 3]}
-->

`"ada" => [5, ..]` puts 5 in front of Ada's scores. Without the `..`, the new
list would replace the old one. For a key that is not there yet, `..` starts
from an empty collection, so `"bob"` gets only `[1]`. To use the whole value
under the key, write `old`: the second line sorts Ada's scores. A struct field
updates the same way
([Updating a struct](/structs-enums-distinct/#updating-a-struct)).

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A list, vector or set spread can be any `Iter` of the elements. An `Option`
  is not one: `[1, ..Option.to_list(m)]` adds its value, or nothing for `None`.
- A map spread must be a map of the literal's type. A later key replaces an
  earlier one's value and keeps its position.
- A literal holding one spread of its own type and nothing else is an
  error: `[..s]` asks you to write `s`.
- A struct literal takes one spread, and it comes first. That is a struct
  update.
- Under a map key, `..` and `old` need a collection value, since a key that
  is missing has to start from something. For a number, as in a counter, use
  [`Map.update`](/reference/maps/).
- A [distinct type](/structs-enums-distinct/#distinct-types) over a
  collection writes its name before its literal, and that form takes no
  spread: with `type Kvs Map<String, Int> end`, `Kvs{..base, "a" => 1}` is an
  error, since the base already carries the type.

Spec: [Spreads](/spec/literals/#spreads).

</div>

## Ranges

`1..5` is a range that leaves out its end: 1, 2, 3 and 4. `1..=5` includes its
end. The type of the start and end decides the type of the range: `1..5` is a
`Range<Int>`, `"a".."m"` is a `Range<String>` and `0.0..=1.0` is a
`Range<Float>`.

Any range can tell you whether a value falls inside it. Some ranges can also be
walked through one value at a time, like a list. A range of whole numbers can,
because each number has a next one:

```nomi-run
fn main()
    dbg Iter.to_list(1..5)
    dbg Iter.to_list(1..=5)
end
```
<!-- expect
dbg line 2: Iter.to_list(1..5) = [1, 2, 3, 4]
dbg line 3: Iter.to_list(1..=5) = [1, 2, 3, 4, 5]
-->

So does a range of [`Codepoint`](/reference/code_points/) values, written
with [codepoint literals](/scalars-and-strings/#text-model) such as `'a'`:

```nomi-run
fn main()
    'a'..='d'
    |> Iter.map(Codepoint.to_string)
    |> Iter.to_list()
    |> dbg
end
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
fn main()
    dbg Range.contains?("a".."m", "h")
    dbg Range.contains?(0.0..=1.0, 1.0)
end
```
<!-- expect
dbg line 2: Range.contains?("a".."m", "h") = True
dbg line 3: Range.contains?(0.0..=1.0, 1.0) = True
-->

[`Range.step_by`](/reference/ranges/#rangestep_by) walks through a range in
steps of the size you give. It works on a range of any
[`Steppable`](/reference/steppable/) type. Below, that type is `Decimal`.
Like `Iter.map`, `Range.step_by` is lazy:

```nomi-run
fn main()
    1.0d..=1.3d
    |> Range.step_by(0.1d)
    |> Iter.to_list()
    |> dbg
end
```
<!-- expect
dbg line 5:
  1.0d..=1.3d
  |> Range.step_by(0.1d)
  |> Iter.to_list()
  = [1.0d, 1.1d, 1.2d, 1.3d]
-->

A range whose end is below its start, such as `5..=1`, is empty. To count
down, step by a negative amount: `Range.step_by(5..=1, -1)` gives 5, 4, 3,
2 and 1.

A function that needs a range with something in it takes a subtype of
`Range`: `Int.clamp(n, 0..=10)` takes a `ClosedRange` and
`Generator.int(1..=6)` a `BoundedRange`, so `Int.clamp(n, 10..=0)` is an
error when the program is compiled. A range computed when it runs goes
through `ClosedRange.option_from` or `BoundedRange.option_from`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- Both bounds are required: `..5` and `5..` are not ranges, since `..`
  alone is a spread. An endless range comes from `Range.from(n)` or
  `Range.naturals()`.
- `..` binds looser than arithmetic and tighter than comparison:
  `1 + 2..5 + 1` is `3..6`.
- `x in r` tests membership for any range, including one you can't walk
  through: `"h" in "a".."m"`.
- Both bounds have one `Comparable` type. `1..2.0` is a type error.

Spec: [Range literals](/spec/literals/#range-literals).

</div>

## See it in action

<div class="tour-examples">
<a href="/examples/matching-brackets/"><span class="tour-example-name">Matching Brackets</span><span class="tour-example-what">Check every bracket closes in order.</span></a>
<a href="/examples/isogram/"><span class="tour-example-name">Isogram</span><span class="tour-example-what">Find a word that repeats no letter.</span></a>
<a href="/examples/binary-search/"><span class="tour-example-name">Binary Search</span><span class="tour-example-what">Find a value by halving its range.</span></a>
</div>

<a class="tour-examples-all" href="/examples/?chapter=collections">Every example that uses Collections</a>

The next chapter, [Iteration & Loops](/iteration-and-loops/), covers
[`Iter.loop`](/reference/iter/#iterloop) for loops that carry state. It also
covers what `break`, `continue` and `return` do inside the functions you pass
to `Iter.map` and the others.
