---
title: Coming from Go
description: What carries over from Go to Nomi, what Nomi does not have, and the same program written in both.
---

Much of Go carries over: static types with inference for locals, errors as
values, structs, interfaces, one formatter for all code, cheap tasks, and a
single executable. What differs most is that no value ever changes, an error
passes up with `try`, and a type says which interfaces it implements. Every
function is called through its owner, as in `String.trim(s)`.

The [Cheat Sheet](/cheat-sheet/) lists the rules most often written wrong, and
the [Language Tour](/tour/) teaches the language in order.

## What Nomi does not have

- **Assignment to a field, an element or a pointer.** Every value is
  immutable.
- **`nil` and zero values.** A struct literal gives every field that has no
  default.
- **Method calls.** There is no `value.Method()`.
- **`for`.** `Iter` functions, recursion and `Iter.loop` do its work.
- **Channels and `select`.** Streams, actors and `Task` functions do their
  work.
- **Go packages and cgo.** A library that needs native code carries it as
  WebAssembly and runs it through [std::wasm](/std/wasm/).

## Values and calls

| Go | Nomi |
|---|---|
| `x := 1`, `var x int = 1` | `x = 1`, `x: Int = 1`. A later `x = ...` binds the name again. |
| `n := 0`, then `if c { n = 1 }` | `n = if c then 1 else 0`. A binding inside a branch or a lambda is a new one, as `:=` in an inner block is. |
| `Point{X: 1}`, `p.X++` | `Point{x: 1}`, `{..p, x: old + 1}`. The second is a new struct, and `old` is the field's current value. |
| `strings.TrimSpace(s)`, `shape.Area()` | `String.trim(s)`, `Shape.area(shape)` |
| `func f() (int, string)`, `n, s := f()` | `fn f() -> (Int, String)` returns a tuple, and `(n, s) = f()` takes it apart. `t.first` and `t.second` read its items. |
| `a && b`, `!a` | `a and b`, `not a` |
| `float64(x)` | `Int.to_float(x)`. Nomi's `x as T` converts nothing: it states a type the value already fits (`[] as List<String>`). |
| `a / b` panics when `b` is 0, and an `int` wraps on overflow | The divisor must be one the compiler knows is not zero: a literal, or `b` after `if b == 0 then return ..`. Go's `a % b` is `Int.remainder(a, b)`. An `Int` has no size limit, so it never overflows. |
| `decimal.RequireFromString("1.50")` from `shopspring/decimal` | `1.50d`, a [`Decimal`](/tour/scalars-and-strings/#exact-arithmetic-with-decimal) literal: `0.1d + 0.2d == 0.3d` |
| `fmt.Sprintf("%d items", n)` | `"${n} items"` |
| `func IsValid(f Form) bool` | `fn valid?(form: Form) -> Bool`. A function that returns `Bool` must end in `?`, a `Bool` value may, and no other name may. |

## Errors and absence

| Go | Nomi |
|---|---|
| `nil` | `None`, in an `Option<T>` |
| `n, err := f()`, then `if err != nil { return err }` | `n = try f()`, where `f` returns a `Result<Int, E>` |
| `errors.Is`, `errors.As` | The error type is an enum, and `case` matches its variants |
| `fmt.Errorf("load: %w", err)` | `f() \|> try Result.map_err(fn e -> "load: ${e}")` |
| `panic`, `recover` | `must f()` traps on an `Err` or a `None`. A trap ends its task, and nothing in that task catches it. [No Runtime Errors](/tour/runtime-failures/) lists what can trap. |
| `defer f.Close()`, which waits for the function to return | `defer Reader.close_quietly(r)` on the line after opening. It runs when its block ends, and the compiler requires it for a resource. `defer on error` runs only when the function fails. |

## Types and interfaces

| Go | Nomi |
|---|---|
| `func (s Shape) Area() int` | `fn area(shape: Shape) -> Int` in the body of `struct Shape`, after the fields |
| A type with the right methods satisfies an interface | `impl Speaker for Dog`, a block that holds the functions |
| `const` with `iota`, or an interface with a type per case | An `enum`, whose variants may carry data |
| `switch x { case 1: .. }` | `case x`, an arm per line such as `1 -> ..`, then `end`. It must cover every value. |
| `switch { case n < 0: .. }` | `case` alone on its line, then arms such as `n < 0 -> ..` |
| `func Larger[T cmp.Ordered](a, b T) T` | `fn larger<T>(a: T, b: T) -> T where T: Comparable` |
| A `[]Dog` is no `[]Speaker`; copy it in a loop | A `List<Dog>` passes where a `List<Speaker>` is expected, with nothing copied |
| `type UserID int` | `type UserId Int end`. A bare `5` does not pass for one: write `UserId(5)`. |

In Go, `func NewPort(n int) (Port, error)` and a comment asking callers to use
it are a convention, and `Port(0)` still compiles. A Nomi
[`subtype`](/tour/validated-types-and-subtypes/#subtypes) puts the rule in the type.
A literal is checked when the program compiles, and any other value goes
through `Port.option_from`, which returns an `Option<Port>`. A `Port` is still
an `Int` wherever one is expected.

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

## Collections and iteration

| Go | Nomi |
|---|---|
| `[]int{1, 2}`, `map[string]int{"a": 1}` | `[1, 2]`, `{"a" => 1}`. `[1, 2]` is a `List`, or a `Vector` or `Set` where one is expected. |
| `xs[i]`, `v, ok := m[k]` | `Vector.get(xs, i)` and `Map.get(m, k)`, which return an `Option` |
| `append(xs, x)`, `m[k] = v` | `[..xs, x]`, `{..m, k => v}`, new collections |
| `for i, x := range xs { .. }` | `Iter.each(xs, fn x -> ..)`, `Iter.map`, `Iter.reduce`. `Iter.with_index(xs)` adds the index. |
| `for cond { .. }` | Recursion, or [`Iter.loop`](/tour/iteration-and-loops/) with `break` |

## Concurrency

| Go | Nomi |
|---|---|
| `go f()` with a `sync.WaitGroup` | `Task.spawn(scope, f)` and `Task.await(task)` inside `concurrent scope` ... `end`. The block waits for its tasks. A function that starts tasks takes `scope` as a parameter. See [Tasks](/tour/tasks/). |
| `errgroup.WithContext` and `SetLimit(8)` | `Task.map_ok(xs, f, max_running: 8)`, where the first `Err` cancels the rest, or `Task.map` for every result |
| A pool of workers reading jobs from one channel | `jobs \|> Task.map(f, max_running: 8)`, which reads `jobs` only as fast as its results are read |
| `context.WithTimeout` | `Task.with_timeout(d, f)`, which is `Err(TimedOut)` when the time runs out and cancels the call |
| `select`, for the first of several | `Task.map` with `ordered: False`, then `Iter.first()`: [the first result](/tour/tasks/#the-first-result). It cancels the other calls. |
| `make(chan T)`, `close(ch)`, `for v := range ch` | `Stream.new(scope, fn out -> ..)`. `Emitter.emit(out, v)` waits until the reader takes the value, as an unbuffered channel does, and `buffer: n` gives it room. The stream ends when its function returns. See [Values that arrive over time](/tour/tasks/#values-that-arrive-over-time). |
| A `sync.Mutex`, or one goroutine that owns the state | An `Actor` holds the value and makes one change at a time: `Actor.update(hits, fn n -> n + 1)`. See [Shared State](/tour/shared-state/). |
| `time.NewTicker(d)` in a `for` loop | `Task.every(d, f)`. It waits `d` after each run, so runs never overlap. |
| A `go f()` that outlives the request | `Task.spawn(App.scope, f)`, on the program's scope. See [Background Work](/tour/background-work/). |

## Setup and effects

| Go | Nomi |
|---|---|
| Dependencies built in `main` and passed to handlers in a struct | `fn boot(startup: Startup) -> Result<App, String>` builds an `App` struct before `main` runs. Any function reads a field as `App.db`, and a test replaces one with `with App.db = ..`. See [App Fields](/tour/app-fields/). |
| `context.WithValue(ctx, traceKey, id)` | `with App.trace_id = Some(id)`. The calls and tasks under it see the value, and the old one is back when the block ends. |
| `mux.HandleFunc("GET /users/{id}", show)`, then `r.PathValue("id")` | `Route.to_with("GET /users/{id}", show)` with `fn show(Request, user: {id: Int}) -> Response`. `user.id` is already an `Int`, `/users/ann` gets a 404, and the compiler checks the pattern. See [HTTP](/tour/http/#handlers-and-routes). |

A Go module can open a file or a connection, and nothing in `go.mod` says so.
The Nomi compiler follows every call, so it knows which functions reach files,
the network or the clock. `nomi.toml` can list the effects your own code and
each dependency may have, and a program with any other effect does not
compile. See [Effects](/tour/effects/).

## Tests, tools and packages

| Go | Nomi |
|---|---|
| `func TestArea(t *testing.T)` in a `_test.go` file | `test "name"` ... `end`, beside the code or in a file such as `shapes_test.nomi`. See [Testing](/tour/testing/). |
| Table-driven tests with `t.Run` | [`subtests`](/tour/testing/#subtests) over rows |
| `import "app/db/posts"`, then `posts.Find(1)` | `import db::posts`, then `posts.find(1)`. A file is the unit of import, not a directory. |
| A capital exports a name, and `internal/` limits who sees it | An unmarked name is seen by every file of its package, in every directory. `pub` opens it to other packages, and `private` keeps it to its file. |
| `go run`, `go vet`, `gofmt` | `nomi run`, `nomi check`, `nomi fmt` |
| The cached result of a passing package | `nomi test` [does not run a test again](/tooling/running-tests/#unchanged-tests) when it has no effects and no code it reaches changed |
| `GOOS=linux GOARCH=arm64 go build` | `nomi build --target linux/arm64`, which writes one executable: the Nomi VM with your compiled program |
| `go.mod`, `go.sum`, `go get` | `nomi.toml`, `nomi.lock`, and `nomi add github.com/owner/name`. A package is a git repository with version tags. See [Packages](/tooling/packages-and-dependencies/). |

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

`Iter.frequencies` counts each value into a new map, where the Go loop changes
one map in place. `Option.to_result` gives a `None` its error text, and `try`
returns that `Err` from `parse_port`.
