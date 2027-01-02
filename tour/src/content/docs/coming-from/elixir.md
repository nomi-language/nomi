---
title: Coming from Elixir
description: What carries over from Elixir to Nomi, what Nomi does not have, and the same program written in both.
---

Much of Elixir carries over: every value is immutable, `|>` pipes into the
first argument, `case` matches patterns, and functions are called through
their module. What differs most is that Nomi is statically typed, so a `case`
must cover every shape. A failure is a `Result` or an `Option` rather than an
`{:error, _}` tuple, and an enum's variants stand where atoms would.

The [Cheat Sheet](/cheat-sheet/) lists the rules most often written wrong, and
the [Language Tour](/tour/) teaches the language in order.

## What Nomi does not have

- **Atoms.** An enum lists the names that are allowed.
- **Several clauses of one function.** A function has one body, and a `case`
  in it picks between shapes.
- **Process mailboxes.** A task has no `receive`. An `Actor` is a task with an
  inbox.
- **Supervisors, links and restarts.** A background task that traps is
  reported, and nothing starts it again.
- **Distribution and hot code loading.** A program is one process on one
  machine.
- **Macros.** A library [generates code](/tour/generating-code/) into ordinary
  files.

## Values and calls

| Elixir | Nomi |
|---|---|
| `x = 1`, then `x = 2` | The same: the second line binds the name again. In a branch or a lambda it is a new binding, and the outer `x` keeps its value. |
| `def f(x) do` .. `end` | `fn f(x: Int) -> Int` .. `end`, with types and no `do` |
| `f.(x)`, `&(&1 * 2)`, `&String.trim/1` | `f(x)`, `fn x -> x * 2`, `String.trim`. There is no `&` capture. |
| `if .. do` is `nil` when the condition fails | An `if` with no `else` is a statement with no value. Write `if c then Some(x) else None`. |
| `cond do` | `case` alone on its line, then arms such as `n < 0 -> ..` |
| `7 / 2` is `3.5`; `div(7, 2)`, `rem(-7, 3)`, `Integer.mod(-7, 3)` | `/` on two `Int`s is `div`, so `7 / 2` is `3`. The others are `Int.remainder` and `Int.modulo`. The divisor must be one the compiler knows is not zero: a literal, or `d` after `if d == 0 then return ..`. |
| `Decimal.new("1.50")` from the `decimal` package | `1.50d`, a [`Decimal`](/tour/scalars-and-strings/#exact-arithmetic-with-decimal) literal: `0.1d + 0.2d == 0.3d` |
| `"#{x}"`, `a <> b`, `xs ++ ys` | `"${x}"`, `a + b`, `xs + ys` |
| `{a, b}`, `elem(t, 0)` | `(a, b)`, `t.first` |
| `Enum.empty?(xs)`, `is_integer(x)` | `Iter.empty?(xs)`. A function that returns `Bool` must end in `?`, a `Bool` value may, and no other name may. |

## Errors and absence

| Elixir | Nomi |
|---|---|
| `{:ok, v}`, `{:error, e}` | `Ok(v)`, `Err(e)` |
| `with {:ok, a} <- f(), {:ok, b} <- g(a)` | `a = try f()`, then `b = try g(a)`. A `try` returns an `Err` from the function. |
| `{:ok, v} = f()`, which raises when it does not match | `v = must f()`. A pattern that can fail needs an `else`: `Ok(v) = f() else return 0`. |
| `nil` | `None`, in an `Option<T>` |
| `raise`, `rescue` | A trap ends its task, and nothing in that task catches it. [No Runtime Errors](/tour/runtime-failures/) lists what can trap. |
| `File.open(path, fn file -> .. end)` | `defer Reader.close_quietly(r)` on the line after opening. It runs when its block ends, and the compiler requires it for a resource. |

## Types and interfaces

| Elixir | Nomi |
|---|---|
| `%User{name: "Ada"}`, `%{user \| age: 41}` | `User{name: "Ada"}`, `{..user, age: 41}` |
| `%{name: "Ada"}`, with atom keys | `{name: "Ada"}`, an anonymous struct whose fields the compiler knows |
| `:paid`, `{:circle, r}` | Variants of an `enum`: `.Paid`, `.Circle(r)` |
| `%User{name: name} = user` | `User{name:, ..} = user`. A struct pattern names every field or ends in `..`. |
| `^expected` in a pattern | A guard: `n when n == expected -> ..`. A name in a pattern always binds. |
| `defprotocol Speak`, `defimpl Speak, for: Dog` | `interface Speak`, `impl Speak for Dog` |

An Elixir guard, `when is_integer(n) and n > 0`, decides which clause runs. A
guard in Nomi also narrows the value's type. In the arm `_ when n > 0` below,
`n` is a `PositiveInt`, a [subtype](/tour/validated-types-and-subtypes/#subtypes) of
`Int`, so it passes to `stars`, which takes one.

```nomi-run
fn main()
    dbg rating(3)
    dbg rating(-1)
end

fn rating(n: Int) -> String
    case n
        _ when n > 0 -> stars(n)
        _            -> "unrated"
    end
end

fn stars(n: PositiveInt) -> String
    String.repeat("*", n)
end
```
<!-- expect
dbg line 2: rating(3) = "***"
dbg line 3: rating(-1) = "unrated"
-->

You declare a subtype with a rule of your own as `subtype Port Int`, the line
`when fn p -> p >= 1 and p <= 65535`, and `end`.

## Collections and iteration

| Elixir | Nomi |
|---|---|
| `[1, 2]`, `%{"a" => 1}`, `MapSet.new([1])` | `[1, 2]`, `{"a" => 1}`, `Set[1]` |
| `Enum.map(xs, f)`, `Stream.map(xs, f)` | `Iter.map(xs, f)`, which is lazy as `Stream` is. `Iter.to_list` collects. |
| `Enum.reduce(xs, 0, fn x, acc -> .. end)` | `Iter.reduce(xs, 0, fn acc, x -> ..)`: the accumulator comes first |
| `for x <- xs, x > 1, do: x * 2` | `xs \|> Iter.filter(fn x -> x > 1) \|> Iter.map(fn x -> x * 2) \|> Iter.to_list()` |
| `map[key]`, `Enum.at(xs, i)` | `Map.get(map, key)` and `Iter.get(xs, i)`, which return an `Option` |
| `[head \| tail]` | `[head, ..tail]` |

## Concurrency

| Elixir | Nomi |
|---|---|
| `Task.async(f)`, `Task.await(t)` | `Task.spawn(scope, f)` and `Task.await(t)` inside `concurrent scope` ... `end`. The block waits for its tasks. `Task.await` has no time limit of its own. See [Tasks](/tour/tasks/). |
| `Task.async_stream(xs, f, max_concurrency: 8)` | `Task.map(xs, f, max_running: 8)`, lazy, and in order unless you pass `ordered: False`. The default is the number of CPUs. `Task.map_ok` stops at the first `Err`. |
| `Task.yield(t, 5000) \|\| Task.shutdown(t)` | `Task.with_timeout(Duration.seconds(5), f)`, which is `Err(TimedOut)` when the time runs out and cancels the call |
| `Agent.start_link(fn -> 0 end)`, `Agent.update`, `Agent.get` | `Actor.new(scope, 0)`, `Actor.update`, `Actor.get`. See [Shared State](/tour/shared-state/). |
| A `GenServer` with client functions, `call` and `cast` | An [actor behind a type of your own](/tour/shared-state/#an-actor-behind-a-type). A message is a function that the actor runs on its state: `Actor.get_and_update` to reply, `Actor.send` not to wait. |
| `{:noreply, state}`, then `GenServer.reply` | [`Actor.wait`](/tour/shared-state/#waiting-until-its-ready), whose function returns `Wait` until it can answer |
| `Process.send_after(self(), msg, ms)` in `init` | `Actor.new`'s `on_start:` function with [`Actor.send_after`](/tour/shared-state/#working-on-a-timer). For work on an interval, `Task.every`. |
| `terminate/2` | `Actor.new`'s `on_stop:` function, which gets the last state |
| `Task.Supervisor.start_child` | `Task.spawn(App.scope, f)`, on the program's scope. See [Background Work](/tour/background-work/). |

## Setup and effects

| Elixir | Nomi |
|---|---|
| `start/2` and its supervision tree, `Application.get_env` | `fn boot(startup: Startup) -> Result<App, String>` builds an `App` struct, and starts any actors, before `main` runs. Any function reads a field as `App.repo`, and a test replaces one with `with App.repo = ..`. See [App Fields](/tour/app-fields/). |
| Phoenix's `get "/users/:id", UserController, :show`, with `%{"id" => id}` a string | `Route.to_with("GET /users/{id}", show)` with `fn show(Request, user: {id: Int}) -> Response`. `user.id` is already an `Int`, `/users/ann` gets a 404, and the compiler checks the pattern. See [HTTP](/tour/http/#handlers-and-routes). |

A Hex package can open a file or a socket, and nothing in `mix.exs` says so.
The Nomi compiler follows every call, so it knows which functions reach files,
the network or the clock. `nomi.toml` can list the effects your own code and
each dependency may have, and a program with any other effect does not
compile. See [Effects](/tour/effects/).

## Tests, tools and packages

| Elixir | Nomi |
|---|---|
| ExUnit's `test "name" do`, `describe`, `setup` | `test "name"` ... `end`, beside the code or in a file such as `orders_test.nomi`. A `group` holds a `setup`. See [Testing](/tour/testing/). |
| A doctest, `iex>` in `@doc` | Lines after `//!` above a function: an [attached test](/tour/testing/#attached-tests) |
| `alias MyApp.Db.Posts`, then `Posts.find(1)` | `import db::posts`, then `posts.find(1)`. A file is a module, named by its path. |
| `def`, `defp` | An unmarked `fn` is seen by every file of its package. `pub` opens it to other packages, and `private` keeps it to its file. |
| `iex`, `IO.inspect(x)` | `nomi` with no arguments; `dbg x`, or `\|> dbg` in a pipe |
| `mix run`, `mix test`, `mix format` | `nomi run`, `nomi test`, `nomi fmt`, which has no settings |
| `mix release` | `nomi build`, which writes one executable |
| `mix.exs`, `mix.lock`, Hex | `nomi.toml`, `nomi.lock`, and `nomi add github.com/owner/name`. A package is a git repository with version tags, and there is no registry. See [Packages](/tooling/packages-and-dependencies/). |

## The same program

```elixir
defmodule Orders do
  def total(orders) do
    orders
    |> Enum.filter(&(&1.status == :paid))
    |> Enum.sum_by(& &1.amount)
  end

  def parse_amount(text) do
    case Integer.parse(text) do
      {n, ""} when n >= 0 -> {:ok, n}
      _ -> {:error, "not an amount: #{text}"}
    end
  end
end
```

```nomi-run
// FILE: orders.nomi
enum Status
    Paid
    Open
end

struct Order
    status: Status
    amount: Int
end

fn total(orders: List<Order>) -> Int
    orders
    |> Iter.filter(fn o -> o.status == .Paid)
    |> Iter.sum_by(fn o -> o.amount)
end

fn parse_amount(text: String) -> Result<Int, String>
    case String.to_int(text)
        Some(n) when n >= 0 -> Ok(n)
        _                   -> Err("not an amount: ${text}")
    end
end

// FILE: orders_test.nomi
import orders.{Order, parse_amount, total}

test "the same program"
    orders = [Order{status: .Paid, amount: 5}, Order{status: .Open, amount: 7}]

    assert total(orders) == 5
    assert parse_amount("12") == Ok(12)
    assert parse_amount("-1") == Err("not an amount: -1")
end
```
<!-- expect
ok the same program
test result: ok. 1 passed, 0 failed
-->

`.Paid` is `Status.Paid`, with the enum taken from the type the comparison
expects.
