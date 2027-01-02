---
title: Functions & Lambdas
description: Named functions and lambdas, with default values, named arguments, parameters that unpack their arguments, and trailing callbacks.
---

A function is a named piece of code. A lambda is a function without a name.
Both are called the same way and take the same kinds of parameters, and either
one can be passed to another function.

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
for a lambda bound to a name. A lambda passed to another function gets its
parameter types from there, so `Iter.map(prices, fn n -> n * 2)` needs none.
([`Iter.map`](/reference/iter/#itermap) calls a function on each item of a
list.)

A lambda is a value. You can bind it to a name, pass it to a function, or
return it from one.

Named functions are values too. After `f = add`, the call `f(3, 4)` works
the same as `add(3, 4)`. To pass a function that already does what you want,
pass its name: `Iter.map(words, String.length)`.

## No function overloads

Two functions in the same scope can't have the same name. Nomi never picks
between functions by the types of the arguments, so this is an error:

```nomi-run error
fn main()
    dbg label("Ada")
end

fn label(name: String) -> String
    name
end

fn label(id: Int) -> String
    "#${id}"
end
```
<!-- expect
main.nomi:9:4: 'label' is already defined in this scope as a function
main.nomi:9:4: help: pick a different name
main.nomi:5:4: note: 'label' is first defined here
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
`y = 10` makes `y` an `Int`.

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
  bound to a name. Passing `greet` where a one-argument function is wanted
  fills the default too: `["Ada", "Lin"] |> Iter.map(greet)`.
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
- Only a declared function, or a lambda bound to a name, has parameter names. A parameter or field of function type has
  none: `f("a", port: 1)` through one is `no parameter named 'port'`.
- A variant's payload is positional: `Some(value: 1)` is an error.

Spec: [Named Arguments](/spec/functions-and-closures/#named-arguments).

</div>

## Destructuring parameters

```nomi-run
fn main()
    dbg distance((2, 3), (10, 9))
end

fn distance((x1, y1): (Int, Int), (x2, y2): (Int, Int)) -> Int
    Int.abs(x2 - x1) + Int.abs(y2 - y1)
end
```
<!-- expect
dbg line 2: distance((2, 3), (10, 9)) = 14
-->

A parameter can be a pattern instead of a plain name. The pattern takes the
argument apart as the function is called. Here each argument is a pair, a
[tuple](/structs-enums-distinct/#tuples) of two values written `(2, 3)`, and
the pattern names both. The type goes after the pattern, as it does after a
name.

A parameter's pattern must match every possible value of its type. When a value
can have several shapes, take a plain name and use `case` in the body.

[Structs, Enums, Distinct Types](/structs-enums-distinct/) has patterns for the
types you declare, which also work as parameters. There the pattern names its
type, as in `fn area(Size{width:, height:}) -> Int`, so you don't write the
type again.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A pattern that can fail is
  ``refutable pattern in parameter; bind the parameter and use a `case` in the body``.
- A type name alone is a pattern that binds nothing, so
  `fn health(Request) -> Response` takes a `Request` it never reads.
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
goes to `f` the same way.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

The skip happens only when the last parameter takes a function and the skipped
one does not. When both take functions, the arguments fill the parameters in
order. An argument that is not a function always fills the parameter it is
written at.

Spec: [Lambdas at Call Sites](/spec/functions-and-closures/#lambdas-at-call-sites).

</div>

## Unwritten code

```nomi-run error
fn main()
    dbg word_count("go north now")
end

fn word_count(text: String) -> Int
    todo "split the text at spaces"
end
```
<!-- expect
todo reached at main.nomi:6: split the text at spaces
-->

`todo` marks a body or a value you haven't written yet. It fits any type, so
the rest of the program still checks and runs.

If the program reaches it, the program stops with the message above. The editor
shows each `todo` as a warning, and `nomi build` refuses a program that still
has one.

## Code that cannot be reached

```nomi-run
fn main()
    dbg seat(4)
    dbg seat(7)
end

fn seat(row: Int) -> String
    case Int.modulo(row, 2)
        0 -> "window"
        1 -> "aisle"
        _ -> unreachable "a whole number modulo 2 is 0 or 1"
    end
end
```
<!-- expect
dbg line 2: seat(4) = "window"
dbg line 3: seat(7) = "aisle"
-->

`unreachable` marks a place your own code guarantees it never gets to, and
its reason says why. Like `todo`, it fits any type. Unlike `todo`, it is
finished code: `nomi build` accepts it. If the program does reach it, the
guarantee was wrong, and the program stops with the reason.

Use it only for what the program itself makes true, as here, where
`Int.modulo(row, 2)` is always 0 or 1. Input a user typed makes no such promise, so handle that case. When the
guarantee is that one call succeeds, write `must` in front of the call
instead: `must String.to_int("7")`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The reason is required and is a plain string literal. A bare
  `unreachable` is `` `unreachable` needs a reason ``.
- It counts as an exit: a statement after it is
  ``unreachable code after `unreachable` ``.
- `todo` is different: code after it stays legal, and a body holding one may
  leave its parameters unread.
- `todo` can still be a name: `fn save(todo: Todo)` works. Inside it, write
  the placeholder with a reason.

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
