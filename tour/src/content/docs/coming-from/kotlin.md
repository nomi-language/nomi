---
title: Coming from Kotlin
description: What carries over from Kotlin to Nomi, what Nomi does not have, and the same program written in both.
---

Much of Kotlin carries over: `val` bindings, data classes, sealed hierarchies
matched by an exhaustive `when`, named arguments with defaults, lambdas with
inferred parameters, string templates, and structured concurrency. What
differs most is that nothing is mutable, a nullable type is an `Option`, and
errors are values rather than exceptions. Every function is called through its
owner, as in `String.trim(s)`.

The [Cheat Sheet](/cheat-sheet/) lists the rules most often written wrong, and
the [Language Tour](/tour/) teaches the language in order.

## What Nomi does not have

- **`var` and mutable collections.** Every value is immutable.
- **`null`.** There is no `?.`, `?:` or `!!`.
- **Exceptions.** There is no `throw` and no `catch`.
- **Method calls and extension functions.** There is no `value.method()`.
- **Classes and inheritance.** A type is a struct or an enum, with functions
  in its body.
- **`for` and `while`.** `Iter` functions, recursion and `Iter.loop` do their
  work.
- **`suspend`.** Any function can wait, and a task runs any function.
- **The JVM.** Nomi runs on its own virtual machine and calls no Java library.

## Values and calls

| Kotlin | Nomi |
|---|---|
| `val x = 1`, `var x` | `x = 1`. A later `x = ...` binds the name again. |
| `var n = 0; if (c) n = 1` | `n = if c then 1 else 0`. A binding inside a branch or a lambda is a new one, and the outer name keeps its value. |
| `account.copy(balance = 5)` | `{..account, balance: 5}` |
| `area(5, height = 4)` | `area(5, height: 4)` |
| `s.trim()`, `list.map { it.name }` | `String.trim(s)`, `Iter.map(list, fn item -> item.name)`. A lambda names its parameter. |
| `fun String.shout()`, `"a".shout()` | A plain function, `shout("a")`. For a type of your own, a function in its body. |
| `x.let { f(it) }`, `x.also { log(it) }` | `x \|> f()`, or the pipe stages [`then`](/tour/pipes/#the-then-stage) and [`tap`](/tour/pipes/#the-tap-stage) |
| `a && b`, `!a` | `a and b`, `not a` |
| `x.toDouble()`, `x as Shape` | `Int.to_float(x)`. Nomi's `x as T` never casts: it states a type the value already fits (`[] as List<String>`). |
| `a / b` throws when `b` is 0, and an `Int` wraps on overflow | The divisor must be one the compiler knows is not zero: a literal, or `b` after `if b == 0 then return ..`. Kotlin's `a % b` is `Int.remainder(a, b)`. An `Int` has no size limit, so it never overflows. |
| `BigDecimal("1.50")` | `1.50d`, a [`Decimal`](/tour/scalars-and-strings/#exact-arithmetic-with-decimal) literal: `0.1d + 0.2d == 0.3d` |
| `"$name has ${n + 1}"` | `"${name} has ${n + 1}"`. The braces are always written. |
| `fun isValid(form: Form): Boolean` | `fn valid?(form: Form) -> Bool`. A function that returns `Bool` must end in `?`, a `Bool` value may, and no other name may. |

## Errors and absence

| Kotlin | Nomi |
|---|---|
| `String?` | `Option<String>` |
| `user?.name ?: "guest"` | `Option.map(user, fn u -> u.name) \|> Option.with_default("guest")` |
| `val x = opt ?: return 0` | `Some(x) = opt else return 0` |
| `x!!` | `must x`, which traps on a `None` or an `Err` and quotes the expression |
| `throw`, `runCatching { .. }` | Return a `Result<T, E>`, where `E` is a type you choose. `try` in front of a call passes an `Err` up. |
| `try { .. } catch (e: IOException) { .. }` | `case f()`, with an arm for `Ok` and one for `Err` |
| `file.use { .. }` | `defer Reader.close_quietly(r)` on the line after opening. It runs when its block ends, and the compiler requires it for a resource. |
| `TODO("parse")`, `error("why")` | `todo "parse"`, `unreachable "why"` |

A trap ends its task, and nothing in that task catches it.
[No Runtime Errors](/tour/runtime-failures/) lists what can trap.

## Types and interfaces

| Kotlin | Nomi |
|---|---|
| `data class Account(val owner: String)` | `struct Account`, a field per line (`owner: String`), then `end`. `==` and hashing work field by field. |
| `sealed class Event` with subclasses, `enum class` | `enum Event`, a variant per line such as `Deposit Int`, then `end` |
| `when (e) { is Deposit -> .. }` | `case e`, an arm per line such as `.Deposit(amount) -> ..`, then `end`. It must cover every variant. |
| `when { n < 0 -> .. }` | `case` alone on its line, then arms such as `n < 0 -> ..` |
| `interface` with default methods | `interface`. An impl can replace a default only when it is an `open fn`. The functions go in `impl Interface for Type`. |
| `fun <T : Comparable<T>> larger(a: T, b: T): T` | `fn larger<T>(a: T, b: T) -> T where T: Comparable` |
| `List<out Shape>` | A `List<Circle>` passes where a `List<Shape>` is expected, with no `out` |
| `@JvmInline value class UserId(val n: Int)` | `type UserId Int end` |
| `init { require(n in 1..65535) }` | `subtype Port Int` with the line `when fn p -> p >= 1 and p <= 65535`, then `end`. A `Port` is still an `Int`, a literal is checked when the program compiles, and `Port.option_from(n)` checks any other value. See [Subtypes](/tour/validated-types-and-subtypes/#subtypes). |

## Collections and iteration

| Kotlin | Nomi |
|---|---|
| `listOf(1, 2)`, `mapOf("a" to 1)`, `setOf(1)` | `[1, 2]`, `{"a" => 1}`, `Set[1]` |
| `Pair(a, b)`, `a to b` | `(a, b)`, read as `.first` and `.second` |
| `xs[i]`, `map[key]` | `Vector.get(xs, i)` and `Map.get(map, key)`, which return an `Option` |
| `xs + x`, `map + (k to v)` | `[..xs, x]`, `{..map, k => v}` |
| `xs.filter(f).map(g)`, `asSequence()` | `xs \|> Iter.filter(f) \|> Iter.map(g) \|> Iter.to_list()`. The steps are lazy, as a `Sequence`'s are. |
| `for (x in xs) { .. }`, `while` | `Iter.each(xs, fn x -> ..)`, `Iter.reduce`. A loop over no collection is recursion or [`Iter.loop`](/tour/iteration-and-loops/). |

## Concurrency

| Kotlin | Nomi |
|---|---|
| `coroutineScope { async { .. } }`, `.await()` | `Task.spawn(scope, f)` and `Task.await(task)` inside `concurrent scope` ... `end`. The block waits for its tasks. See [Tasks](/tour/tasks/). |
| `xs.map { async { f(it) } }.awaitAll()` | `Task.map(xs, f, max_running: 8)`, or `Task.map_ok` to stop at the first `Err` |
| `withTimeoutOrNull(ms) { .. }` | `Task.with_timeout(d, f)`, which is `Err(TimedOut)` when the time runs out and cancels the call |
| `select { .. }` | `Task.map` with `ordered: False`, then `Iter.first()`: [the first result](/tour/tasks/#the-first-result). It cancels the other calls. |
| `channelFlow { send(x) }`, a `Channel` | A [`Stream`](/tour/tasks/#values-that-arrive-over-time). Its producer is a task, and `Emitter.emit` waits until the reader takes the value. |
| `MutableStateFlow`, a `Mutex` | An `Actor` holds the value and makes one change at a time: `Actor.update(hits, fn n -> n + 1)`. See [Shared State](/tour/shared-state/). |
| A `CoroutineScope` that lives as long as the app | `Task.spawn(App.scope, f)`, on the program's scope. See [Background Work](/tour/background-work/). |

## Setup and effects

| Kotlin | Nomi |
|---|---|
| Spring's constructor injection, or Koin | `fn boot(startup: Startup) -> Result<App, String>` builds an `App` struct before `main` runs. Any function reads a field as `App.db`, with nothing injected, and a test replaces one with `with App.db = ..`. See [App Fields](/tour/app-fields/). |
| Ktor's `get("/users/{id}")` with `call.parameters["id"]`, or Spring's `@PathVariable id: Long` | `Route.to_with("GET /users/{id}", show)` with `fn show(Request, user: {id: Int}) -> Response`. `user.id` is already an `Int`, `/users/ann` gets a 404, and the compiler checks the pattern. See [HTTP](/tour/http/#handlers-and-routes). |

A Gradle dependency can open a file or a socket, and nothing in the build file
says so. The Nomi compiler follows every call, so it knows which functions
reach files, the network or the clock. `nomi.toml` can list the effects your
own code and each dependency may have, and a program with any other effect
does not compile. See [Effects](/tour/effects/).

## Tests, tools and packages

| Kotlin | Nomi |
|---|---|
| `@Test fun adds()` | `test "name"` ... `end`, beside the code or in a file such as `accounts_test.nomi`. See [Testing](/tour/testing/). |
| `@ParameterizedTest`, `@BeforeEach` | [`subtests`](/tour/testing/#subtests) over rows, and a `group` with a [`setup`](/tour/testing/#groups-and-setup) |
| `package app.db`, `import app.db.find` | `import db::posts.{find}`. A file is the unit of import, by its path, and declares no package. |
| Public by default, `internal`, a top-level `private` | An unmarked name is seen by every file of its package, as `internal` is by its module. `pub` opens it to other packages, and `private` keeps it to its file. |
| `./gradlew run`, `./gradlew test`, ktlint | `nomi run`, `nomi test`, `nomi fmt` |
| A JAR that holds its dependencies | `nomi build`, which writes one executable |
| `build.gradle.kts`, Maven Central | `nomi.toml`, `nomi.lock`, and `nomi add github.com/owner/name`. A package is a git repository with version tags, and there is no registry. See [Packages](/tooling/packages-and-dependencies/). |

## The same program

```kotlin
data class Account(val owner: String, val balance: Int = 0)

sealed class Event {
    data class Deposit(val amount: Int) : Event()
    data class Withdraw(val amount: Int) : Event()
}

fun apply(account: Account, event: Event): Result<Account> {
    val balance = when (event) {
        is Event.Deposit -> account.balance + event.amount
        is Event.Withdraw -> account.balance - event.amount
    }
    return if (balance < 0) Result.failure(Exception("short by ${-balance}"))
    else Result.success(account.copy(balance = balance))
}

fun replay(account: Account, events: List<Event>): Result<Account> =
    events.fold(Result.success(account)) { acc, e -> acc.mapCatching { apply(it, e).getOrThrow() } }

fun findOwner(accounts: List<Account>, owner: String): Account? =
    accounts.find { it.owner == owner }
```

```nomi-run
// FILE: accounts.nomi
struct Account
    owner:   String
    balance: Int = 0
end

enum Event
    Deposit Int
    Withdraw Int
end

fn apply(account: Account, event: Event) -> Result<Account, String>
    balance =
        case event
            .Deposit(amount)  -> account.balance + amount
            .Withdraw(amount) -> account.balance - amount
        end

    if balance < 0 then
        Err("short by ${-balance}")
    else
        Ok({..account, balance:})
    end
end

fn replay(account: Account, events: List<Event>) -> Result<Account, String>
    Iter.reduce_ok(events, account, apply)
end

fn find_owner(accounts: List<Account>, owner: String) -> Option<Account>
    Iter.find(accounts, fn account -> account.owner == owner)
end

// FILE: accounts_test.nomi
import accounts.{Account, find_owner, replay}

test "the same program"
    ada = Account{owner: "Ada"}

    assert replay(ada, [.Deposit(10), .Withdraw(4)]) == Ok(Account{owner: "Ada", balance: 6})
    assert replay(ada, [.Withdraw(3)]) == Err("short by 3")
    assert find_owner([ada], "Bo") == None
end
```
<!-- expect
ok the same program
test result: ok. 1 passed, 0 failed
-->

`Iter.reduce_ok` is a fold that stops at the first `Err`, where the Kotlin
fold carries the failure to its end with `mapCatching`. `balance:` in
`{..account, balance:}` is short for `balance: balance`.
