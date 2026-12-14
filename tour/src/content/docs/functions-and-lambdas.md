---
title: Functions & Lambdas
description: Named functions and lambdas, with default values, named arguments, parameters that unpack their arguments, and trailing callbacks.
---

A function is a named piece of code. A lambda is a function without a name.
Both are called the same way and take the same kinds of parameters. Either
one can go into a pipe or be passed to another function.

## Defining a function

```nomi-run
fn main()
    dbg add(3, 4)
    dbg abs(-9)
end

fn add(x: Int, y: Int) -> Int
    x + y
end

fn abs(x: Int) -> Int
    if x < 0 then return -x
    x
end
```
<!-- expect
dbg line 2: add(3, 4) = 7
dbg line 3: abs(-9) = 9
-->

The last expression is the return value. Use `return` only to leave early,
as `abs` does for a negative number.

Every parameter must be read in the body. If a parameter is unused on
purpose, name it `_` or start its name with `_`, as in
`fn constant(_input: Int) -> Int`.

A function that returns `Bool` ends its name in `?`, as in
`fn even?(x: Int) -> Bool`, and is called as `even?(4)`. The checker
requires the `?` there, allows it on a `Bool` value, and refuses it elsewhere.

## Lambdas

```nomi-run
fn main()
    inc = fn x: Int -> x + 1
    dbg inc(41)

    describe =
        fn name: String, count: Int ->
            noun = if count == 1 then "item" else "items"
            "${name}: ${count} ${noun}"
        end

    dbg describe("cart", 3)
end
```
<!-- expect
dbg line 3: inc(41) = 42
dbg line 11: describe("cart", 3) = "cart: 3 items"
-->

A lambda is written `fn params -> body`. Several parameters are separated by
commas. A body of more than one line goes on the lines below the `->`, closed
by `end`, as `describe`'s does.

Write a parameter's type when nothing else tells the compiler what it is, as
for a lambda bound to a name. A lambda passed to a function that expects a
certain type gets its parameter types from there. In a list of lambdas,
writing the type in one element is enough:
`[("a", fn n: Int -> n), ("b", fn n -> n * 2)]`.

A lambda is a value. You can bind it to a name, pass it to a function, or
return it from one.

Named functions are values too. After `f = add`, the call `f(3, 4)` works
the same as `add(3, 4)`.

## Captures

```nomi-run
struct Point
    x: Int
    y: Int
end

fn main()
    xs = [1, 2, 3]
    xs |> Iter.filter(&(&1 > 1)) |> Iter.to_list() |> dbg
    xs |> Iter.map(&(&1 * 2 + 1)) |> Iter.to_list() |> dbg
    xs |> Iter.map(&Point{x: &1, y: 0}) |> Iter.to_list() |> dbg
    xs |> Iter.map(&Int.max(&1, 2)) |> Iter.to_list() |> dbg
    xs |> Iter.map(&"id ${&1}") |> Iter.to_list() |> dbg
    xs |> Iter.find(&(&1 > 5)) |> Option.or_else(&Iter.last(xs)) |> dbg
end
```
<!-- expect
dbg line 8: xs |> Iter.filter(&(&1 > 1)) |> Iter.to_list() = [2, 3]
dbg line 9: xs |> Iter.map(&(&1 * 2 + 1)) |> Iter.to_list() = [3, 5, 7]
dbg line 10: xs |> Iter.map(&Point{x: &1, y: 0}) |> Iter.to_list() = [Point{x: 1, y: 0}, Point{x: 2, y: 0}, Point{x: 3, y: 0}]
dbg line 11: xs |> Iter.map(&Int.max(&1, 2)) |> Iter.to_list() = [2, 2, 3]
dbg line 12: xs |> Iter.map(&"id ${&1}") |> Iter.to_list() = ["id 1", "id 2", "id 3"]
dbg line 13: xs |> Iter.find(&(&1 > 5)) |> Option.or_else(&Iter.last(xs)) = Some(3)
-->

A capture writes a small function in place: `&`, then the function's body.
`&1` is its first parameter, `&2` its second. `&(&1 > 1)` is
`fn n -> n > 1`, `&Point{x: &1, y: 0}` is `fn n -> Point{x: n, y: 0}`, and
`&"id ${&1}"` is `fn n -> "id ${n}"`.

A capture with no `&N` is a function of no parameters: `&Iter.last(xs)` is
`fn -> Iter.last(xs)`. Its body runs each time the function is called, not
when the capture is made. Where the function must take parameters, as
`Iter.map`'s does, a capture with no `&N` is an error.

`Iter.filter` and `Iter.map` work on any collection, and `Iter.to_list`
collects the result into a list. [Collections](/collections/) covers them.

The body after `&` is a call, a literal, or an expression in parentheses, so
`&(&1 > 1)` needs its parentheses. A capture that only passes `&1` on to a
call is a partial application: `at_least_zero = &Int.max(&1, 0)` keeps
`Int.max`'s parameter types, so it needs no annotation. Write a lambda when
the body takes more than one step or needs names.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The body after `&` is one operand, so `&f(&1) + 1` adds 1 to a capture.
  The function of the sum is `&(f(&1) + 1)`.
- Captures don't nest: `&f(&1, &g(&1))` is an error that asks for the inner
  one as a lambda.
- Any capture other than a partial application needs a function type from
  its position. `f = &(&1 > 2)` alone is
  ``cannot infer type for `&1` in `&(&1 > 2)` ``.
- A partial application keeps the callee's parameter names and defaults, so
  it takes named arguments.
- `_` is not a placeholder: `add(1, _)` is an error whose help writes
  `&add(1, &1)`.

```nomi
fn main()
    c = &connect(&1, port: &2)
    dbg c(port: 80, host: "x") // "x:80/30"
    dbg c("y")                 // "y:8080/30"
end

fn connect(host: String, port: Int = 8080, timeout: Int = 30) -> String
    "${host}:${port}/${timeout}"
end
```

Spec: [Captures](/spec/functions-and-closures/#captures),
[Parameters and their types](/spec/functions-and-closures/#parameters-and-their-types).

</div>

## No function overloads

Two functions in the same scope can't have the same name. Nomi never picks
between functions by the types of the arguments, so this is an error.
(`type UserId String end` declares a distinct type, which
[Structs, Enums, Distinct Types](/structs-enums-distinct/#distinct-types)
covers.)

```nomi-run error
type UserId String end

fn parse(_text: String) -> Int
    0
end

fn parse(_id: UserId) -> Int
    0
end

fn main()
    Unit
end
```
<!-- expect
main.nomi:7:4: 'parse' is already defined in this scope as a function
main.nomi:7:4: help: pick a different name
main.nomi:3:4: note: 'parse' is first defined here
-->

Give each function a name that says what it does, as the standard library
does: [`String.to_int(text)`](/reference/strings/#stringto_int),
[`Date.parse(text)`](/reference/calendar/#dateparse),
[`Date.new(year, month, day)`](/reference/calendar/#datenew).

When you want one operation that works on several types, define an
[interface](/interfaces-and-dispatch/) and implement it for each type. The
call names the type or the interface, so it is always clear which version
runs.

## Default parameter values

```nomi-run
fn main()
    dbg greet("World")
    dbg greet("World", "Hi")

    // Lambdas take defaults the same way:
    add = fn x: Int, y = 10 -> x + y
    dbg add(5)
    dbg add(5, 2)
end

fn greet(name: String, greeting = "Hello") -> String
    "${greeting}, ${name}!"
end
```
<!-- expect
dbg line 2: greet("World") = "Hello, World!"
dbg line 3: greet("World", "Hi") = "Hi, World!"
dbg line 7: add(5) = 15
dbg line 8: add(5, 2) = 7
-->

A parameter can have a default value. A caller can leave that argument out,
or pass a value to replace the default.

A parameter with a default can leave its type off when the default says
it: `greeting = "Hello"` makes `greeting` a `String`, and the lambda's
`y = 10` makes `y` an `Int`. An empty list or `None` says no type, so a
parameter with one of those as its default keeps the type written.

Passed to a function such as `Iter.map`, `greet` still fills `greeting` from
its default: `["Ada", "Lin"] |> Iter.map(greet)` greets each name with
`"Hello"`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A default runs on each call that leaves its argument out, after the
  written arguments. It may read earlier parameters:
  `fn area(width: Int, height: Int = width)`.
- Positional arguments can't skip a default in the middle. For
  `fn middle(a: Int, b: Int = 10, c: Int)`, `middle(1, 2)` is a missing
  argument for `c`; write `middle(1, c: 2)`.
- Defaults belong to the function's name and the local names that copy it:
  after `g = greet`, `g("World")` fills the rest, as it does for a lambda
  bound to a name. A function passed to another one, or kept in a list or
  a field, is called with every argument.
- `try` and `return` can't stand directly in a default. It has no function
  to return from.

Spec: [Default Arguments](/spec/functions-and-closures/#default-arguments).

</div>

## Named arguments

```nomi-run
fn main()
    dbg connect("localhost")
    dbg connect("localhost", timeout: 10)
    dbg connect(host: "api", port: 443, timeout: 5)
end

fn connect(host: String, port: Int = 8080, timeout: Int = 30) -> String
    "${host}:${port}:${timeout}"
end
```
<!-- expect
dbg line 2: connect("localhost") = "localhost:8080:30"
dbg line 3: connect("localhost", timeout: 10) = "localhost:8080:10"
dbg line 4: connect(host: "api", port: 443, timeout: 5) = "api:443:5"
-->

You can pass any argument by name, as `timeout: 10`. Named arguments can come
in any order. When you mix the two kinds, positional arguments come first.

Names help most with defaults. The second call sets `timeout` and keeps the
default `port` without writing it.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- Naming a parameter that already has a value, by position or by an
  earlier name, is `parameter 'port' already has a value`.
- Only a declared function, or a lambda or partial application bound to a
  name, has parameter names. A parameter or field of function type has
  none: `f("a", port: 1)` through one is `no parameter named 'port'`.
- A variant's payload is positional: `Some(value: 1)` is an error.

Spec: [Named Arguments](/spec/functions-and-closures/#named-arguments).

</div>

## Destructuring parameters

```nomi-run
type Dur Int end

struct Point
    x: Int
    y: Int
end

fn main()
    Dur(diff) = subtract(Dur(10), Dur(3))
    dbg diff
    dbg sum_point(Point{x: 4, y: 5})
    dbg add_pair((20, 22))
end

fn subtract(Dur(a), Dur(b)) -> Dur
    Dur(a - b)
end

fn sum_point(Point{x:, y:}) -> Int
    x + y
end

fn add_pair((a, b): (Int, Int)) -> Int
    a + b
end
```
<!-- expect
dbg line 10: diff = 7
dbg line 11: sum_point(Point{x: 4, y: 5}) = 9
dbg line 12: add_pair((20, 22)) = 42
-->

A parameter can be a pattern instead of a plain name. The pattern unpacks the
argument as the function is called. `sum_point` gets the `x` and `y` fields
of its `Point` directly.

The pattern must match every possible value of its type. Patterns like that
are called irrefutable. Tuples, structs, distinct types such as `Dur`, and
enums with one variant all qualify.

When the pattern names a type, as `Dur(a)` and `Point{x:, y:}` do, you don't
write the type again. A tuple or an anonymous struct pattern names no type,
so it needs one, as in `(a, b): (Int, Int)`.

A type name with nothing after it is a pattern too. It names the type and
binds nothing, so `fn health(Request) -> Response` takes a `Request` it
never reads.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A pattern that can fail is
  ``refutable pattern in parameter; bind the parameter and use a `case` in the body``.
  That covers literals, a variant of an enum with more than one, and any
  list, map, vector or set pattern.
- A type name alone must name a type, not a variant: `fn f(None)` is
  `parameter 'None' needs a name`.
- Lambdas take the same patterns: `fn (_, n) -> n`.

Spec: [Parameter Destructuring](/spec/functions-and-closures/#parameter-destructuring).

</div>

## Trailing callbacks

```nomi-run
fn main()
    dbg transform(5, fn x -> x + 1)
    dbg transform(5, factor: 3, fn x -> x + 1)
    dbg transform(5, factor: 3, double)
end

fn transform(x: Int, factor: Int = 1, f: (Int) -> Int) -> Int
    f(x * factor)
end

fn double(n: Int) -> Int
    n * 2
end
```
<!-- expect
dbg line 2: transform(5, fn x -> x + 1) = 6
dbg line 3: transform(5, factor: 3, fn x -> x + 1) = 16
dbg line 4: transform(5, factor: 3, double) = 30
-->

A callback is a function you pass to another function. When a function's
last parameter is a function, you can pass that argument last without a
name. In `transform(5, fn x -> x + 1)`, the lambda skips `factor` and goes
to `f`, so `factor` keeps its default. The same happens after a named
argument, as in the second call.

The last call passes `double`, an existing function, instead of a lambda. It
goes to `f` the same way. What decides is the parameter list, not how the
argument is written.

This happens only when the last parameter takes a function and the skipped
one does not. When both take functions, the arguments fill the parameters in
order.

## Unwritten code

```nomi-run error
struct Header
    title: String
end

fn main()
    dbg parse("# Notes")
end

fn parse(text: String) -> Header
    todo "parse the header"
end
```
<!-- expect
todo reached at main.nomi:10: parse the header
-->

`todo` marks a body or a value you haven't written yet. It fits any type, so
the rest of the program still checks and runs.

If the program reaches it, the program stops with
`todo reached at main.nomi:6: parse the header`. The editor shows each
`todo` as a warning, and `nomi build` refuses a program that still has one.

`todo` is still free as a name: `fn apply(todo: Todo)` works, and inside it
a bare `todo` reads the parameter. Write the placeholder with a reason there.

## Code that cannot be reached

```nomi-run
fn main()
    dbg letter(0)
    dbg letter(27)
end

fn letter(n: Int) -> String
    case Int.to_codepoint(Int.modulo(n, 26) + 97)
        Some(c) -> Codepoint.to_string(c)
        None    -> unreachable "97 to 122 are the code points of a to z"
    end
end
```
<!-- expect
dbg line 2: letter(0) = "a"
dbg line 3: letter(27) = "b"
-->

`unreachable` marks a place your own code guarantees it never gets to, and
its reason says why. Like `todo`, it fits any type. Unlike `todo`, it is
finished code: `nomi build` accepts it.

If the program does reach it, the guarantee was wrong, so the program stops
with `line 9: unreachable: 97 to 122 are the code points of a to z`. Use it
only for what the program itself makes true, as here: `Int.modulo(n, 26)`
is 0 to 25. Input a user typed makes no such promise, so a missing value
there needs real handling. A guarantee a type can carry needs neither:
`String.split` returns a `NonEmptyList`, so `NonEmptyList.first` reads its
first piece with no `Option`.

When the guarantee is that one call succeeds, a
[`must`](/pattern-matching/#calls-that-cannot-fail) says it in front of the
call: `must Date.new(2024, 1, 1)`. Keep `unreachable` for a reason the reader
cannot see from the call, like the one above.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The reason is required and is a plain string literal. A bare
  `unreachable` is `` `unreachable` needs a reason ``.
- It counts as an exit: a statement after it is
  ``unreachable code after `unreachable` ``.
- It traps in every build, and the compiler never optimizes on it.
- `todo` is different: as a statement it is `Unit`, so code after it stays
  legal, and a body holding one may leave its parameters unread.

Spec: [Unreachable code](/spec/failure/#unreachable-code-unreachable),
[Unwritten code](/spec/failure/#unwritten-code-todo).

</div>

## See it in action

<div class="tour-examples">
<a href="/examples/two-fer/"><span class="tour-example-name">Two-fer</span><span class="tour-example-what">Say &quot;you&quot; when no name is given.</span></a>
<a href="/examples/etl/"><span class="tour-example-name">ETL</span><span class="tour-example-what">Turn a score table inside out.</span></a>
<a href="/examples/anagram/"><span class="tour-example-name">Anagram</span><span class="tour-example-what">Pick out the anagrams of a word.</span></a>
</div>

<a class="tour-examples-all" href="/examples/?chapter=functions-and-lambdas">Every example that uses Functions &amp; Lambdas</a>

[Pipes](/pipes/) is next. It shows how `|>` joins these calls into code that
reads from top to bottom.
