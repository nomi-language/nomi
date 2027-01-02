---
title: Pipes
description: The `|>` operator passes a value through a series of calls, so code reads from top to bottom.
---

`x |> f()` means `f(x)`. The value on the left becomes the first argument of
the call on the right. Pipes let you write a series of calls from top to
bottom, instead of nesting them inside each other. Most Nomi code is written
this way.

## The pipe operator

```nomi-run
fn main()
    5 |> double() |> dbg

    5 |> add(3) |> dbg
end

fn double(x: Int) -> Int
    x * 2
end

fn add(x: Int, y: Int) -> Int
    x + y
end
```
<!-- expect
dbg line 2: 5 |> double() = 10
dbg line 4: 5 |> add(3) = 8
-->

When the call takes more arguments, you write the rest in the parentheses.
`5 |> add(3)` is `add(5, 3)`.

A longer pipeline puts one stage on each line:

```nomi-run
fn main()
    [1, 2, 3, 4, 5]
    |> Iter.filter(fn n -> n > 2)
    |> Iter.count()
    |> dbg
end
```
<!-- expect
dbg line 5:
  [1, 2, 3, 4, 5]
  |> Iter.filter(fn n -> n > 2)
  |> Iter.count()
  = 3
-->

`Iter.filter` keeps the items its function returns `True` for, and
`Iter.count` counts them. Written as nested calls, this is
`Iter.count(Iter.filter([1, 2, 3, 4, 5], fn n -> n > 2))`, which you read from
the inside out. The pipeline runs in the order you read it.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A stage is a call. `5 |> double` is
  ``a pipe stage is a call: write `double()` ``, since a name without
  parentheses is a function value.
- A lambda is a stage only after `then` or `tap`.
  `5 |> fn n -> n * 2` is an error that suggests `then`.
- `|> if` and `|> case` may prefix the call that computes their operand:
  `input |> case parse_id()` is `input |> parse_id() |> case`, each above the
  same arms.

Spec: [Pipes](/spec/expressions/#pipes),
[Keyword stages](/spec/expressions/#keyword-stages).

</div>

## The `then` stage

```nomi-run
fn main()
    "  ada  "
    |> String.trim()
    |> then fn name -> "Hello, ${name}!"
    |> dbg
end
```
<!-- expect
dbg line 5:
  "  ada  "
  |> String.trim()
  |> then fn name -> "Hello, ${name}!"
  = "Hello, ada!"
-->

`then` calls a lambda with the piped value and passes on what it
returns. Use it for a small step that no named function does. The
lambda's body ends at the next `|>`, so the stages after it are still part
of the pipeline.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A second parameter is an error: the stage passes one value.
- A lambda's parameter is out of scope after its body ends. Using it in a
  later stage is an error whose help says to write the body below the `->`,
  closed by `end`.

```nomi
fn main()
    total =
        [3, 4]
        |> then fn xs ->
            xs |> Iter.map(fn x -> x * 2) |> Iter.sum()
        end
        |> then fn n -> n + 1

    dbg total // 15
end
```

Spec: [The `then` stage](/spec/expressions/#the-then-stage).

</div>

## Piping into another argument

A call stage takes the piped value as its first argument. To pass it as
another argument, write a `then` stage whose lambda names the piped value:

```nomi-run
fn main()
    10
    |> then fn n -> subtract(100, n)
    |> dbg

    100
    |> then fn n -> subtract(y: 4, x: n)
    |> dbg
end

fn subtract(x: Int, y: Int) -> Int
    x - y
end
```
<!-- expect
dbg line 4:
  10
  |> then fn n -> subtract(100, n)
  = 90
dbg line 8:
  100
  |> then fn n -> subtract(y: 4, x: n)
  = 96
-->

`10 |> then fn n -> subtract(100, n)` is `subtract(100, 10)`, and
`100 |> then fn n -> subtract(y: 4, x: n)` is `subtract(100, 4)`.

## The `tap` stage

```nomi-run
import std::io

fn main()
    shout =
        "go north now"
        |> String.words()
        |> tap fn words -> io.print("got ${Iter.count(words)} words")
        |> Iter.map(String.uppercase)
        |> String.join(" ")

    io.print(shout)
end
```
<!-- expect
got 3 words
GO NORTH NOW
-->

`tap` calls a lambda with the piped value and then passes the same value on.
Use it for a side effect, such as logging. The lambda must return `Unit`. A
function works by name too: `|> tap io.print`.

If a `tap` lambda returns some other value, the compiler reports an error
and suggests `then`, because `tap` would throw that value away. To look at a
value while debugging, a bare `dbg` stage is shorter. Use `tap` for effects
the program keeps.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A `tap` body may end in `dbg`, as a `Unit` function body may.
- A `try` inside the lambda exits the lambda, so its result is a `Result` or
  `Option`, not `Unit`, and the stage is rejected.
- `try tap` is an error: `tap` passes its input on, so there is nothing for
  the `try` to propagate. Use `try then`.

Spec: [The `tap` stage](/spec/expressions/#the-tap-stage).

</div>

## The `try` stage

`try` in front of a stage takes the value out of the
[`Option` or `Result`](/tour/bindings-and-expressions/#option-and-result) the stage
gives. On a `None` or an `Err`, it returns that from the function at once:

```nomi-run
fn main()
    dbg parse("  21  ")
    dbg parse("abc")
end

fn parse(text: String) -> Option<Int>
    text
    |> String.trim()
    |> try String.to_int()
    |> then fn n -> n * 2
    |> Some()
end
```
<!-- expect
dbg line 2: parse("  21  ") = Some(42)
dbg line 3: parse("abc") = None
-->

When a `then` lambda's result is what can fail, write `try then`:
`|> try then fn n -> half(n)`.

## Other stages

`if` and `case` can take the piped value too. The value becomes the first
argument of the call in the `if`'s condition, so the first pipeline below
asks `String.contains?("Ada", "A")`. A `case` matches its arms against the
value:

```nomi-run
fn main()
    "Ada"
    |> if String.contains?("A") then
        "initialed"
    else
        "plain"
    end
    |> dbg

    Some("Ada")
    |> case
        Some(name) -> "named ${name}"
        None       -> "missing"
    end
    |> dbg
end
```
<!-- expect
dbg line 8:
  "Ada"
  |> if String.contains?("A") then
      "initialed"
  else
      "plain"
  end
  = "initialed"
dbg line 15:
  Some("Ada")
  |> case
      Some(name) -> "named ${name}"
      None       -> "missing"
  end
  = "named Ada"
-->

A stage that starts with `not` negates its result:
`names |> not Iter.empty?()` is `not Iter.empty?(names)`.

An [assertion](/tour/testing/#assertions) in front of a pipeline checks its result:

```nomi-run
test "pipeline result is true"
    assert "  Ada Lovelace  "
        |> String.trim()
        |> String.contains?("Ada")
end
```
<!-- expect
ok pipeline result is true
test result: ok. 1 passed, 0 failed
-->

`dbg` can stand between two stages as well as at the end. It prints the value
and passes it on. In a pipe it is always a stage of its own: `dbg xs |> f()` is
an error.

## See it in action

<div class="tour-examples">
<a href="/examples/word-count/"><span class="tour-example-name">Word Count</span><span class="tour-example-what">Count each word in a sentence.</span></a>
<a href="/examples/acronym/"><span class="tour-example-name">Acronym</span><span class="tour-example-what">Build an acronym from a phrase.</span></a>
<a href="/examples/high-scores/"><span class="tour-example-name">High Scores</span><span class="tour-example-what">The latest, the best and the top three.</span></a>
</div>

<a class="tour-examples-all" href="/examples/?chapter=pipes">Every example that uses Pipes</a>

[Scalars & Strings](/tour/scalars-and-strings/) is next.
