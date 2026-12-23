---
title: Coming from Python
description: What carries over from Python to Nomi, what differs, and the same program written in both.
---

Much of Python carries over: readable code with little punctuation, named
arguments and defaults, first-class functions, tuples you unpack, and string
interpolation. What differs most: every type is checked before the program
runs, values never change, a block ends with `end` rather than with its
indentation, and a failure is a value the function returns rather than an
exception it raises.

The [cheat sheet](/cheat-sheet/) lists the rules in one place.

## Will trip you up

| Python | Nomi |
|---|---|
| `x = 1`, then `x += 1` | `x = 1`, then `x = x + 1`. Values are immutable; the name is bound again. |
| `s.strip()`, `len(xs)` | `String.trim(s)`, `List.length(xs)`: functions are called through their owner |
| `class User:` with `self.name` | `struct User` with a `name: String` field, read as `user.name`; behavior goes in its body, after the fields |
| `None` | `None`, but only in an `Option<T>`: a value that may be missing says so in its type |
| `raise ValueError(..)`, `try:` | Return `Result<T, E>`; `try` in front of a call passes an `Err` up, with no `except` |
| `if xs:` on any value | `if` takes a `Bool`: `if not Iter.empty?(xs)`, `if count > 0` |
| `match`, which does nothing when no case matches | `case`, which must cover every value; the checker rejects one that does not |
| `pair[0]` | `pair.first`, `pair.second`, ...: a tuple's items are read by name |
| `1 / 2` is `0.5`; `-7 // 2` is `-4`; `-7 % 3` is `2` | `/` on two `Int`s truncates toward zero: `1 / 2` is `0` and `-7 / 2` is `-3`. Convert an operand with `Int.to_float` for a `Float` result. Nomi has no `%` operator: `Int.floor_div` and `Int.modulo` are Python's `//` and `%`, so `Int.modulo(-7, 3)` is `2`, and `Int.remainder(-7, 3)` is `-1`, with the sign of its left operand. The divisor must be a `NonZeroInt`: a literal other than 0 is one, and so is `d` after `if d == 0 then return ..`. |
| `float(n)`, `int(s)` | `Int.to_float(n)`, `String.to_int(s)`, which returns an `Option`. Nomi's `x as T` converts nothing: it only states a type the value already fits (`[] as List<String>`). |
| `with open(path) as f:` | `defer Reader.close_quietly(r)` on the line after opening; the checker requires it for a resource |
| `for x in xs:`, `while` | `Iter.each`, a fold, recursion, or `Iter.loop` |
| Duck typing, or a `Protocol` any class of that shape satisfies | An `interface`, and a type implements one by saying so: `impl Speak for Dog` |
| `asyncio.gather(f(), g())`, `async def`, `await` | `Task.spawn(scope, f)` and `Task.await` inside `concurrent scope` ... `end`. No function is marked `async`. |
| `asyncio.wait_for(f(), timeout)`, or `asyncio.wait` with `FIRST_COMPLETED` | `timer.with_timeout(timeout, fn -> ..)`, `Err(TimedOut)` when the time runs out, and `Task.map(xs, f, max_running: 8, ordered: False) \|> Iter.first()`, the first call to finish. Both cancel what is still running and wait for it to stop. |
| `while True:` with `await asyncio.sleep(d)` after the work | `timer.every(d, fn -> ..)`, which waits `d` after each run. It repeats until the program shuts down or its task is canceled. |
| A `create_app()` factory that sets `app.config` and calls `db.init_app(app)` | `fn boot(startup: Startup) -> Result<App, String>` builds an `App` struct before `main` runs, and any function reads a field as `App.db`. A test replaces one with `with App.db = ..`. See [App Fields](/app-fields/). |

## Spelled differently

| Python | Nomi |
|---|---|
| `def area(w, h=1):` | `fn area(width: Int, height = 1) -> Int`, the body below and `end`: a parameter without a default writes its type |
| `[f(x) for x in xs if p(x)]` | `xs \|> Iter.filter(p) \|> Iter.map(f) \|> Iter.to_list()` |
| `{"a": 1}`, `{1, 2}` | `{"a" => 1}`, `Set[1, 2]` |
| `(a, b)`, `a, b = pair` | `(a, b)`, `(a, b) = pair` |
| `f"{name} has {n}"` | `"${name} has ${n}"` |
| `Decimal("1.50")` | `1.50d`, a `Decimal` literal. `+`, `-` and `*` are exact. `/` returns an exact quotient when it ends and otherwise rounds to 34 significant digits, half-even, where Python's default context keeps 28. `Decimal.divide(a, b, 2, RoundingMode.HalfEven)` rounds to a scale you name. See [Exact arithmetic with `Decimal`](/scalars-and-strings/#exact-arithmetic-with-decimal). |
| `import json`, `from db.posts import find` | `import std::json`, `import db::posts.{find}` |
| `_helper`, private by convention | `private fn helper`, which the compiler keeps to its file. An unmarked declaration is seen by every file of its package, and `pub` opens one to other packages |
| `def test_x():` with pytest | `test "name"` ... `end` beside the code |
| `@app.get("/users/<int:id>")` in Flask | `Route.to_with("GET /users/{id}", show)` with `fn show(Request, user: {id: Int}) -> Response`. The handler gets `user.id` already parsed, `/users/ann` gets a 404, and the pattern is checked when the program is. See [HTTP](/http/#handlers-and-routes) and [Frontends](/frontends/). |

Statements end at a newline, as in Python.

## The same program

```python
def word_lengths(text: str) -> dict[str, int]:
    return {w.lower(): len(w) for w in text.split() if len(w) > 2}

def average(numbers: list[int]) -> float | None:
    if not numbers:
        return None
    return sum(numbers) / len(numbers)
```

```nomi-run
// FILE: stats.nomi
fn word_lengths(text: String) -> Map<String, Int>
    text
    |> String.words()
    |> Iter.filter(fn word -> String.length(word) > 2)
    |> Iter.map(fn word -> (String.lowercase(word), String.length(word)))
    |> Iter.to_map()
end

fn average(numbers: List<Int>) -> Option<Float>
    Iter.mean(numbers)
end

// FILE: stats_test.nomi
import stats.{average, word_lengths}

test "the same program"
    assert word_lengths("The cat sat on a Mat") == {"the" => 3, "cat" => 3, "sat" => 3, "mat" => 3}
    assert average([1, 2, 3, 4]) == Some(2.5)
    assert average([]) == None
end
```
<!-- expect
ok the same program
test result: ok. 1 passed, 0 failed
-->

The comprehension becomes a pipe that reads in the order it runs: split,
filter, map, collect. `average` says in its type that it may have no result,
so a caller cannot forget the empty case: `Iter.mean` is `None` for an empty
list.
