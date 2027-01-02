---
title: "Bindings & Expressions"
description: Values, bindings, blocks, if and case, Option and Result, and the other pieces you'll use in almost every Nomi file.
---

A Nomi program is a list of declarations, and it starts running at
`fn main`. This chapter covers the pieces you'll use in almost every file:
bindings, types, blocks, `if` and `case`, and the two types for a value that
may be missing or a call that may fail.

## A first program

```nomi-run
fn main()
    greeting = "Hello, Nomi!"
    dbg greeting
end
```
<!-- expect
dbg line 3: greeting = "Hello, Nomi!"
-->

`dbg` prints the line it is on, the expression, and the value. Then it
returns the value unchanged, so you can put it in the middle of an
expression. It works on every value, and the tour uses it throughout. It is
for looking while you work: `nomi build` refuses a program that still has a
`dbg`.

To print output for the people using your program, use
[`std::io`](/reference/io/):

```nomi-run
import std::io

fn main()
    io.print("Hello, Nomi!")
    io.inspect("Hello, Nomi!")
end
```
<!-- expect
Hello, Nomi!
"Hello, Nomi!"
-->

[`io.print`](/reference/io/#ioprint) prints a value the way a user should see
it, so a string prints without quotes.
[`io.inspect`](/reference/io/#ioinspect) prints any value in its debug form,
the form `dbg` uses, so the string has quotes.

Nomi code has one layout, which `nomi fmt` writes and editors apply when you
save. The examples here format themselves after each edit
([Formatting](/tooling/formatting/)).

## Tiny functions

```nomi-run
fn main()
    dbg double(4)
end

fn double(n: Int) -> Int
    n * 2
end
```
<!-- expect
dbg line 2: double(4) = 8
-->

A function is written `fn name(params) -> ReturnType`, its body on the
lines below, and `end`. The last expression in the body is the value the
function returns. A function with no return type written, like `main`, returns
`Unit`, the value that stands for nothing useful.

That is enough for the examples in this chapter.
[Functions & Lambdas](/functions-and-lambdas/) covers the rest.

## Comments

```nomi
//# Geometry helpers.

/// Returns the area of a rectangle.
fn area(width: Int, height: Int) -> Int
    // Rectangles multiply their sides.
    width * height
end
```

- `//` is an ordinary comment.
- `///` documents the declaration below it. Editors show it on hover.
- `//#` documents the whole file.

## Bindings

```nomi-run
fn main()
    name = "Nomi"
    port = 8080
    dbg name
    dbg port
end
```
<!-- expect
dbg line 4: name = "Nomi"
dbg line 5: port = 8080
-->

`name = expression` gives a name to a value. There is no `let`. A binding
never changes: the name stands for that one value. The left side can also be a
pattern that takes a value apart, as later chapters show.

You can bind a name that is already in use. From that line on, the name means
the new value. This is called shadowing, and it is useful when you refine a
value one step at a time:

```nomi-run
fn main()
    name = "  JANE  "
    name = String.trim(name)
    name = String.lowercase(name)
    dbg name
end
```
<!-- expect
dbg line 5: name = "jane"
-->

Each line reads the previous `name` and binds a new one. [Pipes](/pipes/)
shows how to write the same steps with no names.

Every binding must be read. In `name = "Jane"` followed by `name = "John"`,
the compiler reports that the first `name` is never read. To leave a value
unused on purpose, bind it to `_`, or to a name that starts with `_`, such as
`_unused_port`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A shadowing binding may have a different type from the one it hides. A
  function value made before the shadow keeps the value it captured.
- `_` can't be read back: using it as a value is an error. A name that
  starts with two underscores, such as `__x`, is an ordinary binding.
- The read rule covers every name a pattern binds.
- Functions and types at the top of a file can't be redeclared.

Spec: [Bindings](/spec/declarations-and-scope/#bindings),
[Shadowing and redeclaration](/spec/declarations-and-scope/#shadowing-and-redeclaration),
[Discard names](/spec/lexical-structure/#discard-names).

</div>

## Type annotations

Inside a function, Nomi works types out from the values, so most bindings have
no type written. You write types in two places.

**In every function signature.** A `fn` writes the type of each parameter, and
its return type unless it returns `Unit`. Nomi never works a signature out from
the body, so a change inside a function can't change what its callers see.

**On a binding whose own line doesn't show its type.** The usual case is an
empty collection. `[]` is a list with nothing in it, and it could hold
anything:

```nomi-run error
fn main()
    names = []
    dbg names + ["Ada"]
end
```
<!-- expect
main.nomi:2:5: binding 'names' type is not locally determined: it has unsolved type parameter(s) — add an annotation (`names: T = …`) or a type argument (`f<T>(…)`)
-->

The `dbg` line would tell the compiler that `names` holds strings. Nomi rejects
the first line anyway, so that someone reading from the top knows what `names`
is without looking ahead. An annotation says it: `names: List<String> = []`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- Every part of the type counts. `x = Ok(42)` is refused, because nothing on
  the line says what the error type is. Write
  `x: Result<Int, String> = Ok(42)`.
- A call can take its types instead, in angle brackets:
  `Ok<Int, String>(42)`.
- `as` states a type where no annotation fits, such as in the middle of an
  expression: `[] as List<String>`. It never converts a value.
- A pattern on the left follows the same rule for each name it binds:
  `(a, b) = (None, 1)` is an error at `a`.

Spec: [Annotations and local inference](/spec/type-relations/#annotations-and-local-inference),
[Locally-determined bindings and turbofish](/spec/type-relations/#locally-determined-bindings-and-turbofish).

</div>

## Blocks are expressions

```nomi-run
fn main()
    total =
        begin
            a = 10
            b = 20
            a + b
        end

    dbg total
end
```
<!-- expect
dbg line 9: total = 30
-->

A `begin` ... `end` block runs its lines and gives the value of its last
expression. Names bound inside the block, like `a` and `b`, are not visible
outside it.

Each statement is on its own line. An expression on a line before the last
must return `Unit`, as `io.print(...)` does, or be a `dbg`. Here nothing uses
the `Int` that `double(4)` returns, so the program doesn't compile:

```nomi-run error
fn main()
    double(4)
    dbg "done"
end

fn double(n: Int) -> Int
    n * 2
end
```
<!-- expect
main.nomi:2:5: non-final expression has type Int, but only Unit results can be ignored — write `_ = ...` if intentional, use `dbg ...` to inspect it, or move it to the end to return it
-->

`_ = double(4)` runs it and drops the value. A function body follows the same
rules as a block.

A long expression can go on over several lines. A line that starts with `|>`,
`and`, `or` or a comparison continues the line above. A line that starts with
`+` or `-` does not, so a long sum breaks after its operator.

Spec: [Block expressions](/spec/expressions/#block-expressions),
[Statements and the Unit rule](/spec/statements-and-control-flow/#statements-and-the-unit-rule),
[Statement ends](/spec/lexical-structure/#statement-ends).

## `if`/`else` and `case` are expressions

```nomi-run
fn main()
    dbg size(42)
    dbg fare(9)
end

fn size(n: Int) -> String
    if n > 50 then "big" else "small"
end

fn fare(age: Int) -> Int
    full = 20

    if age < 12 then
        discount = full / 2
        full - discount
    else
        full
    end
end
```
<!-- expect
dbg line 2: size(42) = "small"
dbg line 3: fare(9) = 10
-->

An `if` gives the value of the branch it takes. It has two forms. On one line,
as in `size`, it needs no `end`. With nothing after `then`, as in `fare`, each
branch is the lines below it, and `end` closes the whole `if`.

Both branches must have the same type. An `if` with no `else` gives no value,
so use it for something to do, such as
`if age < 12 then io.print("half fare")`.

`case` picks between more than two:

```nomi-run
fn main()
    dbg label(1)
    dbg range(42)
end

fn label(n: Int) -> String
    case n
        0 -> "zero"
        1 -> "one"
        _ -> "many"
    end
end

fn range(n: Int) -> String
    case
        n < 0  -> "negative"
        n < 10 -> "small"
        _      -> "large"
    end
end
```
<!-- expect
dbg line 2: label(1) = "one"
dbg line 3: range(42) = "large"
-->

`case n` compares `n` with each pattern in turn and takes the first arm that
matches. `_` matches anything. With nothing after `case`, as in `range`, it
takes the first arm whose condition is true. Use that in place of a long
`else if` chain. An arm whose `->` ends its line takes the lines below as its
body, up to the next arm.

[Pattern Matching](/pattern-matching/) covers patterns in full.

## `Option` and `Result`

Nomi has no null and no exceptions. A function whose answer may be missing
returns an [`Option`](/reference/option/), which is `Some(value)` or `None`. A
function that can fail returns a [`Result`](/reference/results/), which is
`Ok(value)` or `Err(error)`. To get at the value inside, you have to say what
happens without one:

```nomi-run
fn main()
    dbg describe("42")
    dbg describe("forty")

    dbg quarter(12)
    dbg quarter(5)

    dbg must half(10)
end

fn describe(text: String) -> String
    case String.to_int(text)
        Some(n) -> "the number ${n}"
        None    -> "not a number"
    end
end

fn half(n: Int) -> Result<Int, String>
    if Int.remainder(n, 2) == 0 then
        Ok(n / 2)
    else
        Err("${n} is odd")
    end
end

fn quarter(n: Int) -> Result<Int, String>
    h = try half(n)
    half(h)
end
```
<!-- expect
dbg line 2: describe("42") = "the number 42"
dbg line 3: describe("forty") = "not a number"
dbg line 5: quarter(12) = Ok(3)
dbg line 6: quarter(5) = Err("5 is odd")
dbg line 8: must half(10) = 5
-->

`String.to_int` returns an `Option<Int>`, since the text may not be a number.
The `case` takes the number out of `Some(n)`. `${n}` in a string puts the value
of `n` there.

`try half(n)` is the value inside the `Ok`, and on an `Err` it returns that
`Err` from `quarter` at once. `must half(10)` is the value inside too, and on
an `Err` it stops the program, so use it where a failure would be a bug.

[Pattern Matching, Option & Result](/pattern-matching/) covers them in full.

## File-level values with `once`

```nomi-run
once max_retries = 3
once timeout_ms  = 30 * 1000

fn main()
    dbg max_retries
    dbg timeout_ms
end
```
<!-- expect
dbg line 5: max_retries = 3
dbg line 6: timeout_ms = 30000
-->

`once` declares a value at the top level of a file. Its expression runs the
first time the value is used, and later uses get the saved result. Use it
for constants and configuration.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The initializer runs once even when several tasks read the value at the
  same time.
- An initializer is not a function body, so `try` and `return` written
  directly in it are errors.
- A `once` whose initializer reads itself, directly or through the
  functions it calls, is a compile error naming the chain.
- A `once` may also stand in a type's body and is read through its type:
  `Money.zero`.

Spec: [`once` Bindings](/spec/declarations-and-scope/#once-bindings).

</div>

## A first test

A test can live in the same file as the code it checks, and `nomi test` runs
it:

```nomi-run
fn double(n: Int) -> Int
    n * 2
end

test "double doubles its input"
    assert double(4) == 8
    refute double(4) == 9
end
```
<!-- expect
ok double doubles its input
test result: ok. 1 passed, 0 failed
-->

`assert` fails the test when its condition is false, and `refute` when it is
true. [Testing](/testing/) covers the rest.

## See it in action

<div class="tour-examples">
<a href="/examples/roman-numerals/"><span class="tour-example-name">Roman Numerals</span><span class="tour-example-what">Write a number in Roman numerals.</span></a>
<a href="/examples/square-root/"><span class="tour-example-name">Square Root</span><span class="tour-example-what">Find a square root without a built-in.</span></a>
<a href="/examples/bob/"><span class="tour-example-name">Bob</span><span class="tour-example-what">Answer a remark the way a teenager would.</span></a>
</div>

<a class="tour-examples-all" href="/examples/?chapter=bindings-and-expressions">Every example that uses Bindings &amp; Expressions</a>

[Functions & Lambdas](/functions-and-lambdas/) is next.
