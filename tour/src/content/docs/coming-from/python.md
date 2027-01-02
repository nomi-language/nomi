---
title: Coming from Python
description: What carries over from Python to Nomi, what Nomi does not have, and the same program written in both.
---

Much of Python carries over: little punctuation, named arguments with defaults,
first-class functions, tuples you unpack, and string interpolation. What
differs most is that every type is checked before the program runs, no value
ever changes, and a failure is a value the function returns rather than an
exception. A block ends with `end`, and indentation has no meaning. Every
function is called through its owner, as in `String.trim(s)`.

The [Cheat Sheet](/cheat-sheet/) lists the rules most often written wrong, and
the [Language Tour](/tour/) teaches the language in order.

## What Nomi does not have

- **Mutation.** There is no `xs.append(x)`, `d[k] = v` or `user.age = 41`.
- **Exceptions.** There is no `raise` and no `except`.
- **Method calls, classes and inheritance.** A type is a struct or an enum,
  with functions in its body.
- **`for`, `while` and comprehensions.** `Iter` functions, recursion and
  `Iter.loop` do their work.
- **Truthiness.** `if` takes a `Bool`.
- **Decorators, `*args` and `**kwargs`.** A function takes the parameters it
  declares.
- **Python packages.** A Nomi program cannot import numpy. A library that
  needs native code carries it as WebAssembly and runs it through
  [std::wasm](/std/wasm/).

## Values and calls

| Python | Nomi |
|---|---|
| `x = 1`, then `x += 1` | `x = 1`, then `x = x + 1`, which binds the name again |
| `n = 0`, then `if c: n = 1` | `n = if c then 1 else 0`. A binding inside a branch or a lambda is a new one, and the outer name keeps its value. |
| `def area(w, h=1):` | `fn area(width: Int, height = 1) -> Int`, the body below, and `end`. A parameter with no default writes its type. |
| `s.strip()`, `len(xs)` | `String.trim(s)`, `List.length(xs)` |
| `if xs:`, `if count:` | `if not Iter.empty?(xs) then ..`, `if count > 0 then ..` |
| `f"{name} has {n}"` | `"${name} has ${n}"` |
| `1 / 2` is `0.5`; `-7 // 2` is `-4`; `-7 % 3` is `2` | `/` on two `Int`s truncates toward zero, so `1 / 2` is `0`. `Int.floor_div` and `Int.modulo` are Python's `//` and `%`. The divisor must be one the compiler knows is not zero: a literal, or `d` after `if d == 0 then return ..`. |
| `float(n)`, `int(s)` | `Int.to_float(n)`, and `String.to_int(s)`, which returns an `Option` |
| `Decimal("1.50")` | `1.50d`, a [`Decimal`](/tour/scalars-and-strings/#exact-arithmetic-with-decimal) literal: `0.1d + 0.2d == 0.3d` |
| `def is_valid(form):` | `fn valid?(form: Form) -> Bool`. A function that returns `Bool` must end in `?`, a `Bool` value may, and no other name may. |

## Errors and absence

| Python | Nomi |
|---|---|
| `None`, which any name may hold | `None`, in an `Option<T>` only. A value that may be missing says so in its type. |
| `raise ValueError(..)` | Return a `Result<T, E>`: `Err("not a number")` |
| `try:` and `except:` | `try f()` passes an `Err` up. To handle it, write `case f()`, with an arm for `Ok` and one for `Err`. |
| An exception nobody catches | `must f()` traps on an `Err` or a `None` and quotes the expression. [No Runtime Errors](/tour/runtime-failures/) lists what else can trap. |
| `with open(path) as f:` | `defer Reader.close_quietly(r)` on the line after opening. It runs when its block ends, and the compiler requires it for a resource. |

## Types and interfaces

| Python | Nomi |
|---|---|
| `@dataclass`, then `class User:` with `name: str` | `struct User` with the line `name: String`, then `end`. `User{name: "Ada"}` builds one, and `==` compares the fields. |
| `def full_name(self):` | `fn full_name(user: User) -> String` in the struct's body, called as `User.full_name(user)` |
| `dataclasses.replace(user, age=41)` | `{..user, age: 41}` |
| An `Enum`, or `Circle \| Square` | `enum Shape`, whose variants may carry data |
| `match`, which does nothing when no case matches | `case`, which must cover every value or the program does not compile |
| Duck typing, or a `Protocol` any class of that shape satisfies | An `interface`, and a type implements one by saying so: `impl Speak for Dog` |
| pydantic's `Field(ge=1, le=65535)` | `subtype Port Int` with the line `when fn p -> p >= 1 and p <= 65535`, then `end`. A literal is checked when the program compiles, and `Port.option_from(n)` checks any other value. See [Subtypes](/tour/validated-types-and-subtypes/#subtypes). |

## Collections and iteration

| Python | Nomi |
|---|---|
| `[1, 2]`, `{"a": 1}`, `{1, 2}` | `[1, 2]`, `{"a" => 1}`, `Set[1, 2]` |
| `(a, b)`, `a, b = pair`, `pair[0]` | `(a, b)`, `(a, b) = pair`, `pair.first` |
| `xs[0]`, `d[key]` | `List.first(xs)` and `Map.get(d, key)`, which return an `Option` |
| `xs.append(x)`, `d[key] = v` | `[..xs, x]`, `{..d, key => v}`, new collections |
| `[f(x) for x in xs if p(x)]` | `xs \|> Iter.filter(p) \|> Iter.map(f) \|> Iter.to_list()`. The steps are lazy, and `Iter.to_list` collects. |
| `for x in xs:`, `while` | `Iter.each(xs, fn x -> ..)`, `Iter.reduce`. A loop over no collection is recursion or [`Iter.loop`](/tour/iteration-and-loops/). |
| A generator with `yield` | `Iter.iterate`, or a [`Stream`](/tour/tasks/#values-that-arrive-over-time) that a task fills |

## Concurrency

| Python | Nomi |
|---|---|
| `async def`, `await asyncio.gather(f(), g())` | `Task.spawn(scope, f)` and `Task.await(task)` inside `concurrent scope` ... `end`. The block waits for its tasks, which run in parallel. No function is marked `async`. See [Tasks](/tour/tasks/). |
| `ThreadPoolExecutor(8).map(f, xs)` | `Task.map(xs, f, max_running: 8)`, or `Task.map_ok` to stop at the first `Err` |
| `asyncio.wait_for(f(), timeout)` | `Task.with_timeout(d, f)`, which is `Err(TimedOut)` when the time runs out and cancels the call |
| `asyncio.wait` with `FIRST_COMPLETED` | `Task.map` with `ordered: False`, then `Iter.first()`: [the first result](/tour/tasks/#the-first-result). It cancels the other calls. |
| `while True:` with `await asyncio.sleep(d)` after the work | `Task.every(d, f)`. It waits `d` after each run, so runs never overlap. |
| A module-level dict that handlers change | An `Actor` holds the value and makes one change at a time: `Actor.update(hits, fn n -> n + 1)`. See [Shared State](/tour/shared-state/). |
| Celery's `task.delay()` | A stored [job](/tour/jobs/), or `Task.spawn(App.scope, f)` for work kept in memory. See [Background Work](/tour/background-work/). |

## Setup and effects

| Python | Nomi |
|---|---|
| A `create_app()` factory that sets `app.config` | `fn boot(startup: Startup) -> Result<App, String>` builds an `App` struct before `main` runs. Any function reads a field as `App.db`, and a test replaces one with `with App.db = ..`. See [App Fields](/tour/app-fields/). |
| Flask's `@app.get("/users/<int:id>")` | `Route.to_with("GET /users/{id}", show)` with `fn show(Request, user: {id: Int}) -> Response`. As in Flask, `user.id` is already an `Int` and `/users/ann` gets a 404. The compiler checks that the pattern fits `show`. See [HTTP](/tour/http/#handlers-and-routes). |

A Python package can open a file or a socket, and nothing in its metadata says
so. The Nomi compiler follows every call, so it knows which functions reach
files, the network or the clock. `nomi.toml` can list the effects your own
code and each dependency may have, and a program with any other effect does
not compile. See [Effects](/tour/effects/).

## Tests, tools and packages

| Python | Nomi |
|---|---|
| `def test_area():` with pytest | `test "name"` ... `end`, beside the code or in a file such as `stats_test.nomi`. `assert` works as in pytest and shows both sides. See [Testing](/tour/testing/). |
| `@pytest.mark.parametrize`, a fixture | [`subtests`](/tour/testing/#subtests) over rows, and a `group` with a [`setup`](/tour/testing/#groups-and-setup) |
| `import json`, `from db.posts import find` | `import std::json`, `import db::posts.{find}` |
| `_helper`, private by convention | An unmarked name is seen by every file of its package. `private fn helper` keeps it to its file, and `pub` opens it to other packages. |
| mypy, black, pytest | `nomi check`, `nomi fmt`, `nomi test` |
| The `python` prompt | `nomi` with no arguments |
| A virtual environment to deploy | `nomi build`, which writes one executable |
| `pyproject.toml`, a lock file, PyPI | `nomi.toml`, `nomi.lock`, and `nomi add github.com/owner/name`. A package is a git repository with version tags, and there is no registry. See [Packages](/tooling/packages-and-dependencies/). |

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

The comprehension becomes a pipe that reads in the order it runs. `Iter.mean`
is `None` for an empty list, and `average` says so in its type, so a caller
has to handle that case.
