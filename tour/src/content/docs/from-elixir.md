---
title: Coming from Elixir
description: What carries over from Elixir to Nomi, what differs, and the same program written in both.
---

Much of Elixir carries over: every value is immutable, `|>` pipes, `case`
with pattern matching, `%{"a" => 1}` maps, `Map` and `Enum`-style functions
called through their module, string interpolation, background tasks, and tests
beside the code. What differs most: Nomi is statically typed, so every
`case` must cover every shape, failures are `Result` and `Option` values rather
than `{:error, _}` tuples, there are no atoms, and a task has no mailbox of
its own: an `Actor` is a task with an inbox.

The [cheat sheet](/cheat-sheet/) lists the rules in one place.

## Will trip you up

| Elixir | Nomi |
|---|---|
| `def f(x) do .. end` | `fn f(x: Int) -> Int` .. `end`, with parameter types and no `do` |
| `Enum.map(xs, &(&1 * 2))` | `Iter.map(xs, fn x -> x * 2)`, lazy until `Iter.to_list`. There is no `&` capture: pass a function by name |
| `Enum.reduce(xs, 0, fn x, acc -> .. end)` | `Iter.reduce(xs, 0, fn acc, x -> ..)`: the accumulator comes first |
| `{:ok, v}`, `{:error, e}` | `Ok(v)`, `Err(e)`, and `try` in front of each step instead of `with` |
| `nil` | `None`, from `Option<T>` |
| `:atom` | An enum variant: `.Ready` |
| `{a, b}`, `elem(t, 0)` | `(a, b)`, `t.first` |
| `%{name: "Ada"}` (atom keys) | `{name: "Ada"}`, an anonymous struct |
| `%User{name: name} = user`, matching some keys | `User{name:, ..} = user`: a struct pattern names every field or ends in `..` |
| `cond do`, `if .. do` | `case` alone on its line for `cond`, and `if .. then` .. `else` .. `end` for `if`. Without `else`, Elixir's gives `nil` when the condition fails; Nomi's is a statement with no value, and its branch must be `Unit` or leave. Nothing stands in for `nil` there: Elixir's `if c, do: x` is `if c then Some(x) else None`. |
| `7 / 2` is `3.5`; `div(7, 2)`, `rem(-7, 3)` | `/` on two `Int`s is `div`: `7 / 2` is `3`, truncated toward zero. `rem` is `Int.remainder`: `Int.remainder(-7, 3)` is `-1`, and Elixir's `Integer.mod` is `Int.modulo`. Convert an operand with `Int.to_float` for a `Float` result. The divisor must be a `NonZeroInt`: a literal other than 0 is one, and so is `d` after `if d == 0 then return ..`. |
| `Task.async(fn -> .. end)`, `Task.await(t)` | `Task.spawn(scope, fn -> ..)` and `Task.await(t)` inside a `concurrent scope` ... `end` block, which waits for its tasks |
| `Task.async_stream(xs, f, max_concurrency: 8)` | `Task.map(xs, f, max_running: 8)`, a lazy stage that yields the results in order as they are read, or as they finish with `ordered: False`. `Task.map_ok` stops at the first `Err` and cancels the rest. `max_running` has no default. |
| `send(pid, msg)`, `receive do .. end` | `Actor.send(actor, change)`: an actor's messages are functions, which it runs on its state one at a time, in the order they arrived. A task that produces values for another is a `Stream` (`std::streams`). |
| `File.open(path, fn file -> .. end)` | `defer Reader.close_quietly(r)` on the line after opening; it runs when its block ends, and the checker requires it for a resource |

## Spelled differently

| Elixir | Nomi |
|---|---|
| `%User{name: "Ada"}`, `%{"a" => 1}` | `User{name: "Ada"}`, `{"a" => 1}`: no `%` |
| `"#{x}"` | `"${x}"` |
| `Decimal.new("1.50")` from the `decimal` package | `1.50d`, a `Decimal` literal, in the language: `0.1d + 0.2d == 0.3d`. See [Exact arithmetic with `Decimal`](/scalars-and-strings/#exact-arithmetic-with-decimal). |
| `when` guards | `when` guards, the same |
| `empty?(xs)`, `is_integer(x)` | `Iter.empty?(xs)`: a function that returns `Bool` must end in `?`, a `Bool` value may, and no other name may. There is no `is_` form. |
| `def`, `defp` | `pub fn`, `private fn`. Between them, an unmarked `fn` is seen by every file of its project and by no other project, a level Elixir lacks |
| `defprotocol Speak`, `defimpl Speak, for: Dog` | `interface Speak`, `impl Speak for Dog` |
| `alias MyApp.Db.Posts`, then `Posts.find(1)` | `import db::posts`, then `posts.find(1)`: a file is used by its path's last part. `import db` imports the directory, and `db::posts.find(1)` reaches the file through it. |
| `Supervisor`, `Task.Supervisor` | `fn boot(scope: ConcurrentScope)` receives the program's scope, for actors and tasks alike. `Task.spawn(App.scope, fn -> ...)` starts a task on it. Nothing restarts a task that crashed: the crash is reported and the program goes on. An actor keeps its state when a change crashes, and `timer.every` goes on to its next run. |
| `Task.yield_many(tasks, timeout)`, or racing tasks | `timer.with_timeout(timeout, f)`, `Err(TimedOut)` when the time runs out, and `Task.map(xs, f, max_running: 8, ordered: False) \|> Iter.first()`, the first call to finish. Both cancel what is still running. |
| `Agent.start_link(fn -> 0 end)`, `Agent.update`, `Agent.get` | `Actor.new(scope, 0)` in `boot`, `Actor.update`, `Actor.get`, from `std::actors`. The scope is an argument, the program's or a block's, not the calling process. |
| `GenServer` with client functions, `call`, `cast` and `terminate` | An `Actor` inside an opaque type, with a function for each thing a caller can do: `Actor.get_and_update` where it would `call`, `Actor.send` where it would `cast`. `Actor.new`'s `on_stop:` function gets the last state. See [Shared State](/shared-state/). |
| `GenServer` that replies later (`:noreply`, then `GenServer.reply`) | The function given to `Actor.wait` returns `Wait` until it has an answer, then `Ready({reply: ..., new_state: ...})`: [Waiting until it's ready](/shared-state/#waiting-until-its-ready) |
| `init` with `self()`, `Process.send_after(self(), msg, ms)` | `Actor.new(scope, initial_state, on_start: fn me -> ...)`, which runs once, before the first message, and `Actor.send_after(me, delay, change)` |
| The application callback, `start/2`, which starts the supervision tree; settings read with `Application.get_env` | `fn boot(scope: ConcurrentScope) -> Result<App, String>` builds an `App` struct, and starts any actors on the scope, before `main` runs. Any function reads a field as `App.repo`. A test replaces one with `with App.repo = ..`. See [App Fields](/app-fields/). |
| `ExUnit` | `test "name"` ... `end` |
| Phoenix's `get "/users/:id", UserController, :show`, with `%{"id" => id}` a string | `Route.to_with("GET /users/{id}", show)` with `fn show(Request, user: {id: Int}) -> Response`. The handler gets `user.id` already parsed, `/users/ann` gets a 404, and the pattern is checked when the program is. See [HTTP](/http/#handlers-and-routes) and [Frontends](/frontends/). |

## Guards the compiler remembers

An Elixir guard, `when is_integer(n) and n > 0`, checks a value on the way
into a clause, and the body knows nothing more about it. In Nomi the check
narrows the value's type: in the arm `_ when n > 0` below, `n` is a
`PositiveInt`, the prelude's subtype of `Int`, so it passes to `stars`,
which takes one. A `subtype` names a rule of your own, as
`subtype Port Int` whose rule is `fn p -> p >= 1 and p <= 65535`. See
[Validated Types & Subtypes](/validated-types-and-subtypes/).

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

`.Paid` is `Status.Paid`, with the enum taken from the type the comparison expects.
