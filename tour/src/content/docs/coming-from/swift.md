---
title: Coming from Swift
description: What carries over from Swift to Nomi, what Nomi does not have, and the same program written in both.
---

Much of Swift carries over: value types, enums with associated values and an
exhaustive `switch`, optionals that must be handled, protocols a type adopts
by saying so, a leading dot for a case whose type is known, and structured
concurrency. What differs most is that every value is immutable, not only
`let` ones, and a function that `throws` returns a `Result` instead. Every
function is called through its owner, as in `String.trim(s)`.

The [Cheat Sheet](/cheat-sheet/) lists the rules most often written wrong, and
the [Language Tour](/tour/) teaches the language in order.

## What Nomi does not have

- **`var`, `mutating` and `inout`.** Every value is immutable.
- **Method calls and extensions.** There is no `value.method()`.
- **Classes and inheritance.** A type is a struct or an enum, with functions
  in its body.
- **`throws` and `catch`.** A failure is a `Result`.
- **`for` and `while`.** `Iter` functions, recursion and `Iter.loop` do their
  work.
- **`async` functions and `Sendable`.** Any function can wait, and since no
  value changes, tasks share them freely.
- **Associated types and protocol inheritance.** An interface takes type
  parameters instead, and extends no other interface.
- **Macros, property wrappers and result builders.** A library
  [generates code](/tour/generating-code/) into ordinary files.

## Values and calls

| Swift | Nomi |
|---|---|
| `let x = 1`, `var x` | `x = 1`. A later `x = ...` binds the name again. |
| `var n = 0; if c { n = 1 }` | `n = if c then 1 else 0`. A binding inside a branch or a lambda is a new one, and the outer name keeps its value. |
| `var q = p; q.x = 5` | `q = {..p, x: 5}` |
| `area(5, height: 4)`, with the labels fixed | `area(5, height: 4)` or `area(5, 4)`. Naming an argument is the caller's choice. |
| `s.uppercased()`, `xs.filter { $0 > 1 }` | `String.uppercase(s)`, `Iter.filter(xs, fn x -> x > 1)` |
| `(a, b)`, `pair.0` | `(a, b)`, `pair.first` |
| `c ? a : b`, `a && b`, `!a` | `if c then a else b`, `a and b`, `not a` |
| `Double(x)`, `x as! Coffee` | `Int.to_float(x)`. Nomi's `x as T` is Swift's upcasting `as` only. |
| `a / b` traps when `b` is 0, and an `Int` traps on overflow | The divisor must be one the compiler knows is not zero: a literal, or `b` after `if b == 0 then return ..`. Swift's `a % b` is `Int.remainder(a, b)`. An `Int` has no size limit, so it never overflows. |
| Foundation's `Decimal(string: "1.50")` | `1.50d`, a [`Decimal`](/tour/scalars-and-strings/#exact-arithmetic-with-decimal) literal: `0.1d + 0.2d == 0.3d` |
| `"\(name) has \(n)"` | `"${name} has ${n}"` |
| `func isValid(_ form: Form) -> Bool` | `fn valid?(form: Form) -> Bool`. A function that returns `Bool` must end in `?`, a `Bool` value may, and no other name may. |

## Errors and absence

| Swift | Nomi |
|---|---|
| `Int?`, `nil` | `Option<Int>`, `None` |
| `if let x = option { .. }` | `if Some(x) = option then ..` |
| `guard let x = option else { return 0 }` | `Some(x) = option else return 0` |
| `user?.name ?? "guest"` | `Option.map(user, fn u -> u.name) \|> Option.with_default("guest")` |
| `x!`, `try! f()` | `must x`, `must f()`, which trap and quote the expression |
| `throws`, `try f()` | `fn f() -> Result<T, E>`. `try f()` passes an `Err` up, as in Swift. |
| `do { .. } catch { .. }` | `case f()`, with an arm for `Ok` and one for `Err` |
| `defer { file.close() }` | `defer Reader.close_quietly(r)`: one call, run when the block ends. The compiler requires it for a resource, and `defer on error` runs only when the function fails. |

A trap ends its task, and nothing in that task catches it.
[No Runtime Errors](/tour/runtime-failures/) lists what can trap.

## Types and interfaces

| Swift | Nomi |
|---|---|
| `struct Coffee: Equatable { let size: Size }` | `struct Coffee`, a field per line (`size: Size`), then `end`. `==` and hashing work with nothing declared. |
| `enum Size { case small, large }` | `enum Size`, a capitalized variant per line, then `end` |
| `switch e { case .withdraw(let amount): .. }` | `case e`, an arm per line such as `.Withdraw(amount) -> ..`, then `end` |
| `func total() -> Int` in the struct | `fn total(coffee: Coffee) -> Int` in the struct's body, called as `Coffee.total(coffee)` |
| `protocol Priced { func price() -> Int }` | `interface Priced` with `fn price(value: self) -> Int` below it, then `end` |
| `extension Coffee: Priced { .. }` | `impl Priced for Coffee`, its functions below, then `end` |
| `func total(_ items: [any Priced])`, `any Priced & Costed` | `fn total(items: List<Priced>)`, `Priced and Costed`. A `List<Coffee>` passes as it is. |
| `func larger<T: Comparable>(_ a: T, _ b: T) -> T` | `fn larger<T>(a: T, b: T) -> T where T: Comparable` |
| A failable initializer, `init?(_ n: Int)` | `subtype Port Int` with the line `when fn p -> p >= 1 and p <= 65535`, then `end`. A `Port` is still an `Int`, a literal is checked when the program compiles, and `Port.option_from(n)` checks any other value. See [Subtypes](/tour/validated-types-and-subtypes/#subtypes). |

## Collections and iteration

| Swift | Nomi |
|---|---|
| `[1, 2]`, `["a": 1]`, `Set([1])` | `[1, 2]`, `{"a" => 1}`, `Set[1]`. As in Swift, `s: Set<Int> = [1]` is a set. |
| `xs[i]`, `dict[key]` | `Vector.get(xs, i)` and `Map.get(dict, key)`, which return an `Option` |
| `xs.append(x)`, `dict[key] = v` | `[..xs, x]`, `{..dict, key => v}`, new collections |
| `xs.filter(f).map(g)`, `xs.lazy` | `xs \|> Iter.filter(f) \|> Iter.map(g) \|> Iter.to_list()`. The steps are always lazy. |
| `for x in xs { .. }`, `while` | `Iter.each(xs, fn x -> ..)`, `Iter.reduce`. A loop over no collection is recursion or [`Iter.loop`](/tour/iteration-and-loops/). |

## Concurrency

| Swift | Nomi |
|---|---|
| `async let`, `await` | `Task.spawn(scope, f)` and `Task.await(task)` inside `concurrent scope` ... `end`. The block waits for its tasks. See [Tasks](/tour/tasks/). |
| `withThrowingTaskGroup` | `Task.map(xs, f, max_running: 8)`, or `Task.map_ok` to stop at the first `Err` |
| `group.next()`, then `group.cancelAll()` | `Task.map` with `ordered: False`, then `Iter.first()`: [the first result](/tour/tasks/#the-first-result). It cancels the other calls. |
| A task raced with `Task.sleep` | `Task.with_timeout(d, f)`, which is `Err(TimedOut)` when the time runs out and cancels the call |
| `AsyncStream { continuation in .. }` | A [`Stream`](/tour/tasks/#values-that-arrive-over-time). Its producer is a task, and `Emitter.emit` waits until the reader takes the value. |
| `actor Counter { var n = 0 }` | An `Actor` holds the value and makes one change at a time: `Actor.update(hits, fn n -> n + 1)`. See [Shared State](/tour/shared-state/). |
| `Task { .. }` that nobody awaits | `Task.spawn(App.scope, f)`, on the program's scope. See [Background Work](/tour/background-work/). |

## Setup and effects

| Swift | Nomi |
|---|---|
| Vapor's `configure(_ app:)`, or `.environment(..)` | `fn boot(startup: Startup) -> Result<App, String>` builds an `App` struct before `main` runs. Any function reads a field as `App.db`, and a test replaces one with `with App.db = ..`. See [App Fields](/tour/app-fields/). |
| Vapor's `app.get("users", ":id")`, then `req.parameters.get("id", as: Int.self)` | `Route.to_with("GET /users/{id}", show)` with `fn show(Request, user: {id: Int}) -> Response`. `user.id` is already an `Int`, `/users/ann` gets a 404, and the compiler checks the pattern. See [HTTP](/tour/http/#handlers-and-routes). |

A Swift package can open a file or a socket, and nothing in `Package.swift`
says so. The Nomi compiler follows every call, so it knows which functions
reach files, the network or the clock. `nomi.toml` can list the effects your
own code and each dependency may have, and a program with any other effect
does not compile. See [Effects](/tour/effects/).

## Tests, tools and packages

| Swift | Nomi |
|---|---|
| `@Test func adds()`, `#expect(a == b)` | `test "name"` ... `end` and `assert a == b`, beside the code or in a file such as `coffee_test.nomi`. See [Testing](/tour/testing/). |
| `@Test(arguments: ..)` | [`subtests`](/tour/testing/#subtests) over rows |
| The files of a module see each other with no `import` | Each file imports what it uses: `import db::posts`, then `posts.find(1)` |
| `public`, `internal` by default, `fileprivate` | `pub`, unmarked, `private`: the same three levels, with the same default |
| `swift run`, `swift test`, `swift format` | `nomi run`, `nomi test`, `nomi fmt` |
| `swift build -c release` | `nomi build`, which writes one executable: the Nomi VM with your compiled program |
| `Package.swift`, `Package.resolved` | `nomi.toml`, `nomi.lock`, and `nomi add github.com/owner/name`. A package is a git repository with version tags. See [Packages](/tooling/packages-and-dependencies/). |

## The same program

```swift
enum Size { case small, large }

struct Coffee: Equatable {
    let size: Size
    var shots = 1
}

protocol Priced { func price() -> Int }

extension Coffee: Priced {
    func price() -> Int { (size == .small ? 3 : 4) + shots - 1 }
}

enum OrderError: Error { case unknownSize(String) }

func parseSize(_ text: String) throws -> Size {
    switch text {
    case "small": return .small
    case "large": return .large
    default: throw OrderError.unknownSize(text)
    }
}

func total(_ items: [any Priced]) -> Int { items.reduce(0) { $0 + $1.price() } }

func firstLarge(_ coffees: [Coffee]) -> Coffee? { coffees.first { $0.size == .large } }
```

```nomi-run
// FILE: coffee.nomi
enum Size
    Small
    Large
end

struct Coffee
    size:  Size
    shots: Int = 1
end

interface Priced
    fn price(value: self) -> Int
end

impl Priced for Coffee
    fn price(coffee: Coffee) -> Int
        base =
            case coffee.size
                .Small -> 3
                .Large -> 4
            end

        base + coffee.shots - 1
    end
end

fn parse_size(text: String) -> Result<Size, String>
    case text
        "small" -> Ok(.Small)
        "large" -> Ok(.Large)
        _       -> Err("unknown size: ${text}")
    end
end

fn total(items: List<Priced>) -> Int
    Iter.sum_by(items, Priced.price)
end

fn first_large(coffees: List<Coffee>) -> Option<Coffee>
    Iter.find(coffees, fn coffee -> coffee.size == .Large)
end

// FILE: coffee_test.nomi
import coffee.{Coffee, first_large, parse_size, total}

test "the same program"
    order = [Coffee{size: .Small}, Coffee{size: must parse_size("large"), shots: 2}]

    assert total(order) == 8
    assert first_large(order) == Some(Coffee{size: .Large, shots: 2})
    assert parse_size("huge") == Err("unknown size: huge")
end
```
<!-- expect
ok the same program
test result: ok. 1 passed, 0 failed
-->

`total` takes a `List<Priced>` and the test passes it a `List<Coffee>`.
`Priced.price` runs the impl of each item.
