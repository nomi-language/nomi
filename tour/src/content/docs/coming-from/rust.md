---
title: Coming from Rust
description: What carries over from Rust to Nomi, what Nomi does not have, and the same program written in both.
---

Much of Rust carries over: enums with payloads, exhaustive matching, `Option`
and `Result`, generics with bounds, `derive`, and blocks that are expressions.
A trait is an `interface`. What differs most is that no value ever changes, so
values are shared freely and there is no ownership to track. Every function is
called through its owner, as in `String.trim(s)`.

The [Cheat Sheet](/cheat-sheet/) lists the rules most often written wrong, and
the [Language Tour](/tour/) teaches the language in order.

## What Nomi does not have

- **Ownership, borrows, lifetimes and `mut`.** Values are immutable, and the
  runtime manages memory.
- **Method calls.** There is no `value.method()` and no `impl Type` block.
- **`for`, `while` and `loop`.** `Iter` functions, recursion and `Iter.loop`
  do their work.
- **`async fn` and `.await`.** Any function can wait, and a task runs any
  function.
- **Associated types and supertraits.** An interface takes type parameters
  instead, and extends no other interface.
- **Macros.** A library [generates code](/tour/generating-code/) into ordinary
  files.
- **`unsafe` and a C interface.** A library that needs native code carries it
  as WebAssembly and runs it through [std::wasm](/std/wasm/).

## Values and calls

| Rust | Nomi |
|---|---|
| `let x = 1;`, `let mut x` | `x = 1`. A later `x = ...` binds the name again, as a second `let` does. A newline ends a statement. |
| `let mut n = 0; if c { n = 1 }` | `n = if c then 1 else 0`. A binding inside a branch or a lambda is a new one, and the outer name keeps its value. |
| `Point { x: p.x + 1, ..p }` | `{..p, x: old + 1}`, where `old` is the field's current value |
| `s.trim()`, `Shape::new()` | `String.trim(s)`, `Shape.new()` |
| `(1, "a")`, `t.0` | `(1, "a")`, `t.first` |
| `if c { x }` needs `x: ()`, so `c.then_some(x)` | The same rule. Write `if c then Some(x) else None`. |
| `a && b`, `!a` | `a and b`, `not a` |
| `x as f64` | `Int.to_float(x)`. Nomi's `x as T` converts nothing: it states a type the value already fits (`[] as List<String>`). |
| `a / b` panics when `b` is 0, and an `i64` can overflow | The divisor must be one the compiler knows is not zero: a literal, or `b` after `if b == 0 then return ..`. Rust's `a % b` is `Int.remainder(a, b)`. An `Int` has no size limit, so it never overflows. |
| `dec!(1.50)` from the `rust_decimal` crate | `1.50d`, a [`Decimal`](/tour/scalars-and-strings/#exact-arithmetic-with-decimal) literal: `0.1d + 0.2d == 0.3d` |
| `format!("{x}")` | `"${x}"` |
| `fn is_valid(&self) -> bool` | `fn valid?(form: Form) -> Bool`. A function that returns `Bool` must end in `?`, a `Bool` value may, and no other name may. |

## Errors and absence

| Rust | Nomi |
|---|---|
| `parse(s)?` | `try parse(s)`, the same early return written in front |
| `.unwrap()`, `.expect(..)` | `must parse(s)`, which traps and quotes the expression |
| `let Some(x) = opt else { return 0 };` | `Some(x) = opt else return 0` |
| `if let Some(x) = opt { .. }` | `if Some(x) = opt then ..` |
| `.unwrap_or(x)`, `.or(other)`, `.or_else(f)` | `Option.with_default(m, x)`, `Option.otherwise(m, other)`, `Option.or_else(m, f)` |
| `impl From<sqlx::Error> for ApiError` and `?` | `impl From<sql.Error> for ApiError`, and `try` applies it. There is no `Into`, and `try` converts once, never through a chain of impls. |
| serde's `Option<Option<T>>` for a key missing or `null` | `Presence<Option<T>>`, from [std::presence](/std/presence/) |
| `panic!`, `catch_unwind` | A trap ends its task, and nothing in that task catches it. [No Runtime Errors](/tour/runtime-failures/) lists what can trap. |
| `todo!("parse")`, `unreachable!("why")` | `todo "parse"`, `unreachable "why"` |
| `impl Drop` | `defer Reader.close_quietly(r)` on the line after opening. It runs when its block ends, and the compiler requires it for a resource. `defer on error` runs only when the function fails. |

## Types and interfaces

| Rust | Nomi |
|---|---|
| `match x { Shape::Circle { radius } => .. }` | `case x`, an arm per line such as `.Circle{radius:} -> ..`, then `end`. A guard is `when`. |
| `Point { x, .. }` in a pattern | `Point{x:, ..}`. As in Rust, the pattern names every field or ends in `..`. |
| `Shape::Circle { radius: 1 }` | `Shape.Circle{radius: 1}`, or `.Circle{radius: 1}` where a `Shape` is expected |
| `impl Shape { fn area(&self) -> i64 }` | `fn area(shape: Shape) -> Int` in the body of `enum Shape`, after the variants |
| `trait Speak { fn speak(&self); }` | `interface Speak` with `fn speak(value: self)`, and `impl Speak for Dog` as in Rust. An impl can replace a default function only when it is an `open fn`. |
| `#[derive(PartialEq, Eq, Hash, Debug)]` | Nothing: `==`, hashing and `dbg` work on every struct and enum. `derive Comparable for T` orders field by field, as `derive(PartialOrd, Ord)` does. |
| `fn f(x: &dyn Speak)`, `fn f(x: impl Speak)` | `fn f(x: Speak)`. Use a type parameter when the type comes back: `fn larger<T>(a: T, b: T) -> T where T: Comparable`. |
| `dyn Speak + Display` is refused, since only auto traits can be added | `Speak and Display` is a type, for a parameter, a field or a list's elements |
| `Vec<Dog>` into `Vec<Box<dyn Speak>>` takes a `map` | A `List<Dog>` passes where a `List<Speak>` is expected, with nothing copied. A `(Speak) -> String` passes where a `(Dog) -> String` is expected. |
| `struct UserId(i64);` | `type UserId Int end` |

A newtype with a checked constructor, `Percent::new(n) -> Option<Percent>`, is
a type of its own, so every use unwraps it. A Nomi
[`subtype`](/tour/validated-types-and-subtypes/#subtypes) keeps the check and stays
its base type: a `Percent` is an `Int`. A literal is checked when the program
compiles, and the compiler follows checks in the code. Past the `return`
below, `n` is a `Percent`.

```nomi-run
subtype Percent Int
    when fn p -> p >= 0 and p <= 100
end

fn main()
    dbg bar(70)
    dbg show(30)
end

fn bar(p: Percent) -> String
    String.repeat("#", p / 10)
end

fn show(n: Int) -> String
    if n < 0 or n > 100 then return "out of range"
    bar(n)
end
```
<!-- expect
dbg line 6: bar(70) = "#######"
dbg line 7: show(30) = "###"
-->

## Collections and iteration

| Rust | Nomi |
|---|---|
| `vec![1, 2]`, `HashMap`, `HashSet` | `[1, 2]`, `{"a" => 1}`. `[1, 2]` is a `List`, or a `Vector` or `Set` where one is expected. `Vector[1, 2]` and `Set[1, 2]` name the other two. |
| `v[i]`, `v.get(i)` | `Vector.get(v, i)`, which returns an `Option`. There is no `v[i]`. |
| `v.push(x)` | `Vector.push(v, x)` or `[..xs, x]`, a new collection |
| `v.iter().map(f).collect::<Vec<_>>()` | `xs \|> Iter.map(f) \|> Iter.to_list()`. `Iter.map` is lazy, as in Rust. |
| `for x in xs { .. }`, `while`, `loop` | `Iter.each(xs, fn x -> ..)`, `Iter.reduce`. A loop over no collection is recursion or [`Iter.loop`](/tour/iteration-and-loops/). |
| `for x in opt`, `.extend(opt)` | An `Option` is not an `Iter`. Write `Option.to_list(opt)`. |

## Concurrency

| Rust | Nomi |
|---|---|
| `std::thread::scope`, `tokio::spawn` and `.await` | `Task.spawn(scope, f)` and `Task.await(task)` inside `concurrent scope` ... `end`. The block waits for its tasks. See [Tasks](/tour/tasks/). |
| `buffered(8)`, `try_join_all` | `Task.map(xs, f, max_running: 8)` for every result, `Task.map_ok` to stop at the first `Err` |
| `tokio::time::timeout(d, f)` | `Task.with_timeout(d, f)`, which is `Err(TimedOut)` when the time runs out and cancels the call |
| `tokio::select!` over futures | `Task.map` with `ordered: False`, then `Iter.first()`: [the first result](/tour/tasks/#the-first-result). It cancels the other calls. |
| `mpsc::channel` | A [`Stream`](/tour/tasks/#values-that-arrive-over-time), whose producer is a task and whose reader uses `Iter` functions |
| `Arc<Mutex<T>>` | An `Actor` holds the value and makes one change at a time: `Actor.update(hits, fn n -> n + 1)`. See [Shared State](/tour/shared-state/). |
| A `tokio::spawn` whose handle is dropped | `Task.spawn(App.scope, f)`, on the program's scope. See [Background Work](/tour/background-work/). |

## Setup and effects

| Rust | Nomi |
|---|---|
| A state struct built in `main`, `.with_state(state)` and `State<AppState>` | `fn boot(startup: Startup) -> Result<App, String>` builds an `App` struct before `main` runs. Any function reads a field as `App.db`, and a test replaces one with `with App.db = ..`. See [App Fields](/tour/app-fields/). |
| axum's `.route("/users/{id}", get(show))` with `Path(id): Path<u64>` | `Route.to_with("GET /users/{id}", show)` with `fn show(Request, user: {id: Int}) -> Response`. `user.id` is already an `Int`, `/users/ann` gets a 404, and the compiler checks the pattern. See [HTTP](/tour/http/#handlers-and-routes). |

A crate can open a file or a socket, and nothing in `Cargo.toml` says so. The
Nomi compiler follows every call, so it knows which functions reach files, the
network or the clock. `nomi.toml` can list the effects your own code and each
dependency may have, and a program with any other effect does not compile. See
[Effects](/tour/effects/).

## Tests, tools and packages

| Rust | Nomi |
|---|---|
| `#[test] fn t()`, `#[cfg(test)] mod tests` | `test "name"` ... `end`, beside the code or in a file such as `shapes_test.nomi`. See [Testing](/tour/testing/). |
| A doc test | Lines after `//!` above a function: an [attached test](/tour/testing/#attached-tests) |
| `mod`, `use crate::db::posts` | `import db::posts`, then `posts.find(1)`. A file is a module, with no `mod` line. |
| `pub(crate)`, private by default | An unmarked name is seen by every file of its package, as `pub(crate)` is. `pub` opens it to other packages, and `private` keeps it to its file. |
| `cargo run`, `cargo check`, `cargo fmt` | `nomi run`, `nomi check`, `nomi fmt`, which has no settings |
| `cargo test` | `nomi test`. A test with no effects [is not run again](/tooling/running-tests/#unchanged-tests) until code it reaches changes. |
| `cargo build --release` | `nomi build`, which writes one executable: the Nomi VM with your compiled program |
| `Cargo.toml`, `Cargo.lock`, crates.io | `nomi.toml`, `nomi.lock`, and `nomi add github.com/owner/name`. A package is a git repository with version tags, and there is no registry. See [Packages](/tooling/packages-and-dependencies/). |

## The same program

```rust
#[derive(Debug, PartialEq)]
enum Shape {
    Circle { radius: i64 },
    Square { side: i64 },
}

impl Shape {
    fn area(&self) -> i64 {
        match self {
            Shape::Circle { radius } => 3 * radius * radius,
            Shape::Square { side } => side * side,
        }
    }
}

fn total_area(shapes: &[Shape]) -> i64 {
    shapes.iter().map(|s| s.area()).sum()
}

fn parse_square(text: &str) -> Result<Shape, String> {
    let side: i64 = text.trim().parse().map_err(|_| format!("not a number: {text}"))?;
    Ok(Shape::Square { side })
}
```

```nomi-run
// FILE: shapes.nomi
enum Shape
    Circle {radius: Int}
    Square {side: Int}

    fn area(shape: Shape) -> Int
        case shape
            .Circle{radius:} -> 3 * radius * radius
            .Square{side:}   -> side * side
        end
    end
end

fn total_area(shapes: List<Shape>) -> Int
    Iter.sum_by(shapes, Shape.area)
end

fn parse_square(text: String) -> Result<Shape, String>
    side =
        String.trim(text)
        |> String.to_int()
        |> try Option.to_result("not a number: ${text}")

    Ok(.Square{side:})
end

// FILE: shapes_test.nomi
import shapes.{Shape, parse_square, total_area}

test "the same program"
    shapes = [Shape.Circle{radius: 1}, .Square{side: 2}]

    assert total_area(shapes) == 7
    assert parse_square(" 3 ") == Ok(.Square{side: 3})
    assert parse_square("x") == Err("not a number: x")
end
```
<!-- expect
ok the same program
test result: ok. 1 passed, 0 failed
-->

`area` stands in `Shape`'s body, after the variants, and is called through the
type, which is also how `Iter.sum_by` takes it. Its first parameter is an
ordinary parameter: only an interface's function has a `self`.
