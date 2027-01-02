---
title: "Pattern Matching, Option & Result"
description: "`case` takes values apart by shape. Option and Result hold a result or its absence, and `try` passes a failure up."
---

A `case` takes a value and runs the first arm whose pattern matches it. This
chapter covers the kinds of pattern, the other places a pattern can go, and then
[`Option`](/reference/option/) and [`Result`](/reference/results/), with the
ways to handle a failure or pass it up.

A `case` must cover every possible value, and every arm must be able to run.
If you leave out a variant of an enum, or put an arm below others that already
match everything it matches, the program does not compile.

## Binding patterns and guards

```nomi-run
fn main()
    dbg label("")
    dbg label("hello")
    dbg label("hello there, world")
end

fn label(text: String) -> String
    case String.length(text)
        0             -> "empty"
        n when n > 10 -> "long, ${n} characters"
        n             -> "${n} characters"
    end
end
```
<!-- expect
dbg line 2: label("") = "empty"
dbg line 3: label("hello") = "5 characters"
dbg line 4: label("hello there, world") = "long, 18 characters"
-->

A plain name in a pattern, like `n`, matches any value and gives it that name,
here the length. `when` adds a condition, called a guard. The arm runs only if
the condition is true. `_` matches anything and names nothing.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- An arm with a guard never counts toward covering every value, since its
  condition may be false.
- Literal patterns never cover their type: no list of numbers or strings
  covers `Int` or `String`, so `label` needs its last arm.
- Coverage works part by part. For a pair of `Option<Int>` values, arms for
  `(Some(x), _)` and `(_, Some(y))` miss
  `non-exhaustive case on (Option<Int>, Option<Int>): missing (None, None)`.
- A number literal takes the value's number type: `3` matches the `Float` `3.0`.

Spec: [Exhaustiveness checking](/spec/patterns/#exhaustiveness-checking),
[Guards](/spec/patterns/#guards),
[Literal patterns](/spec/patterns/#literal-patterns).

</div>

## Destructuring

Patterns can also take a value apart. This is the `Shape` enum from
[Structs, Enums, Distinct Types](/structs-enums-distinct/):

```nomi-run
enum Shape
    Circle Float
    Rectangle {width: Float, height: Float}
end

fn main()
    dbg area(.Circle(3.0))
    dbg area(.Rectangle{width: 4.0, height: 5.0})
end

fn area(s: Shape) -> Float
    case s
        .Circle(r)                  -> r * r * 3.14159
        .Rectangle{width:, height:} -> width * height
    end
end
```
<!-- expect
dbg line 7: area(.Circle(3.0)) = 28.27431
dbg line 8: area(.Rectangle{width: 4.0, height: 5.0}) = 20.0
-->

`.Circle(r)` matches a circle and names its radius `r`.
`.Rectangle{width:, height:}` matches a rectangle and names both fields.

Tuples and structs work the same way: `(a, b) -> ...` and
`Point{x:, y:} -> ...`. A pattern is written the way the value is built.

A struct pattern names every field, so adding a field to the struct points
you at each pattern that reads it. To leave fields out on purpose, end the
pattern with `..`: `.Rectangle{width:, ..}`. `.Rectangle` alone matches any
rectangle.

### Lists, vectors and sets

A bracket pattern takes a list or a vector apart. It names items from the front,
`..` stands for the rest, and items after the `..` are named from the end:

```nomi-run
fn main()
    dbg first_two(["hello", "big", "world"])
    dbg last([1, 2, 3])
end

fn first_two(words: List<String>) -> String
    case words
        []         -> "no words"
        [only]     -> only
        [a, b, ..] -> "${a} ${b}"
    end
end

fn last(v: Vector<Int>) -> Option<Int>
    case v
        []      -> None
        [.., z] -> Some(z)
    end
end
```
<!-- expect
dbg line 2: first_two(["hello", "big", "world"]) = "hello big"
dbg line 3: last([1, 2, 3]) = Some(3)
-->

`[a, b, ..]` matches a list of two or more items and ignores the rest;
`..rest` would name it. The compiler checks the arms by length, so neither
function needs a `_` arm.

Over a set, a bracket pattern asks which values the set holds: `["admin", ..]`
matches any set with `"admin"` in it.

A string pattern can match a prefix: the arm `"/users/" + id -> ...` matches
a string that starts with `/users/` and names the rest `id`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A set pattern matches when the set holds every value it lists, in any order.
  `..others` names the values it did not list, and without a `..` the set must
  hold exactly the values written.
- A map pattern, `{"port" => p}`, matches a map that holds every key it
  names, whatever other keys it has.
- The elements of a set pattern and the keys of a map pattern are values to
  look up, never names to bind. Neither kind can cover every set or map, so a
  `case` with them needs a `_` arm.
- In a string prefix pattern the left side is a string literal and the right
  side a name. The rest may be empty, and the pattern can nest:
  `Some("/users/" + id)`.

```nomi
fn route(path: String) -> String
    case path
        "/users/" + id -> "user ${id}"
        "/health"      -> "ok"
        _              -> "not found"
    end
end
```

Spec: [Map Destructuring](/spec/patterns/#map-destructuring),
[Set Destructuring](/spec/patterns/#set-destructuring),
[String Prefix Patterns](/spec/patterns/#string-prefix-patterns),
[List Destructuring](/spec/patterns/#list-destructuring).

</div>

### Naming the whole match with `as`

Sometimes an arm needs both the parts and the whole value. `pattern as name`
matches the pattern and also gives the whole value a name:

```nomi-run
enum Shape
    Circle Float
    Rectangle {width: Float, height: Float}
end

fn main()
    dbg describe(.Rectangle{width: 2.0, height: 2.0})
    dbg describe(.Circle(1.0))
end

fn describe(s: Shape) -> String
    case s
        .Rectangle{width:, height:} as sq when width == height -> "a square of area ${area(sq)}"
        other -> "a shape of area ${area(other)}"
    end
end

fn area(s: Shape) -> Float
    case s
        .Circle(r)                  -> r * r * 3.0
        .Rectangle{width:, height:} -> width * height
    end
end
```
<!-- expect
dbg line 7: describe(.Rectangle{width: 2.0, height: 2.0}) = "a square of area 4.0"
dbg line 8: describe(.Circle(1.0)) = "a shape of area 3.0"
-->

The first arm reads `width` and `height`, and passes the whole rectangle to
`area` as `sq`. Without `as`, it would have to build the rectangle again.

`as` names the whole pattern to its left. `Ok(x) as r` names the whole `Result`.
`Ok(Point{x:, y:} as p)` names only the `Point` inside. The name has the type of
the value it names, so `sq` is a `Shape`.

`as` works anywhere a pattern does, including `if`, bindings, parameters and
inside other patterns. After a value in an expression, `as` states a type
instead ([Type annotations](/bindings-and-expressions/#type-annotations)).

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- `as` binds looser than `or`: `A or B as x` names the value whichever
  alternative matched. To name one alternative, use parentheses:
  `(A as a) or B`.
- The pattern narrows the name to no variant: `Ok(_) as r` over a
  `Result<Int, String>` binds a `Result<Int, String>`.
- It must add a name: `_ as x` is an error that asks for `x`.
- A guard's names come from the pattern, and the guard applies to the
  whole arm.

Spec: [Naming the Whole Match](/spec/patterns/#naming-the-whole-match-as),
[Alternatives](/spec/patterns/#alternatives-or).

</div>

### Matching alternatives with `or`

`A or B` matches a value that either pattern matches, so one arm can handle
several shapes:

```nomi-run
enum Shape
    Circle Float
    Square Float
    Rectangle {width: Float, height: Float}
end

fn main()
    dbg size(.Square(12.0))
    dbg size(.Circle(2.0))
end

fn size(s: Shape) -> String
    case s
        .Circle(r) or .Square(r) when r > 10.0 -> "big, ${r} across"
        .Circle(r) or .Square(r)               -> "${r} across"
        .Rectangle{width:, height:}            -> "${width} by ${height}"
    end
end
```
<!-- expect
dbg line 8: size(.Square(12.0)) = "big, 12.0 across"
dbg line 9: size(.Circle(2.0)) = "2.0 across"
-->

Every alternative must bind the same names, with the same types. Here both
bind `r` as a `Float`, and `r` holds the value from whichever one matched.
The `when` guard applies to the whole arm: if it is false, matching goes on to
the next arm.

`or` works inside other patterns too, as in `Some(.Circle(_) or .Square(_))`.
A trailing `as` names the whole value whichever alternative matched. Together,
the alternatives count toward covering every value, so `.Red or .Green` and
`.Blue` cover a three-color enum without `_`.

### Testing a match with `is`

`value is Pattern` asks whether a value matches a pattern. It is a `Bool`
and binds nothing, so it fits wherever a condition does, in place of a
`case` with a `True` arm and a `_ -> False` arm:

```nomi-run
enum Block
    Item String
    Text String
end

fn main()
    blocks = [Block.Item("milk"), .Text("note"), .Item("eggs")]
    dbg Iter.count_by(blocks, fn b -> b is .Item(_))
    dbg closes?(']')
    dbg not Some(3) is None
end

fn closes?(c: Codepoint) -> Bool
    c is (')' or ']' or '}')
end
```
<!-- expect
dbg line 8: Iter.count_by(blocks, fn b -> b is .Item(_)) = 2
dbg line 9: closes?(']') = True
dbg line 10: not Some(3) is None = True
-->

An `or` pattern after `is` goes in parentheses, since a bare `or` there joins
two `Bool`s. A name in the pattern is an error: to use the value inside, bind it
with a `case` or with [`if Pattern = value`](#matching-one-pattern-with-if).

### Matching one pattern with `if`

When only one pattern matters, `if` can match it directly. The names the
pattern binds exist only in the first branch:

```nomi-run
fn main()
    dbg label_for(1)
    dbg label_for(9)
end

fn label_for(id: Int) -> String
    if Some(name) = lookup(id) then
        name
    else
        "unknown"
    end
end

fn lookup(id: Int) -> Option<String>
    case id
        1 -> Some("Alice")
        _ -> None
    end
end
```
<!-- expect
dbg line 2: label_for(1) = "Alice"
dbg line 3: label_for(9) = "unknown"
-->

## `Option<T>` and `Result<T, E>`

[Bindings & Expressions](/bindings-and-expressions/#option-and-result) introduced
both. They are ordinary enums, so every pattern in this chapter works on them.

- Return an [`Option<T>`](/reference/option/), `Some(value)` or `None`, when
  there may be no value and nothing more to say about why.
- Return a [`Result<T, E>`](/reference/results/), `Ok(value)` or `Err(error)`,
  when a failure comes with an error that explains it. `E` can be any type. An
  enum with a variant for each way to fail lets the caller match on them.

Both have functions for common steps, so you don't always need a `case`:

```nomi-run
fn main()
    port = String.to_int("80 80")

    dbg Option.with_default(port, 8080)
    dbg Option.map(Some(3), fn n -> n * 2)
    dbg Option.to_result(port, "not a port")
end
```
<!-- expect
dbg line 4: Option.with_default(port, 8080) = 8080
dbg line 5: Option.map(Some(3), fn n -> n * 2) = Some(6)
dbg line 6: Option.to_result(port, "not a port") = Err("not a port")
-->

`Option.with_default` gives the value or the default. `Option.map` changes the
value inside a `Some` and leaves a `None` alone. `Option.to_result` turns a
`None` into an `Err` that says what was wrong.

## Passing failures up

```nomi-run
fn main()
    dbg calculate(100, 5)
    dbg calculate(100, 0)
end

fn calculate(x: Int, y: Int) -> Result<Int, String>
    half = try safe_div(x, 2)
    ratio = try safe_div(half, y)
    Ok(ratio + 1)
end

fn safe_div(a: Int, b: Int) -> Result<Int, String>
    if b == 0 then Err("div by zero") else Ok(a / b)
end
```
<!-- expect
dbg line 2: calculate(100, 5) = Ok(11)
dbg line 3: calculate(100, 0) = Err("div by zero")
-->

`try` gives you the value inside, or returns the `None` or `Err` from the
function at once. In `calculate(100, 0)`, the second `safe_div` fails, so
`calculate` returns `Err("div by zero")` and never reaches `Ok(ratio + 1)`.

The function must return the same kind: a `try` on an `Option` needs a function
that returns an `Option`. Inside a lambda, a `try` returns from the lambda, as
`return` does.

`main` can return `Result<Unit, E>`, and then you can use `try` in it:

```nomi-run error
fn main() -> Result<Unit, String>
    dbg try half(10)
    dbg try half(7)
    Ok(Unit)
end

fn half(n: Int) -> Result<Int, String>
    if Int.remainder(n, 2) == 0 then
        Ok(n / 2)
    else
        Err("${n} is odd")
    end
end
```
<!-- expect
dbg line 2: try half(10) = 5
error: 7 is odd
-->

When `main` returns an `Err`, the program prints it to stderr and exits with
status 1. [Input & Output](/input-and-output/#exit-codes) shows how to choose the
status.

To parse a list of inputs, map each one to a `Result` and end the pipe with
`try Result.collect()`:

```nomi-run
fn main()
    dbg total(["1", "2", "3"])
    dbg total(["1", "x", "y"])

    (numbers, errors) =
        ["1", "x", "y"]
        |> Iter.map(parse)
        |> Result.partition()

    dbg numbers
    dbg errors
end

fn total(inputs: List<String>) -> Result<Int, String>
    numbers = inputs |> Iter.map(parse) |> try Result.collect()

    Ok(Iter.sum(numbers))
end

fn parse(text: String) -> Result<Int, String>
    Option.to_result(String.to_int(text), "not a number: ${text}")
end
```
<!-- expect
dbg line 2: total(["1", "2", "3"]) = Ok(6)
dbg line 3: total(["1", "x", "y"]) = Err("not a number: x")
dbg line 10: numbers = [1]
dbg line 11: errors = ["not a number: x", "not a number: y"]
-->

`Result.collect` gives the list of values when every input parsed. Otherwise it
gives the first `Err`, and stops reading at that input.

When you want every error, not just the first, `Result.partition` splits the
results into two lists: the values and the errors.

`Option.collect` and `Option.values` do the same for `Option`s: the first gives
`Some` of every value or `None`, and the second keeps the values and drops the
rest. `Iter.filter_map` maps with a function that returns an `Option` and keeps
the `Some` values.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The `Err`'s type must be the function's. Convert another one first:
  `status(text) |> try Result.map_err(fn code -> "error ${code}")`. `try` also
  converts through a [`From`](/reference/convert/) impl of the function's error
  type.
- An `Option` is not an `Iter`. Where a collection is wanted,
  `Option.to_list(Some(3))` is `[3]`, and `Option.to_list(None)` is `[]`.
- `try` binds as prefix `-` does: `try load().name` tries the field `name`,
  and `(try load()).name` reads `name` from the loaded value. `try a() +
  b()` is `(try a()) + b()`.
- A `try` can't stand directly in a `once` initializer or a default value.
  There is no function for it to return from.
- In a test body, a failing `try` ends the test and reports the value.

Spec: [Propagating with `try`](/spec/failure/#propagating-with-try).

</div>

## Binding with `else`

`try` passes a failure up. Sometimes you want to handle it right where it
happens instead. Write the pattern you expect, then `else` and
what to do when the value does not match:

```nomi-run
enum PortError
    Missing
    Invalid String
end

fn main()
    dbg port(Some("3000"))
    dbg port(Some("eighty"))
    dbg port(None)
end

fn port(text: Option<String>) -> Result<Int, String>
    Ok(n) = parse_port(text) else
        Err(.Missing)      -> 8080
        Err(.Invalid(raw)) -> return Err("bad port: ${raw}")
    end

    Ok(n)
end

fn parse_port(text: Option<String>) -> Result<Int, PortError>
    Some(raw) = text else return Err(.Missing)

    Some(n) = String.to_int(raw) else return Err(.Invalid(raw))

    Ok(n)
end
```
<!-- expect
dbg line 7: port(Some("3000")) = Ok(3000)
dbg line 8: port(Some("eighty")) = Err("bad port: eighty")
dbg line 9: port(None) = Ok(8080)
-->

When the value matches, the names in the pattern can be used for the rest of
the block. When it does not, the `else` runs. It can be one thing on the `else`'s
own line, as in `parse_port`, which returns an error each time. Or it can be
`case` arms on the lines below, as in `port`, over the value that did not match.
There, a missing port gives `8080`, which becomes `n`, and an invalid one returns
an error.

Each path through the `else` must do one of two things. It can leave, with
`return` (or `break` or `continue` inside a loop callback). Or it can give a
value to use in place of the matched one, as `8080` does for `n`. That works
only when the pattern binds a single value. `[first, ..rest] = xs else ...`
binds two, so its `else` must leave.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The pattern's names are not in scope inside the `else`.
- `unreachable "..."` and `todo` count as leaving.
- A fallback stands in for one variant's payload. A nested pattern such as
  `Ok(Some(x))` has no single payload, so its `else` must leave.
- A pattern that always matches takes no `else`:
  `(x, y) = pair else return` is `this pattern always matches; remove the else`.

Spec: [Bindings with `else`](/spec/patterns/#bindings-with-else).

</div>

## Calls that cannot fail

`must` takes the value out too, and stops the program when there is none:

```nomi-run error
fn main()
    ages = {"Ada" => 36, "Grace" => 45}
    dbg must Map.get(ages, "Ada")
    "8" |> must String.to_int() |> dbg
    dbg must Map.get(ages, "Alan")
end
```
<!-- expect
dbg line 3: must Map.get(ages, "Ada") = 36
dbg line 4: "8" |> must String.to_int() = 8
line 5: `Map.get(ages, "Alan")` found nothing
-->

On a `None` or an `Err`, the program stops at that line and quotes the
expression. An `Err`'s message has the error as well.

Use `must` when a failure would be a bug in your own code: the arguments are
constants, the key came from the map itself, or the input was checked
already. When the failure can really happen, pass it up with `try` or handle
it with `case` or `else`.

## See it in action

<div class="tour-examples">
<a href="/examples/darts/"><span class="tour-example-name">Darts</span><span class="tour-example-what">Score a dart by where it lands.</span></a>
<a href="/examples/bob/"><span class="tour-example-name">Bob</span><span class="tour-example-what">A question, a shout, both, or silence.</span></a>
<a href="/examples/queen-attack/"><span class="tour-example-name">Queen Attack</span><span class="tour-example-what">Can two queens on a board attack?</span></a>
</div>

<a class="tour-examples-all" href="/examples/?chapter=pattern-matching">Every example that uses Pattern Matching, Option &amp; Result</a>

Next: [Validated Types & Subtypes](/validated-types-and-subtypes/), which puts a
rule on a type that every value has to pass.
