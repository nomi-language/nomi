---
title: Structs, Enums, Distinct Types
description: Structs, tuples, wrapper types, tag types and enums, the ways to declare your own data.
---

This chapter covers the ways to declare your own data:

- A `struct` is a record with named fields.
- A tuple groups a few values by position.
- A `type` wraps an existing type under a new name (`type Id Int end`), or declares
  a tag with no data at all (`type Expired end`).
- An `enum` is a value that is one of several variants.

## Structs

```nomi-run
struct User
    name: String
    age:  Int = 0
end

fn main()
    alice = User{name: "Alice", age: 30}
    dbg alice.name

    // The default lets the caller omit `age`.
    dbg User{name: "Bob"}

    // `name:` alone is short for `name: name`.
    name = "Carol"
    dbg User{name:, age: 28}
end
```
<!-- expect
dbg line 8: alice.name = "Alice"
dbg line 11: User{name: "Bob"} = User{name: "Bob", age: 0}
dbg line 15: User{name:, age: 28} = User{name: "Carol", age: 28}
-->

In the declaration, each field goes on its own line with no commas. You build a
struct with `TypeName{field: value, ...}`, where you do use commas, and read a
field with `.field`. A field can have a default value, like `age: Int = 0`, and
then you can leave it out when you build the struct.

Where the code around a literal already says which struct it needs, you can leave
the type name out and write `{...}`. A type annotation says it, and so does a
parameter, a field or a return type:

```nomi-run
struct Address
    street: String
    city:   String
end

struct Person
    name:    String
    address: Address
end

fn main()
    // The annotation names Person, and Person's field names Address.
    ada: Person = {name: "Ada", address: {street: "1 Main", city: "Bath"}}
    dbg ada
end
```
<!-- expect
dbg line 14: ada = Person{name: "Ada", address: Address{street: "1 Main", city: "Bath"}}
-->

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A field that may be absent has type `Option<T>`. A default only spares
  the caller from writing a value: `nickname: Option<String> = None` is both.
- A field can leave its type off when the default says it: `age = 0` is an
  `Int` field.
- A default runs once for each construction that leaves its field out.
- Each field is named once: `User{name: "Al", name: "Bo"}` is an error.
- A struct also has a call form taking an anonymous struct:
  `User({name: "Ada"})`, which a pipe can feed.
- `{...}` stays anonymous where an interface or a type parameter is
  expected, since neither names one struct.

Spec: [Structs](/spec/types/#structs),
[Construction](/spec/types/#construction),
[Target-typed construction](/spec/types/#target-typed-construction).

</div>

## Anonymous structs

```nomi-run
fn main()
    point = {x: 10, y: 20}
    dbg point
    dbg point.x + point.y
end
```
<!-- expect
dbg line 3: point = {x: 10, y: 20}
dbg line 4: point.x + point.y = 30
-->

Where nothing says which struct is needed, `{...}` is an anonymous struct, a
record with no declared type. Its type is its fields, written the way the value
is: here `{x: Int, y: Int}`.

## Updating a struct

A value never changes. To change a field, you build a new value from the old
one. `{..base, field: value}` copies `base` and replaces the fields you write
after it:

```nomi-run
struct Address
    street: String
    city:   String
end

struct Person
    name:    String
    visits:  Int
    address: Address
end

fn main()
    ada = Person{name: "Ada", visits: 3, address: {street: "1 Main", city: "Bath"}}

    dbg {..ada, name: "Ada L."}
    dbg {..ada, visits: old + 1}
    dbg {..ada, address: {.., city: "York"}}
end
```
<!-- expect
dbg line 15: {..ada, name: "Ada L."} = Person{name: "Ada L.", visits: 3, address: Address{street: "1 Main", city: "Bath"}}
dbg line 16: {..ada, visits: old + 1} = Person{name: "Ada", visits: 4, address: Address{street: "1 Main", city: "Bath"}}
dbg line 17: {..ada, address: {.., city: "York"}} = Person{name: "Ada", visits: 3, address: Address{street: "1 Main", city: "York"}}
-->

The result has the same type as `base`, so you don't write the type's name.

In a field's new value, `old` is the value the field already holds. To change a
field of a nested struct, write a bare `..` inside the field's own braces: the
last line changes the city and keeps the street. Without the `..`, the new
`Address` would be missing its street, which is an error.

[`Struct.update`](/std/structs/) does the same as a function call, for a
step in a pipe.

Spec: [Struct Updates](/spec/types/#struct-updates).

## Tuples

```nomi-run
fn main()
    pair = ("Ada", 37)
    (name, _) = pair

    dbg pair
    dbg name
    dbg pair.second
end
```
<!-- expect
dbg line 5: pair = ("Ada", 37)
dbg line 6: name = "Ada"
dbg line 7: pair.second = 37
-->

A tuple groups a fixed number of values by position instead of by name. You
write one as `(a, b)`, with at least two values, and its type the same way,
`(String, Int)`. You read an item as `.first`, `.second` and so on, or take the
tuple apart with a pattern like `(name, _)`.

Tuples suit small groupings used in one place, where the positions are
obvious. When the values travel further, such as through a public function,
give them names with a struct: a `User` with `name` and `score` fields says
more than `(String, Int)`.

## Distinct types

```nomi-run
type Id Int end
type Email String end

fn main()
    id = Id(42)
    dbg id

    // To read the inner value, destructure it:
    Id(n) = id
    dbg n

    dbg raw(id)
end

fn raw(Id(n)) -> Int
    n
end
```
<!-- expect
dbg line 6: id = Id(42)
dbg line 10: n = 42
dbg line 12: raw(id) = 42
-->

`type Id Int end` declares a new type, `Id`, that holds an `Int`. The compiler
treats the two as different types, so a function that takes an `Id` will not
accept a plain `Int`. That catches mix-ups, like passing a user's ID where an
order's ID belongs, before the program runs. At run time an `Id` is stored as
an `Int` is.

You build one with `Id(42)`. To get the `Int` back, use the pattern `Id(n)`.
It works anywhere a pattern does: in a binding, in a `case` arm, or as a
parameter, as in `raw`.

A distinct type over a tuple, a collection or a struct is built the way its
literal is, with the type's name in front:

```nomi-run
type Pair (Int, String) end
type Path Vector<Int> end
type Scores Map<String, Int> end

fn main()
    dbg Pair(1, "one")
    dbg Path[3, 1, 4]
    dbg Scores{"ada" => 3}
end
```
<!-- expect
dbg line 6: Pair(1, "one") = Pair(1, "one")
dbg line 7: Path[3, 1, 4] = Path(Vector[3, 1, 4])
dbg line 8: Scores{"ada" => 3} = Scores({"ada" => 3})
-->

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The wrapped value must have the wrapped type: `Id("42")` is
  `Id wraps Int, so Id(...) takes an Int; got String`.
- `Int(id)` does not convert. It is an error, and the compiler's hint shows the
  pattern to write instead.
- A distinct type's literal can leave the name out where the type is expected:
  `home: Path = [0, 0]`.
- A distinct type can't contain itself: `type L List<L> end` is an error. A
  recursive type is a struct or an enum.
- A type that belongs under another can take a dotted name:
  `type Civil.Days Int end`, written in full wherever it is used.

Spec: [Distinct Types](/spec/types/#distinct-types),
[Types](/spec/types/), whose opening covers dotted names.

</div>

## Bare types

```nomi-run
type Expired end
type Online end

fn main()
    dbg Expired
    dbg Online
end
```
<!-- expect
dbg line 5: Expired = Expired
dbg line 6: Online = Online
-->

A `type` with nothing after its name is a bare type, a tag with no data. You
write its value as its name alone. Bare types are useful as variants of an enum
that carry nothing (see [Embedding existing types](#embedding-existing-types)).

## Enums

```nomi-run
enum Direction
    North
    South
    East
    West
end

enum Shape
    Circle Float
    Rectangle {width: Float, height: Float}
end

fn main()
    dbg Direction.North

    c = Shape.Circle(3.0)
    dbg c

    r = Shape.Rectangle{width: 4.0, height: 5.0}
    dbg r
end
```
<!-- expect
dbg line 14: Direction.North = North
dbg line 17: c = Circle(3.0)
dbg line 20: r = Rectangle{width: 4.0, height: 5.0}
-->

An enum value is exactly one of a fixed set of variants. A variant can hold
nothing (`North`), one value (`Circle Float`), or named fields
(`Rectangle {width: Float, height: Float}`).

### Dot-leading shorthand

```nomi-run
enum Direction
    North
    South
    East
    West
end

fn main()
    // `describe` expects a Direction, so `.North` means `Direction.North`.
    dbg describe(.North)
    dbg describe(.West)
end

fn describe(d: Direction) -> String
    case d
        .North -> "up"
        .South -> "down"
        .East  -> "right"
        .West  -> "left"
    end
end
```
<!-- expect
dbg line 10: describe(.North) = "up"
dbg line 11: describe(.West) = "left"
-->

`Direction.North` always works. Where a `Direction` is expected, you can write
`.North`: for an argument, in the arms of a `case`, in a return value, for an
annotated binding (`d: Direction = .North`) and in a list
(`walk: List<Direction> = [.North, .East]`). A variant with fields drops its
enum the same way: `.Rectangle{width: 4.0, height: 5.0}`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A variant is never bare, even in its own file: `North` alone is an error
  that asks for `Direction.North`. `Some`, `None`, `Ok`, `Err`, `True` and
  `False` are the exceptions.
- In a list with no annotation, naming the enum on the first element is
  enough: `[Direction.North, .East]`. `[.North, Direction.East]` is refused.
- In a comparison one side must name the enum: `.Red == .Green` is an
  error.
- A struct variant has no positional form: `Shape.Rectangle(4.0, 5.0)` is
  an error. `Shape.Rectangle({width: 4.0, height: 5.0})` works.
- Only a struct variant's fields take defaults. `Circle Float = 3.14` is an
  error.

Spec: [Variant Resolution](/spec/types/#variant-resolution),
[Construction and Typing](/spec/types/#construction-and-typing).

</div>

## Type-owned functions

```nomi-run
struct User
    first: String
    last:  String

    fn full_name(user: User) -> String
        "${user.first} ${user.last}"
    end

    fn rename(user: User, first: String) -> User
        {..user, first:}
    end
end

fn main()
    alice = User{first: "Ada", last: "Lovelace"}
    dbg User.full_name(alice)

    renamed = User.rename(alice, "Augusta")
    dbg User.full_name(renamed)
end
```
<!-- expect
dbg line 16: User.full_name(alice) = "Ada Lovelace"
dbg line 19: User.full_name(renamed) = "Augusta Lovelace"
-->

Functions written in `User`'s body, after its fields, belong to `User`.
You call them with the type's name in front: `User.full_name(user)`. Nomi has no
`value.method()` syntax, so the type is always visible where you call. The
stdlib works the same way: `String.trim(text)`, `List.concat(xs, ys)`.

Put functions here that build, read, check, convert or change values of the
type. Every type you declare takes functions in its body: structs, enums,
distinct types, subtypes and generic types such as `struct Box<T>`. `impl`
is for interfaces ([Interfaces & Dispatch](/tour/interfaces-and-dispatch/)).

## Embedding existing types

```nomi-run
struct Click
    x: Int
    y: Int
end

struct KeyDown
    key: String
end

type FocusLost end // a bare type: no data

enum Event
    embeds Click
    embeds KeyDown
    embeds FocusLost
end

fn main()
    events: List<Event> = [Click{x: 10, y: 20}, KeyDown{key: "Enter"}, FocusLost]
    dbg events
end
```
<!-- expect
dbg line 20: events = [Click{x: 10, y: 20}, KeyDown{key: "Enter"}, FocusLost]
-->

`embeds Click` makes the existing type `Click` a variant of `Event`. You do not
repeat its fields in the enum, and `Click` is still a type of its own. You can
embed a struct, a distinct type or a bare type.

A `Click` value can go anywhere an `Event` is expected, with no wrapping. It does
not work the other way. An `Event` might hold a different variant, so to pass it
to a function that takes a `Click`, match it first. In an arm such as
`.Click{..} -> handle_click(e)`, `e` is a `Click`.

Where another language would use a class hierarchy, Nomi uses an enum like
this one, with one `embeds` per kind of event.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The widening reaches inside other types: a `List<Click>` goes where a
  `List<Event>` is expected, and an `Option<Click>` where an `Option<Event>` is.
- Where the two meet with no direction, such as the branches of an `if`,
  the result is the enum.
- Narrowing needs a plain name: `case e` narrows `e`, `case load()` and
  `case w.event` narrow nothing. An `or` pattern narrows nothing, and a
  binding with `else` narrows only in the arms of its `else`.
- Only a struct or a distinct type can be embedded. An enum is carried in
  a payload variant instead: `Shape Shape`.

Spec: [Embedded Types](/spec/types/#embedded-types),
[Type Narrowing](/spec/patterns/#type-narrowing).

</div>

## Type aliases

```nomi-run
typealias Point (Float, Float)

fn main()
    dbg middle((0.0, 0.0), (4.0, 2.0))
end

fn middle((x1, y1): Point, (x2, y2): Point) -> Point
    ((x1 + x2) / 2, (y1 + y2) / 2)
end
```
<!-- expect
dbg line 4: middle((0.0, 0.0), (4.0, 2.0)) = (2.0, 1.0)
-->

A `typealias` is another name for an existing type. `Point` and
`(Float, Float)` are the same type, and you can use either one anywhere. Use an
alias to shorten a long type in signatures, such as a function type or a tuple.

An alias keeps nothing apart. When you want the compiler to tell two things
apart, as with a `UserId` and an `OrderId` that both hold an `Int`, declare a
`type`.

Spec: [Type Aliases](/spec/types/#type-aliases).

## See it in action

<div class="tour-examples">
<a href="/examples/queen-attack/"><span class="tour-example-name">Queen Attack</span><span class="tour-example-what">Can two queens on a board attack?</span></a>
<a href="/examples/resistor-color/"><span class="tour-example-name">Resistor Color</span><span class="tour-example-what">Read a band's color as a digit.</span></a>
<a href="/examples/complex-numbers/"><span class="tour-example-name">Complex Numbers</span><span class="tour-example-what">A number type with its own arithmetic.</span></a>
</div>

<a class="tour-examples-all" href="/examples/?chapter=structs-enums-distinct">Every example that uses Structs, Enums, Distinct Types</a>

Next: [Pattern Matching, Option & Result](/tour/pattern-matching/), which takes apart
the values you can now build.
