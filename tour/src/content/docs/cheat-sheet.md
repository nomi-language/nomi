---
title: Nomi cheat sheet
description: The rules of Nomi most often written wrong, each with a checked example.
---

Nomi is a statically typed language where every value is immutable. This page
holds the rules most often written wrong by someone coming from Rust, Go,
Elixir, TypeScript or Python, the most frequent first. The compiler checks
every example. The full rules are in the
[specification](/spec/), and the idiom is in
[Writing Nomi](/writing/).

## Written wrong most often

| Not | But |
|---|---|
| `s.trim()`, `xs.map(f)` | `String.trim(s)`, `Iter.map(xs, f)`: there are no method calls |
| `to_string(n)` | `Int.to_string(n)`, or `"${n}"` |
| `List.map(xs, f)` | `Iter.map(xs, f)`, lazy until `Iter.to_list` |
| `for x in xs`, `while c` | `Iter.each(xs, fn x -> ..)`, `Iter.reduce`, recursion, `Iter.loop` |
| `xs[0]`, `m[key]` | `List.first(xs)`, `Iter.get(xs, i)`, `Map.get(m, key)`: each an `Option` |
| `t.0` | `t.first`, `t.second` |
| `let x = 1`, `x += 1`, `;` | `x = 1`, `x = x + 1`, a newline |
| `if c then x = 2` | `x = if c then 2 else x`. In a branch or a lambda, `x = 2` binds a new `x`, and the outer one keeps its value. |
| `p.x = 5` | `{..p, x: 5}`, a new struct |
| `c ? a : b`, `&&`, `\|\|`, `!a` | `if c then a else b`, `and`, `or`, `not a` |
| `a % b` | `Int.remainder(a, b)` |
| `a / b` with any `b: Int` | `/` after `if b == 0 then return ..`, or with a `NonZeroInt` |
| `c = Red` | `Color.Red`, or `.Red` where a `Color` is expected. Only `Some`, `None`, `Ok`, `Err`, `True` and `False` stand alone. |
| `parse(s)?`, `x.unwrap()` | `try parse(s)`, `must x` |
| `fn valid(..) -> Bool` | `fn valid?(..) -> Bool`. A `Bool` function ends in `?`, a `Bool` value may, nothing else does. |
| Two functions of one name | One function with a `case`, or an interface |
| `impl Point` with its functions | The functions in `Point`'s own body, before its `end` |
| A value left on a line | `_ = f()`. Only a `Unit` result is dropped silently. |

- An unused binding, parameter or import is an error. `_name` marks a binding
  or parameter as unused on purpose.
- The prelude's names (`Option`, `List`, `Iter`, `Map`, `String`, ...) need no
  import, and importing one is an error. Most others do:
  `import std::calendar.Date`, `import std::tasks.Task`.

```nomi-run
test "values never change"
    limit = 10
    label = if limit > 5 then "high" else "low"
    total = Iter.reduce([1, 2, 3], 0, fn sum, n -> sum + n)

    assert label == "high"
    assert total == 6
    assert List.first(["a", "b"]) == Some("a")
end
```
<!-- expect
ok values never change
test result: ok. 1 passed, 0 failed
-->

## Calls

- A function is called through its owner, and `x.name` only reads a field:
  - a type: `String.trim(s)`, `Map.get(m, k)`, `Shape.area(shape)`;
  - an interface: `Display.to_string(x)`, or `T.to_string(x)` for a bounded
    type parameter;
  - a file, for its file-level functions: `io.print(x)`.
- A file's name does not reach a type's functions: `duration.seconds(1)` is an
  error, and `Duration.seconds(1)` is the call.
- An owner is a name, never a type with arguments. The type argument goes on
  the call, `FromJson.from_json<List<String>>(json)`, or the result is
  annotated.
- `value as Type` checks the value against the type where no annotation can
  stand, as in `[] as List<String>`. It converts nothing: with `x: Int`,
  `x as Float` is an error, and `Int.to_float(x)` converts.

## Bindings and functions

- Code is never in braces. A function, an `if` branch, a `case`, a lambda, a
  struct or a test is a header line, the body on the lines below, and `end`.
  An empty body is one line: `fn noop() end`.
- A newline ends a statement. A line that starts with `|>`, `and`, `or`, `is`,
  `in`, `where` or a comparison continues the line above. An arithmetic
  operator does not: it goes at the end of the line above.
- `begin`, statements and `end` is a block expression.
- A binding may have a type: `total: Int = 0`.
- A named function writes its parameter types and any return type other than
  `Unit`. Its body's last expression is its result. `return` is for an early
  exit.
- A parameter with a default may leave out its type when the default tells it:
  `fn search(query: String, limit = 10)`. An argument may name its parameter:
  `search("a", limit: 5)`.
- A parameter the body never reads may be written as its type alone:
  `fn health(Request) -> Response`.
- A lambda is `fn x -> expr` on one line, or `fn x, y ->` with the body on the
  lines below and `end`. Its parameters are inferred from where it is passed.
  A lambda bound to a name needs annotated parameters: `fn n: Int -> n * 2`.
- `once name = expr` is the only file-level value computed by code: once, on
  first use. ``embed site `static` `` is a file-level `embed.Files` with the
  files under `static/` at compile time.

```nomi-run
fn area(width: Int, height: Int = 1) -> Int
    width * height
end

once limit = 3

test "bindings and functions"
    x = 2
    x = x + 1
    double = fn n: Int -> n * 2

    assert area(x, height: 4) == 12
    assert area(5) == 5
    assert double(limit) == 6
end
```
<!-- expect
ok bindings and functions
test result: ok. 1 passed, 0 failed
-->

## Branching

- `if` and `case` are expressions. `if c then` at a line's end takes the lines
  below to `else` or `end`, and an `else if c then` chain shares one `end`.
  Anything after `then` on its line makes an inline `if` with no `end`. In a
  pipe an inline `if` takes parentheses: `(if c then a else b) |> f()`.
- An `if` without `else` is a statement: its branch is `Unit`, leaves (`return`,
  `try`) or ends in `assert` or `dbg`. For a value, write both branches:
  `if n > 0 then Some(n) else None`.
- `case x`, one arm per line, then `end`. An arm is `pattern -> expr`, or
  `pattern ->` at the line's end with its statements below. Arms must cover
  every shape, and none may be dead. A guard is `when`: `Some(n) when n > 0 ->
  ...`. `case` alone on its line takes conditions as arms: `n < 0 -> ...`.
- A name in a pattern binds a new variable; it never compares. Compare in a
  guard: `c when c == expected -> ...`.
- A struct pattern names each field or ends in `..`: `User{name:, ..}`.
  `[first, ..rest]` takes apart a list. Two patterns share an arm with `or`.
- `x is Pattern` is a `Bool`.
- The branches of an `if` or `case` have one type. Two types that implement one
  interface join as it only where an annotation, a parameter or a declared
  result names it: `shape: Shape = if round then Circle{r: 1.0} else
  Square{side: 2.0}`.

## Errors and absence

- There are no exceptions. A function that can fail returns `Option<T>`
  (`Some(v)`, `None`) or `Result<T, E>` (`Ok(v)`, `Err(e)`).
- `try x` returns an `Err` or `None` from the innermost function, lambda or
  test, as `return` does, and `must x` traps on one. Nothing catches a trap in
  its own task. `main` may return a `Result`.
- `Some(x) = opt else return 0` binds or leaves, and `if Some(x) = opt then ..`
  binds for a branch. A pattern that can fail is an error without one of them.
- In a pipe, `try` goes in front of the stage that can fail: `text |> try
  parse() |> connect(timeout)`.
- When the `Err`'s type is not the function's declared error type, `try`
  applies the declared type's `From` impl, `impl From<DbError> for ApiError`.
  There is no `Into` and no chaining, and a lambda with no declared result does
  not convert. Without an impl, write `|> try Result.map_err(...)`.
- An `Option<T>` field reads a JSON key left out and one set to `null` as
  `None`. std::presence's `Presence<Option<T>>` tells them apart:
  `Presence.Absent`, `Presence.Present(None)`, `Presence.Present(Some(v))`.

```nomi-run
import
    std::json.Json
    std::presence.Presence
end

fn parse_age(text: String) -> Result<Int, String>
    age = String.to_int(text) |> try Option.to_result("not a number: ${text}")

    if age < 0 then
        Err("negative: ${age}")
    else
        Ok(age)
    end
end

enum DbError
    Closed
end

enum ApiError
    Database DbError
end

impl From<DbError> for ApiError
    fn from(e: DbError) -> ApiError
        ApiError.Database(e)
    end
end

fn count() -> Result<Int, DbError>
    Err(.Closed)
end

fn handler() -> Result<Int, ApiError>
    n = try count()
    Ok(n)
end

fn describe(age: Option<Int>) -> String
    case age
        Some(n) when n >= 18 -> "adult"
        Some(_)              -> "minor"
        None                 -> "unknown"
    end
end

test "branching and errors"
    assert parse_age("41") == Ok(41)
    assert parse_age("x") == Err("not a number: x")
    assert handler() == Err(ApiError.Database(.Closed))
    assert describe(Some(12)) == "minor"
    assert (if 12 > 18 then Some("adult") else None) == None
    assert must String.to_int("7") == 7
    assert Some(1) is Some(_)

    patch = must Json.decode_as<{due: Presence<Option<Int>>}>(`{"due": null}`)
    assert patch.due == Presence.Present(None)
    assert Presence.with_default(patch.due, Some(5)) == None
end
```
<!-- expect
ok branching and errors
test result: ok. 1 passed, 0 failed
-->

## Literals

- Braces and brackets hold data only. In `{`, the first entry decides: `name:`
  is a struct, `key =>` a map. `{}` is the empty map.
- A struct is its name and its fields, `Point{x: 1}`, and a variant
  `Shape.Circle{radius: 1.0}`. Where the type is expected the name can be left
  out: `{x: 1}`, `.Circle{radius: 1.0}`. A brace with no expected type is an
  anonymous struct.
- `[1, 2]` is the `List`, `Vector` or `Set` its position expects, and a `List`
  where nothing fixes it. `Vector[1, 2]` and `Set[1, 2]` name the other two.
  `List[...]` and `Map{...}` are errors.
- In an update, `old` is the field's current value and `..` the rest of it:
  `{..user, visits: old + 1}`, `{..user, address: {.., city: "NYC"}}`.
- A field or named argument whose value is a binding of its own name keeps its
  colon: `Point{x:, y:}`, `Response.json(body, status:)`. `Point{x}` is an
  error.
- A tuple is parentheses with a comma inside, `(a, b)`. As a call's one
  argument it keeps its own: `f((a, b))`. A function type that takes one tuple
  is `((A, B)) -> C`.
- Strings interpolate with `${...}`; a backtick string is raw.
- A type name before a string is a typed literal, checked when the program
  compiles: `Date"2026-05-04"` is a `Date`, ``Regex`\d+` `` a `Regex`. With a
  slot, `Date"2026-${m}-04"` is built at run time and is a `Result`. A `Url` is
  checked with slots too, each escaped, and is always a `Url`. Where a `Url` is
  expected the tag can be left out: `u: Url = "https://x.org/"`.
- A number literal takes the type its position expects. A value never converts.
- `1.50d` is a `Decimal`, and `15%` is `0.15d`, or a `Float` where one
  is expected. `+`, `-` and `*` are exact, and `/` rounds to 34 significant
  digits. `Decimal.divide(a, b, 2, .HalfEven)`
  names a scale.
- `/` on two `Int`s truncates toward zero. `Int.remainder(-7, 3)` is `-1`, and
  `Int.modulo(-7, 3)` is `2`.
- The constants are `True`, `False`, `None` and `Unit`. There is no `null`.

```nomi-run
struct Point
    x: Int
    y: Int = 0
end

test "literals"
    point = Point{x: 1}
    moved = {..point, y: 5}
    (count, name) = (2, "Ada")
    pair = (2, "Ada")

    assert moved == Point{x: 1, y: 5}
    assert {..moved, y: old + 1} == Point{x: 1, y: 6}
    assert {"a" => 1, "b" => 2} == {"b" => 2, "a" => 1}
    assert "${name} has ${count}" == "Ada has 2"
    assert pair.second == name
    assert Int.to_decimal(1999) * 1% == 19.99
    assert Decimal.remainder(-7.5d, 2d) == -1.5d
    assert `a\n` == "a\\n"
    assert [first, ..rest] = [1, 2, 3]
    assert first == 1 and rest == [2, 3]

    tags: Set<String> = ["a", "b"]
    assert tags == Set["b", "a"]
    assert ["a", ..others] = tags
    assert others == Set["b"]
end
```
<!-- expect
ok literals
test result: ok. 1 passed, 0 failed
-->

## Iteration and pipes

- `x |> f(a)` is `f(x, a)`. Chained calls are written as a pipe, where `dbg` is
  only a stage: `|> dbg`.
- Every collection is an `Iter`, and the algorithms are `Iter`'s functions. One
  container's own stay on its type: `List.first`, `Map.get`, `Set.union`. A
  `String` is no `Iter`: walk `String.graphemes(s)`. Nor is an `Option`.
- `Iter.map` and `Iter.filter` are lazy. `Iter.to_list`, `to_vector`, `to_set`,
  `to_map` and `String.join` collect.
- A fold's starting value comes before its callback, and the accumulator is the
  callback's first parameter: `Iter.reduce(xs, 0, fn acc, x -> acc + x)`.
- A callback is a function's name, as in `Iter.map(xs, String.length)`, or a
  lambda. There is no `.field` or `&` shorthand.
- `Iter.loop(start, fn state -> ...)` runs until a `break`. Tail calls run in
  constant stack.

```nomi-run
test "iteration and pipes"
    evens =
        1..=10
        |> Iter.filter(fn n -> Int.remainder(n, 2) == 0)
        |> Iter.map(fn n -> n * 10)
        |> Iter.to_list()

    assert evens == [20, 40, 60, 80, 100]
    assert Iter.reduce(evens, 0, fn acc, n -> acc + n) == 300
    assert List.first(evens) == Some(20)
    assert ["b", "a"] |> Iter.sort() |> String.join(", ") == "a, b"
    assert Iter.map_reduce([1, 2], 0, fn total, n -> (total + n, total)) == (3, [0, 1])
end
```
<!-- expect
ok iteration and pipes
test result: ok. 1 passed, 0 failed
-->

## Types

- A struct's fields, an enum's variants and an interface's functions are one per
  line, with no commas or `|`. Every type but a `typealias` ends with `end`.
- A type's functions go in its body, after the fields or variants.
  `impl Interface for Type` holds an interface's functions.
- An interface declares only functions and extends no other interface. A
  function parameter or a list may have an interface as its type:
  `fn label(value: Named)`. A type parameter is for a type that comes back:
  `fn larger<T>(a: T, b: T) -> T where T: Comparable`.
- A field with a default may leave out its type when the default tells it:
  `misses = 0`. An empty collection, `None` or a `.Variant` needs the type:
  `guessed: Set<String> = []`.
- `==` works on every struct and enum. Ordering takes
  `derive Comparable for T`.
- `type UserId Int end` is a distinct type: `UserId(5)` builds one, and the
  pattern `UserId(n)` opens it.
- `subtype Port Int` with `when fn p -> p >= 1` below it, then `end`, is still
  an `Int`. A literal is checked when compiling; another `Int` needs
  `Port.option_from(n)` or the pattern `Port(p)`.
- A check narrows: after `if d == 0 then return ..`, `d` is a `NonZeroInt`, as
  `/` needs, and each `d` in `1..=n` is one too. A count, as in
  `Iter.take(xs, n)`, is a `NonNegativeInt`.
- A `List<Dog>` passes where a `List<Speak>` is expected. Two list elements or
  two branches must have one type, unless an interface is written as the type.

```nomi-run
import std::json.{FromJson, Json}

enum Shape
    Circle {radius: Float}
    Square {side: Float}

    fn area(shape: Shape) -> Float
        case shape
            .Circle{radius:} -> 3.0 * radius * radius
            .Square{side:}   -> side * side
        end
    end
end

derive Equatable for Shape

interface Named
    fn name(value: self) -> String
end

impl Named for Shape
    fn name(shape: Shape) -> String
        case shape
            .Circle{..} -> "circle"
            .Square{..} -> "square"
        end
    end
end

type UserId Int end

fn label(value: Named) -> String
    "a ${Named.name(value)}"
end

test "types and calls"
    shape = Shape.Square{side: 2.0}
    UserId(id) = UserId(7)

    assert Shape.area(shape) == 4.0
    assert Named.name(shape) == "square"
    assert label(shape) == "a square"
    assert shape == .Square{side: 2.0}
    assert id == 7
    assert Int.to_string(42) == "42"

    assert Ok(json) = Json.decode("[\"a\", \"b\"]")
    assert FromJson.from_json<List<String>>(json) == Ok(["a", "b"])
end
```
<!-- expect
ok types and calls
test result: ok. 1 passed, 0 failed
-->

## Modules and imports

- A file is a module, the unit of import. A package is the tree under a
  `nomi.toml`, and its files see each other's declarations. `pub` opens one to
  other packages, `private` keeps it to its file, and `opaque` keeps a type's
  inside to its file.
- Imports name files by path, with `::` and never `/`: `import std::io`, then
  `io.print(x)`. Braces bring in names: `import std::io.{self, Writer}`.
  Several imports group under `import` alone on its line, one per line, then
  `end`.
- A file import binds the path's last segment: after `import db::posts` the call
  is `posts.find(1)`, and `db::posts.find(1)` is an error. After `import db`, a
  directory, it is `db::posts.find(1)`.
- Two imports of one short name are an error. Import what is above them and
  write the paths.
- `impl Interface for Type` needs the interface, the type or both to be the
  package's own.

```nomi-run
// FILE: shapes.nomi
struct Box
    side: Int
end

fn area(box: Box) -> Int
    box.side * box.side
end

// FILE: geo/shapes.nomi
fn area(radius: Int) -> Int
    3 * radius * radius
end

// FILE: main.nomi
import
    std::io
    demo
    geo
end

fn main()
    // Two files are `shapes`, so each is reached through its directory.
    // The package's own name is its root directory.
    io.print(demo::shapes.area(demo::shapes.Box{side: 3}))
    io.print(geo::shapes.area(2))
end

// FILE: nomi.toml
[package]
name = "demo"
entry_points = ["main"]
```
<!-- expect
9
12
-->

## App fields and tests

- A program's configuration and dependencies are one `App` struct. The entry
  file's `fn boot(startup: Startup) -> Result<App, E>` builds it, and an `Err`
  stops the program before `main`.
- Read a field as `App.field`. `with App.field = value` replaces one until its
  block ends. A closure keeps the fields in force where it is made.
- `test "name"` blocks sit beside the code. `assert` checks a `Bool`, `Some` or
  `Ok`, or a pattern; `refute` the opposite. `nomi test` runs them.
- A `group` holds at most one `clock`, `boot` and `setup`, in that order, then
  its tests, and each test runs them afresh. Groups do not nest. A test binds
  the setup value with a pattern: `test "loads rows", db`.
  `clock Clock.Virtual` makes waits instant.

```nomi-run
import
    std::io
    std::tasks.Task
end

struct App
    greeting: String
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{greeting: Map.get(Startup.env(startup), "GREETING") |> Option.with_default("hello")})
end

fn main()
    io.print(greet("Ada"))
end

fn greet(name: String) -> String
    "${App.greeting}, ${name}"
end

group "greetings"
    boot boot(Startup.new(env: {"GREETING" => "hi"}))

    test "app fields"
        assert greet("Ada") == "hi, Ada"
        with App.greeting = "hey"
        assert greet("Ada") == "hey, Ada"
    end

    test "tasks"
        n =
            concurrent scope
                sum(scope, 20, 22)
            end

        assert n == 42
    end
end

fn sum(scope: ConcurrentScope, a: Int, b: Int) -> Int
    x = Task.spawn(scope, fn -> a)
    y = Task.spawn(scope, fn -> b)
    Task.await(x) + Task.await(y)
end
```
<!-- expect
hello, Ada
ok greetings / app fields
ok greetings / tasks
test result: ok. 2 passed, 0 failed
-->

## Concurrency and effects

- No function is marked `async`. `concurrent scope` ... `end` binds a
  `ConcurrentScope` and waits for its tasks. `Task.spawn(scope, fn -> ...)`
  starts one. Await or cancel each; `_ = Task.spawn(...)` is for a body that
  returns `Unit`.
- `Task.map(xs, f, max_running: 8)` runs `f` over a list in tasks, lazily and in
  order. `Task.map_ok` stops at the first `Err`. `Task.with_timeout(d, f)` is a
  `Result` whose `Err` is `TimedOut`.
- Shared state is an `Actor`, whose functions return a `Result`.
- Work that outlives the call goes on the program's scope,
  `Startup.scope(startup)` in `boot`. `Task.every(d, f)` repeats it. Nothing
  restarts a task that traps.
- The compiler knows which functions have effects. `[effects.self]` in
  `nomi.toml` lists those your code may have, and any other is a compile error.

```nomi-run
import
    std::actors.Actor
    std::duration.Duration
    std::tasks.Task
end

test "concurrency"
    squares = [1, 2, 3] |> Task.map(fn n -> n * n, max_running: 2) |> Iter.to_list()
    checked = Task.map_ok([1, 2, 3], fn n -> if n < 3 then Ok(n) else Err("too big"))
    timed = Task.with_timeout(Duration.seconds(5), fn -> "done")

    hits =
        concurrent scope
            counter = Actor.new(scope, 0)
            try Actor.update(counter, fn n -> n + 1)
            try Actor.get(counter, fn n -> n)
        end

    assert squares == [1, 4, 9]
    assert checked == Err("too big")
    assert timed == Ok("done")
    assert hits == 1
end
```
<!-- expect
ok concurrency
test result: ok. 1 passed, 0 failed
-->

## Resources

- A resource is closed by a `defer` on the line after it is opened, which runs
  when its block ends: `r = try fs.open(path)`, then
  `defer Reader.close_quietly(r)`. An opened resource with no deferred release is
  a compile error.
- A writer's success path ends with `try Writer.close(w)`, which commits and
  reports a failed close. `defer Writer.discard(w)` above it drops the output on
  an `Err` or a trap.
- A function that returns the resource it opened releases it with
  `defer on error`, which runs only if the function then fails.

## HTML and dates

- std::html's `Html"..."` is a template the compiler checks, and each `${...}` is
  escaped for where it stands. On one line, quote attributes with `'`:
  `Html"<b class='x'>${n}</b>"`. Several lines go in `Html"""..."""`.
  `${if c then Some(Html"...") else None}` shows a part or nothing.
- Dates for people take a locale, not a `strftime` pattern:
  `DateTime.format_fields(at, locale, DateTimeFields"yMMMd")` names the fields,
  and the locale gives the order and words. `DateTime.format(at, locale, date:
  .Long, time: .Short)` takes a style.
- `DateTimePattern` with `DateTime.to_string_with` writes fixed numeric text for
  file names and logs.
- In `en-US`, U+202F, a narrow no-break space, stands before `AM` and `PM`; a
  test writes it as `\u{202f}`.

```nomi-run
import std::calendar.{DateTime, DateTimeFields, DateTimePattern}

test "dates"
    at = DateTime"2026-01-05T15:04:00-05:00[America/New_York]"
    en = Locale"en-US"

    assert DateTime.format_fields(at, en, DateTimeFields"yMMMd") == "Jan 5, 2026"
    assert DateTime.format_fields(at, en, DateTimeFields"yMMMdjmm") == "Jan 5, 2026, 3:04\u{202f}PM"
    assert DateTime.format(at, en, date: .Long, time: .Short) == "January 5, 2026, 3:04\u{202f}PM"
    assert DateTime.to_string_with(at, DateTimePattern"yyyy-MM-dd HH:mm") == "2026-01-05 15:04"
end
```
<!-- expect
ok dates
test result: ok. 1 passed, 0 failed
-->
