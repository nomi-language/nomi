---
title: Coming from Go
description: What carries over from Go to Nomi, what differs, and the same program written in both.
---

Much of Go carries over: static types with inference for locals, errors as
values rather than exceptions, structs, interfaces, backtick raw strings, one
formatter for all code, cheap tasks, and a single executable from
`nomi build`. A Nomi program calls no Go packages of its own: the standard
library covers what Go's does, and a library that needs native code carries
it as WebAssembly and runs it through [std::wasm](/reference/wasm/). What
differs most: values never change, errors pass up with `try`, and a
type implements an interface by saying so.

The [cheat sheet](/cheat-sheet/) lists the rules in one place.

## Will trip you up

| Go | Nomi |
|---|---|
| `x := 1`, `var x int`, `x++` | `x = 1`, `x: Int = 1`. Nothing is mutable; a later `x = ...` binds the name again. |
| `func (s Shape) Area() int`, `s.Area()` | `fn area(shape: Shape) -> Int` in `Shape`'s body, `Shape.area(s)`: there are no method calls on a value |
| An interface is satisfied implicitly | `impl Interface for Type` |
| `nil` | `None`, from `Option<T>` |
| `func f() (int, string)`, `n, s := f()` | `fn f() -> (Int, String)`, a tuple, and `(n, s) = f()`. Its items are also read as `t.first`, `t.second`, ... |
| `if err != nil { return err }` | `try` before a `Result` or `Option` |
| `switch x { case 1: .. }` | `case x`, then an arm per line such as `1 -> ..`, then `end`; it must cover every value |
| `defer f.Close()` | `defer Reader.close_quietly(r)` on the line after opening. It runs when its block ends, where Go's waits for the function to return, and the checker requires it for a resource. `defer on error` runs only when the function fails. |
| `for i, x := range xs { .. }`, `for cond { .. }` | `Iter` functions: `Iter.each`, `Iter.map`, `Iter.reduce`, `Iter.with_index`. A loop over no collection is recursion or `Iter.loop`. |
| `float64(x)` | `Int.to_float(x)`. Nomi's `x as T` converts nothing: it only states a type the value already fits (`[] as List<String>`) |
| `a / b` panics when `b` is 0, and an `int` wraps on overflow | `/` on two `Int`s and `Int.remainder` take a `NonZeroInt` divisor, so the check for zero comes before the division: a literal other than 0 is one, and so is `b` after `if b == 0 then return ..`. Nomi has no `%` operator: Go's `a % b` is `Int.remainder(a, b)`, with the dividend's sign. An `Int` is exact at any size and never overflows. |
| `go f()`, `sync.WaitGroup` | `Task.spawn(scope, fn -> f())` inside `concurrent scope` ... `end`, which waits for its tasks. A function that spawns takes `scope` as a parameter. |
| `errgroup.Group` with `SetLimit(8)` | `Task.spawn_all(scope, xs, f, max_running: 8)`, then `Task.await_all_ok`, where the first `Err` cancels the rest, or `Task.await_all` for every result. |
| `context.WithTimeout`, `select` on `time.After`, or the first of several goroutines to answer | `timer.with_timeout(timeout, fn -> ..)`, `Err(TimedOut)` when the time runs out, and `Task.stream(xs, f, max_running: 8, ordered: False) \|> Iter.first()`, the first call to finish. Both cancel what is still running and wait for it to stop. |
| `time.NewTicker(d)` in a `for` loop | `timer.every(d, fn -> ..)`. The wait starts when a run ends, so runs never overlap. It repeats until the program shuts down or its task is canceled. |
| `make(chan T)`, `close(ch)`, `for v := range ch` | Nomi has no channel type. Values one task makes for another go through a `Stream`: `Stream.new(owner, fn emit -> ..)` runs the producer, `Emit.emit` hands over a value and waits while `buffer` values are unread, and `Stream.iter` reads until the producer returns. There is nothing to close. A request that wants an answer is an actor's `Actor.get_and_update`. |
| A pool of workers reading jobs from one channel | `Task.spawn_all(scope, jobs, f, max_running: 8)` under a `concurrent` block, or `jobs \|> Task.stream(f, max_running: 8)`, which reads the source only as fast as its results are read. |
| Several goroutines sending to one reader | Each sends to one actor: `Actor.send(log, fn lines -> [..lines, line])`. Its inbox keeps the changes in the order they arrived, and it makes them one at a time. See [Shared State](/shared-state/). |
| `context.WithValue(ctx, traceKey, id)` for a trace ID or the signed-in user | An app field replaced with `with App.trace_id = Some(id)`. Calls and tasks under it see it, and the old value is back when the block ends. A value middleware finds for a handler is an argument of the handler. See [App Fields](/app-fields/). |
| Dependencies built in `main` and passed to handlers in a struct | `fn boot() -> Result<App, String>` builds an `App` struct before `main` runs, and any function reads a field as `App.db`, with nothing passed down. A test replaces one with `with App.db = ..`. See [App Fields](/app-fields/). |

## Spelled differently

| Go | Nomi |
|---|---|
| `[]int{1, 2}`, `map[string]int{"a": 1}` | `[1, 2]`, `{"a" => 1}` |
| `Point{X: 1}` | `Point{x: 1}` |
| A capital exports a name, and a lower-case one stays in its package's directory | `pub` exports it. An unmarked name is seen by every file of its package, in every directory, so no `internal/` directory is needed; `private` keeps one to its file |
| A `[]Dog` is no `[]Speaker`; copy it in a loop | A `List<Dog>` passes where a `List<Speaker>` is expected, with nothing copied |
| `select` over several channels | `Task.stream(fn wait -> wait(), max_running: n, ordered: False) \|> Iter.first()` on a list of `n` functions that each wait for one thing and answer one type, such as an enum of what happened; `timer.with_timeout` for a timeout |
| `fmt.Sprintf("%d items", n)` | `"${n} items"` |
| `decimal.RequireFromString("1.50")` from `shopspring/decimal` | `1.50d`, a `Decimal` literal, in the language: `0.1d + 0.2d == 0.3d`. See [Exact arithmetic with `Decimal`](/scalars-and-strings/#exact-arithmetic-with-decimal). |
| `func Map[T any](..)` | `fn map<T>(..)` |
| `func IsValid(f Form) bool` | `fn valid?(form: Form) -> Bool`: a function that returns `Bool` must end in `?`, a `Bool` value may, and no other name may. |
| `_test.go` files | `test "name"` ... `end` blocks beside the code |
| `import "app/db/posts"`, then `posts.Find(1)` | `import db::posts`, then `posts.find(1)`; where `posts` is taken, `import db` imports the directory and `db::posts.find(1)` reaches the file, instead of an import alias |
| `mux.HandleFunc("GET /users/{id}", show)`, then `r.PathValue("id")` | `Route.to_with("GET /users/{id}", show)` with `fn show(Request, user: {id: Int}) -> Response`. The handler gets `user.id` already parsed, `/users/ann` gets a 404, and the pattern is checked when the program is. `Route"GET /users/{id}"` on its own has a `String` field, as `PathValue` returns. See [HTTP](/http/#handlers-and-routes) and [Frontends](/frontends/). |

## Subtypes

In Go, `func NewPort(n int) (Port, error)` and a comment asking callers to
use it are a convention: `Port(0)` still compiles. A Nomi `subtype` puts the
rule in the type. A literal is checked when the program compiles, any other
value goes through `Port.option_from`, which returns an `Option<Port>`, and a
`Port` is still an `Int` wherever one is expected. A check the code already
makes counts too: inside `if n >= 1 and n <= 65535`, `n` is a `Port`. See
[Validated Types & Subtypes](/validated-types-and-subtypes/).

```nomi-run
subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

fn main()
    dbg listen(8080)
    dbg open(70000)
end

fn listen(port: Port) -> String
    "listening on ${port}"
end

fn open(n: Int) -> String
    case Port.option_from(n)
        Some(port) -> listen(port)
        None       -> "${n} is not a port"
    end
end
```
<!-- expect
dbg line 6: listen(8080) = "listening on 8080"
dbg line 7: open(70000) = "70000 is not a port"
-->

## The same program

```go
func countWords(text string) map[string]int {
	counts := map[string]int{}
	for _, w := range strings.Fields(text) {
		counts[strings.ToLower(w)]++
	}
	return counts
}

func parsePort(s string) (int, error) {
	n, err := strconv.Atoi(s)
	if err != nil {
		return 0, fmt.Errorf("not a number: %s", s)
	}
	if n < 1 || n > 65535 {
		return 0, fmt.Errorf("out of range: %d", n)
	}
	return n, nil
}
```

```nomi-run
// FILE: words.nomi
fn count_words(text: String) -> Map<String, Int>
    text
    |> String.words()
    |> Iter.map(String.lowercase)
    |> Iter.frequencies()
end

fn parse_port(text: String) -> Result<Int, String>
    n =
        text
        |> String.to_int()
        |> try Option.to_result("not a number: ${text}")

    if n < 1 or n > 65535 then
        Err("out of range: ${n}")
    else
        Ok(n)
    end
end

// FILE: words_test.nomi
import words.{count_words, parse_port}

test "the same program"
    assert count_words("the The cat") == {"the" => 2, "cat" => 1}
    assert parse_port("8080") == Ok(8080)
    assert parse_port("x") == Err("not a number: x")
    assert parse_port("0") == Err("out of range: 0")
end
```
<!-- expect
ok the same program
test result: ok. 1 passed, 0 failed
-->

`Iter.frequencies` counts each value into a new map, where the Go loop
changes one map in place. `||` and `&&` are written `or` and `and`.
