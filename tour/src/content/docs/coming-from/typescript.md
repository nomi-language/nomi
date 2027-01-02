---
title: Coming from TypeScript
description: What carries over from TypeScript to Nomi, what Nomi does not have, and the same program written in both.
---

Much of TypeScript carries over: static types with inference for locals,
generics, unions that a `case` narrows, lambdas, spreads and `${...}`
interpolation. What differs most is that no value ever changes, nothing is
`null` or `undefined`, and a function that can fail returns a `Result` instead
of throwing. Every function is called through its owner, as in
`String.trim(s)`.

The [Cheat Sheet](/cheat-sheet/) lists the rules most often written wrong, and
the [Language Tour](/tour/) teaches the language in order.

## What Nomi does not have

- **`null`, `undefined` and `any`.** A value that may be missing is an
  `Option`, and no type turns the checking off.
- **Exceptions.** There is no `throw` and no `catch`.
- **Method calls and classes.** A type is a struct or an enum, with functions
  in its body and no inheritance.
- **Mutation.** There is no `xs.push(x)` and no `user.age = 41`.
- **`for` and `while`.** `Iter` functions, recursion and `Iter.loop` do their
  work.
- **`async` and `await`.** Any function can wait, and a task runs any function.
- **Unions written in place, and mapped or conditional types.** A union is an
  `enum` with a name.
- **npm packages.** A Nomi server calls no JavaScript. A page can
  [load a Nomi program](/tour/building-and-shipping/#web-pages).

## Values and calls

| TypeScript | Nomi |
|---|---|
| `const x = 1`, `let x = 1` | `x = 1`. A later `x = ...` binds the name again. |
| `let n = 0; if (c) { n = 1 }` | `n = if c then 1 else 0`. A binding inside a branch or a lambda is a new one, and the outer name keeps its value. |
| `{ ...user, age: 41 }` | `{..user, age: 41}` |
| `s.trim()`, `c ? a : b` | `String.trim(s)`, `if c then a else b` |
| `if (xs.length)`, `a && b`, `!a` | `if` takes a `Bool`: `if not Iter.empty?(xs) then ..`. The operators are `and`, `or` and `not`, on `Bool`s only. |
| `===` | `==`, which compares structs, lists and maps by their contents |
| `x as Item` | Also `x as Item`, but checked: it states a type the value already fits (`[] as List<String>`) |
| `number`, where `7 / 2` is `3.5` | `Int`, exact at any size, and `Float`, a 64-bit float. On two `Int`s, `7 / 2` is `3`. Convert with `Int.to_float(n)` for a `Float`. The divisor must be one the compiler knows is not zero: a literal, or `d` after `if d == 0 then return ..`. |
| `0.1 + 0.2 !== 0.3`, or decimal.js for money | `1.50d`, a [`Decimal`](/tour/scalars-and-strings/#exact-arithmetic-with-decimal) literal: `0.1d + 0.2d == 0.3d` |
| `isValid(form): boolean` | `fn valid?(form: Form) -> Bool`. A function that returns `Bool` must end in `?`, a `Bool` value may, and no other name may. |

## Errors and absence

| TypeScript | Nomi |
|---|---|
| `x?: T`, `T \| undefined`, `null` | `Option<T>`: `Some(v)` or `None` |
| `user?.name ?? "guest"` | `Option.map(user, fn u -> u.name) \|> Option.with_default("guest")` |
| `x!` | `must x`, which traps on a `None` or an `Err` and quotes the expression |
| `throw new Error(..)` | Return a `Result<T, E>`: `Err("not a number")` |
| `try { .. } catch (e) { .. }` | `try f()` passes an `Err` up. To handle it, write `case f()`, with an arm for `Ok` and one for `Err`. |
| `try { .. } finally { f.close() }`, `using` | `defer Reader.close_quietly(r)` on the line after opening. It runs when its block ends, and the compiler requires it for a resource. |

A trap ends its task, and nothing in that task catches it.
[No Runtime Errors](/tour/runtime-failures/) lists what can trap.

## Types and interfaces

| TypeScript | Nomi |
|---|---|
| `{ name: "Ada" }` | `User{name: "Ada"}` for a declared struct, `{name: "Ada"}` for an anonymous one |
| `{ kind: "circle"; r: number } \| ..`, `"small" \| "large"` | `enum Shape` with a variant per line, such as `Circle {radius: Float}`, then `end` |
| `switch (s.kind) { case "circle": .. }` | `case s`, an arm per line such as `.Circle{radius:} -> ..`, then `end`. It must cover every variant. |
| `interface Named { name: string }`, which any value of that shape satisfies | An `interface` holds functions, and a type implements one by saying so: `impl Named for User` |
| `[a, b]` as a pair, `pair[0]` | `(a, b)`, `pair.first` |
| A branded type, `string & { __brand: "Email" }` | `type Email String end`. `Email("a@b.c")` builds one, and a `String` does not pass for it. |
| A zod schema, `z.number().min(1).max(65535)` | `subtype Port Int` with the line `when fn p -> p >= 1 and p <= 65535`, then `end`. A literal is checked when the program compiles, and `Port.option_from(n)` checks any other value. See [Subtypes](/tour/validated-types-and-subtypes/#subtypes). |
| `JSON.parse(text) as User` | `derive FromJson for User`, then `Json.decode_as<User>(text)`, a `Result` whose `Err` names the field that did not fit |

## Collections and iteration

| TypeScript | Nomi |
|---|---|
| `[1, 2]`, `new Set([1])`, `{ a: 1 }` as a `Record` | `[1, 2]`, `Set[1]`, `{"a" => 1}`, a `Map<String, Int>` |
| `xs[0]`, `record[key]` | `List.first(xs)` and `Map.get(m, key)`, which return an `Option` |
| `[...xs, x]`, `xs.push(x)` | `[..xs, x]`, a new list |
| `xs.filter(f).map(g)` | `xs \|> Iter.filter(f) \|> Iter.map(g) \|> Iter.to_list()`. The steps are lazy, and `Iter.to_list` collects. |
| `for (const x of xs) { .. }`, `while` | `Iter.each(xs, fn x -> ..)`, `Iter.reduce`. A loop over no collection is recursion or [`Iter.loop`](/tour/iteration-and-loops/). |

## Concurrency

| TypeScript | Nomi |
|---|---|
| `await Promise.all([f(), g()])` | `Task.spawn(scope, f)` and `Task.await(task)` inside `concurrent scope` ... `end`. The block waits for its tasks, which run in parallel. See [Tasks](/tour/tasks/). |
| `Promise.all(xs.map(f))`, p-limit | `Task.map(xs, f, max_running: 8)`, or `Task.map_ok` to stop at the first `Err` |
| A timeout raced with `setTimeout`, `AbortSignal.timeout` | `Task.with_timeout(d, f)`, which is `Err(TimedOut)` when the time runs out and cancels the call |
| `Promise.race` | `Task.map` with `ordered: False`, then `Iter.first()`: [the first result](/tour/tasks/#the-first-result). It cancels the other calls. |
| `setInterval(f, ms)` | `Task.every(Duration.milliseconds(ms), f)`. It waits after each run, so runs never overlap. |
| `let hits = 0` at the top of a module | An `Actor` holds the value and makes one change at a time: `Actor.update(hits, fn n -> n + 1)`. See [Shared State](/tour/shared-state/). |
| A promise nobody awaits | `Task.spawn(App.scope, f)`, on the program's scope. See [Background Work](/tour/background-work/). |

## Setup and effects

| TypeScript | Nomi |
|---|---|
| `export const db = ..` in a module, or a DI container | `fn boot(startup: Startup) -> Result<App, String>` builds an `App` struct before `main` runs. Any function reads a field as `App.db`, and a test replaces one with `with App.db = ..`. See [App Fields](/tour/app-fields/). |
| Express's `app.get("/users/:id", ..)`, with `req.params.id` a string | `Route.to_with("GET /users/{id}", show)` with `fn show(Request, user: {id: Int}) -> Response`. `user.id` is already an `Int`, `/users/ann` gets a 404, and the compiler checks the pattern. See [HTTP](/tour/http/#handlers-and-routes). |
| Types shared between the server and the page | `nomi types` writes a TypeScript declaration of each JSON shape. [Frontends](/tour/frontends/#a-javascript-frontend) shows the setup with Vite. |

Node's `--permission` and Deno's `--allow-net` limit a whole process while it
runs. The Nomi compiler follows every call, so it knows which functions reach
files, the network or the clock. `nomi.toml` can list the effects your own
code and each dependency may have, and a program with any other effect does
not compile. See [Effects](/tour/effects/).

## Tests, tools and packages

| TypeScript | Nomi |
|---|---|
| `describe`, `it`, `expect(a).toBe(b)` | `group`, `test "name"` ... `end`, `assert a == b`, beside the code or in a file such as `cart_test.nomi`. See [Testing](/tour/testing/). |
| `import { find } from "./db/posts"` | `import db::posts.{find}`, or `import db::posts` and then `posts.find(1)`. The path starts at the package's directory. |
| `export`, or no `export` | An unmarked name is seen by every file of its package. `pub` opens it to other packages, and `private` keeps it to its file. |
| `tsc --noEmit`, Prettier, Vitest | `nomi check`, `nomi fmt`, `nomi test` |
| `tsx watch app.ts` | `nomi run --watch app.nomi` |
| A bundle and a `node_modules` to deploy | `nomi build`, which writes one executable |
| `package.json`, a lock file, npm | `nomi.toml`, `nomi.lock`, and `nomi add github.com/owner/name`. A package is a git repository with version tags, and there is no registry. See [Packages](/tooling/packages-and-dependencies/). |

## The same program

```typescript
type Item = { name: string; price: number; qty?: number };

function total(items: Item[]): number {
  return items.reduce((sum, item) => sum + item.price * (item.qty ?? 1), 0);
}

function cheapest(items: Item[]): string | undefined {
  return [...items].sort((a, b) => a.price - b.price)[0]?.name;
}

function parseQty(text: string): number {
  const qty = Number.parseInt(text.trim(), 10);
  if (Number.isNaN(qty)) throw new Error(`not a number: ${text}`);
  if (qty < 1) throw new Error(`bad quantity: ${qty}`);
  return qty;
}
```

```nomi-run
// FILE: cart.nomi
struct Item
    name:  String
    price: Int
    qty = 1
end

fn total(items: List<Item>) -> Int
    Iter.reduce(items, 0, fn sum, item -> sum + item.price * item.qty)
end

fn cheapest(items: List<Item>) -> Option<String>
    items |> Iter.min_by(fn item -> item.price) |> Option.map(fn item -> item.name)
end

fn parse_qty(text: String) -> Result<Int, String>
    qty = String.trim(text) |> String.to_int() |> try Option.to_result("not a number: ${text}")

    if qty < 1 then
        Err("bad quantity: ${qty}")
    else
        Ok(qty)
    end
end

// FILE: cart_test.nomi
import cart.{Item, cheapest, parse_qty, total}

test "the same program"
    items = [Item{name: "pen", price: 3, qty: 2}, Item{name: "pad", price: 5}]

    assert total(items) == 11
    assert cheapest(items) == Some("pen")
    assert cheapest([]) == None
    assert parse_qty(" 4 ") == Ok(4)
    assert parse_qty("0") == Err("bad quantity: 0")
end
```
<!-- expect
ok the same program
test result: ok. 1 passed, 0 failed
-->

The field default `qty = 1` takes the place of the optional `qty?` and its
`?? 1`, and the field's type comes from the default. `cheapest` returns `None`
for an empty list, and the caller has to handle it.
