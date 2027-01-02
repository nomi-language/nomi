---
title: Coming from Ruby
description: What carries over from Ruby to Nomi, what Nomi does not have, and the same program written in both.
---

Much of Ruby carries over. The last expression is the result, so `return` is
for an early exit. `Enumerable` chains become `Iter` pipelines that read the
same way, hashes keep `=>`, and `case`/`in` patterns become `case`. What
differs most is that types are checked before the program runs, no value ever
changes, and there are no methods to call on a value. Every function is called
through its owner, as in `String.trim(s)`.

The [Cheat Sheet](/cheat-sheet/) lists the rules most often written wrong, and
the [Language Tour](/tour/) teaches the language in order.

## What Nomi does not have

- **Method calls, classes and mixins.** A type is a struct or an enum, with
  functions in its body.
- **Reopened classes and metaprogramming.** A type's functions are all in its
  own declaration. A library [generates code](/tour/generating-code/) into ordinary
  files.
- **`nil` and truthiness.** A missing value is an `Option`, and `if` takes a
  `Bool`.
- **Exceptions.** There is no `raise` and no `rescue`.
- **Symbols.** An enum lists the names that are allowed.
- **Mutation.** There is no `xs << x`.
- **`while`, `until` and `loop`.** `Iter` functions, recursion and `Iter.loop`
  do their work.
- **Gems.** A Nomi program calls no Ruby code.

## Values and calls

| Ruby | Nomi |
|---|---|
| `x = 1`, then `x += 1` | `x = 1`, then `x = x + 1`, which binds the name again |
| `n = 0`, then `n = 1 if c` | `n = if c then 1 else 0`. A binding inside a branch or a lambda is a new one, and the outer name keeps its value. |
| `s.upcase`, `xs.size` | `String.uppercase(s)`, `List.length(xs)`. Parentheses are required on calls. |
| `{ \|x\| x * 2 }`, `do \|x\|` .. `end`, `&:name` | `fn x -> x * 2`, `fn x ->` .. `end`, `fn user -> user.name` |
| `yield`, `&block` | A parameter that is a function: `f: (Int) -> Int` |
| `x = (y if c)` is `nil` when `c` is false | An `if` with no `else` is a statement with no value. Write `if c then Some(y) else None`. |
| `a && b`, `!a` | `a and b`, `not a` |
| `"#{name} has #{n}"` | `"${name} has ${n}"` |
| `n.to_f`, `"12".to_i`, where `"x".to_i` is `0` | `Int.to_float(n)`, and `String.to_int(s)`, which is `None` for `"x"` |
| `-7 / 2` is `-4`; `-7 % 3` is `2` | `/` on two `Int`s truncates toward zero, so `-7 / 2` is `-3`. `Int.floor_div` and `Int.modulo` are Ruby's `/` and `%`. The divisor must be one the compiler knows is not zero: a literal, or `d` after `if d == 0 then return ..`. |
| `BigDecimal("1.50")` | `1.50d`, a [`Decimal`](/tour/scalars-and-strings/#exact-arithmetic-with-decimal) literal: `0.1d + 0.2d == 0.3d` |
| `def paid?` | `fn paid?(order: Order) -> Bool`. The `?` is a rule here: a function that returns `Bool` must end in it, a `Bool` value may, and no other name may. |

## Errors and absence

| Ruby | Nomi |
|---|---|
| `nil`, `&.` | `Option<T>`: `None` or `Some(v)`, with `Option.map` and `Option.with_default` |
| `raise` | Return a `Result<T, E>`: `Err("not a number")` |
| `rescue` | `try f()` passes an `Err` up. To handle it, write `case f()`, with an arm for `Ok` and one for `Err`. |
| `fetch`, `save!`, which raise | `must f()`, which traps on a `None` or an `Err` and quotes the expression. [No Runtime Errors](/tour/runtime-failures/) lists what else can trap. |
| `File.open(path) do \|f\|` .. `end`, `ensure` | `defer Reader.close_quietly(r)` on the line after opening. It runs when its block ends, and the compiler requires it for a resource. |

## Types and interfaces

| Ruby | Nomi |
|---|---|
| `Order = Data.define(:customer, :total)` | `struct Order`, a field per line with its type (`total: Int`), then `end` |
| `order.with(total: 5)` | `{..order, total: 5}` |
| A method in the class | `fn label(order: Order) -> String` in the struct's body, called as `Order.label(order)` |
| `class String; def shout` | A plain function of yours, `shout(text)` |
| `:paid` | An enum's variant, `.Paid` |
| `case x in {status: :paid, total:}` | `case x`, an arm `{status: .Paid, total:, ..} -> ..`, then `end`. It must cover every value, and a struct pattern names every field or ends in `..`. |
| Duck typing, `include Comparable` | An `interface`, and a type implements one by saying so: `impl Speak for Dog`, `derive Comparable for Order` |
| `validates :port, inclusion: 1..65535` | `subtype Port Int` with the line `when fn p -> p >= 1 and p <= 65535`, then `end`. A literal is checked when the program compiles, and `Port.option_from(n)` checks any other value. See [Subtypes](/tour/validated-types-and-subtypes/#subtypes). |

## Collections and iteration

| Ruby | Nomi |
|---|---|
| `[1, 2]`, `{"k" => v}`, `Set[1]` | The same |
| `{a: 1}`, `h[:a]` | `{a: 1}` is an anonymous struct, and `x.a` reads its field |
| `xs[0]`, `h[key]` | `List.first(xs)` and `Map.get(h, key)`, which return an `Option` |
| `xs + [x]`, `h.merge(k => v)` | `[..xs, x]`, `{..h, k => v}` |
| `xs.select { .. }.map { .. }` | `xs \|> Iter.filter(..) \|> Iter.map(..) \|> Iter.to_list()`. The steps are lazy, and `Iter.to_list` collects. |
| `xs.each { \|x\| total += x }` | `Iter.reduce(xs, 0, fn total, x -> total + x)`, or `Iter.sum(xs)` |
| `xs.each`, `3.times`, `while` | `Iter.each(xs, fn x -> ..)`, `Iter.each(1..=3, ..)`, recursion, or [`Iter.loop`](/tour/iteration-and-loops/) |
| `xs.empty?`, `h.key?(k)` | `Iter.empty?(xs)`, `k in h` |

## Concurrency

| Ruby | Nomi |
|---|---|
| `Thread.new { .. }`, `thread.value` | `Task.spawn(scope, f)` and `Task.await(task)` inside `concurrent scope` ... `end`. The block waits for its tasks, which run in parallel. See [Tasks](/tour/tasks/). |
| A pool of threads over a list | `Task.map(xs, f, max_running: 8)`, or `Task.map_ok` to stop at the first `Err` |
| `Timeout.timeout(5) { .. }` | `Task.with_timeout(Duration.seconds(5), f)`, which is `Err(TimedOut)` when the time runs out and cancels the call |
| A `Queue` that a thread fills | A [`Stream`](/tour/tasks/#values-that-arrive-over-time) |
| A `Mutex` around a shared hash | An `Actor` holds the value and makes one change at a time: `Actor.update(hits, fn n -> n + 1)`. See [Shared State](/tour/shared-state/). |
| Sidekiq's `perform_async` | A stored [job](/tour/jobs/), or `Task.spawn(App.scope, f)` for work kept in memory. See [Background Work](/tour/background-work/). |

## Setup and effects

| Ruby | Nomi |
|---|---|
| Rails initializers that set up shared clients | `fn boot(startup: Startup) -> Result<App, String>` builds an `App` struct before `main` runs. Any function reads a field as `App.db`, and a test replaces one with `with App.db = ..`. See [App Fields](/tour/app-fields/). |
| `get "/users/:id", to: "users#show"`, with `params[:id]` a string | `Route.to_with("GET /users/{id}", show)` with `fn show(Request, user: {id: Int}) -> Response`. `user.id` is already an `Int`, `/users/ann` gets a 404, and the compiler checks the pattern. See [HTTP](/tour/http/#handlers-and-routes). |

A gem can open a file or a socket, and nothing in its gemspec says so. The
Nomi compiler follows every call, so it knows which functions reach files, the
network or the clock. `nomi.toml` can list the effects your own code and each
dependency may have, and a program with any other effect does not compile. See
[Effects](/tour/effects/).

## Tests, tools and packages

| Ruby | Nomi |
|---|---|
| RSpec's `it`, Minitest's `def test_total` | `test "name"` ... `end`, beside the code or in a file such as `orders_test.nomi`. See [Testing](/tour/testing/). |
| `before`, `let` | A `group` with a [`setup`](/tour/testing/#groups-and-setup) |
| `require_relative "db/posts"` | `import db::posts`, then `posts.find(1)`. Nothing is global: each file imports what it uses. |
| `public`, `private` | An unmarked function is seen by every file of its package. `pub` opens it to other packages, and `private` keeps it to its file. |
| `irb`, `p x` | `nomi` with no arguments; `dbg x`, or `\|> dbg` in a pipe |
| RuboCop's layout rules, `rake test` | `nomi fmt`, `nomi test` |
| A Ruby and its gems to deploy | `nomi build`, which writes one executable |
| `Gemfile`, `Gemfile.lock`, RubyGems | `nomi.toml`, `nomi.lock`, and `nomi add github.com/owner/name`. A package is a git repository with version tags, and there is no registry. See [Packages](/tooling/packages-and-dependencies/). |

## The same program

```ruby
Order = Data.define(:customer, :total, :status)

def revenue_by_customer(orders)
  orders
    .select { |o| o.status == :paid }
    .group_by(&:customer)
    .transform_values { |paid| paid.sum(&:total) }
end

def describe(order)
  case order
  in {status: :paid, total:} if total > 100 then "big order"
  in {status: :paid} then "paid"
  in {status: :refunded} then "refunded"
  end
end

def find_order(orders, customer)
  orders.find { |o| o.customer == customer }
end
```

```nomi-run
// FILE: orders.nomi
enum Status
    Paid
    Refunded
end

struct Order
    customer: String
    total:    Int
    status:   Status
end

fn revenue_by_customer(orders: List<Order>) -> Map<String, Int>
    orders
    |> Iter.filter(fn order -> order.status == .Paid)
    |> Iter.group_by(fn order -> order.customer)
    |> Map.map_values(fn paid -> Iter.sum_by(paid, fn order -> order.total))
end

fn describe(order: Order) -> String
    case order
        {status: .Paid, total:, ..} when total > 100 -> "big order"
        {status: .Paid, ..}                          -> "paid"
        {status: .Refunded, ..}                      -> "refunded"
    end
end

fn find_order(orders: List<Order>, customer: String) -> Option<Order>
    Iter.find(orders, fn order -> order.customer == customer)
end

// FILE: orders_test.nomi
import orders.{Order, describe, find_order, revenue_by_customer}

test "the same program"
    orders = [
        Order{customer: "ada", total: 150, status: .Paid},
        Order{customer: "bo", total: 20, status: .Refunded},
        Order{customer: "ada", total: 30, status: .Paid},
    ]

    assert revenue_by_customer(orders) == {"ada" => 180}
    assert orders |> Iter.map(describe) |> Iter.to_list() == ["big order", "refunded", "paid"]
    assert find_order(orders, "cy") == None
end
```
<!-- expect
ok the same program
test result: ok. 1 passed, 0 failed
-->

The chain keeps its order: `select` is `Iter.filter`, `transform_values` is
`Map.map_values`, and `sum(&:total)` is `Iter.sum_by`. `find_order` returns
`None` where Ruby returns `nil`, and its type says so.
