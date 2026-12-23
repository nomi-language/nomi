---
title: "Concurrency"
description: "Run work at the same time: one function over a list, a few different things in a `concurrent` block, what happens when a task goes wrong, and how to stop work early."
---

A program often has several things it could do at the same time: read three
files, or ask two services and wait for both. In Nomi each one runs as a
*task*, a function that runs at the same time as the code that started it.
Tasks are cheap, so a program can run thousands of them.

This page covers work that ends before your function returns. Two pages
build on it:

- [Shared State](/shared-state/) is for state that changes while the program
  runs, such as a counter or a cache. A task of its own, called an
  actor, holds it.
- [Background Work](/background-work/) is for work that goes on after your
  function returns.

## One function over a list

Often you have a list, and you want to do the same thing to every item.
[`Task.map`](/reference/tasks/#taskmap) does that. It is `Iter.map` with each
call in a task of its own, so the calls run at the same time. This program
counts the words in three files:

```nomi-run
// FILE: main.nomi
import
    std::fs
    std::io
    std::tasks.Task
end

fn main()
    counts =
        ["b.txt", "a.txt", "missing.txt"]
        |> Task.map(words)
        |> Iter.to_list()

    dbg counts
end

// How many words a file holds.
fn words(path: String) -> Result<Int, io.Error>
    path
    |> try fs.read_text()
    |> String.words()
    |> Iter.count()
    |> Ok()
end

// FILE: a.txt
the cat sat
on the mat

// FILE: b.txt
a dog
```
<!-- expect
dbg line 13: counts = [Ok(2), Ok(6), Err(NotFound{path: "missing.txt"})]
-->

- The results are in the same order as the list. The call for `missing.txt`
  has nothing to read, so it may finish before the other two. Its result
  still comes last.
- The missing file gives an `Err` in the list. The other two files are still
  counted.

`Task.map` doesn't run every call at once. By default it runs as many at a
time as the machine has CPU cores, and starts the next call when one
finishes.

A task costs almost nothing, but the thing it talks to has a limit. Ten
thousand database queries at once would use up every connection. When you
know what the other side can handle, say so with `max_running`:

```nomi
users |> Task.map(send_welcome, max_running: 20)
```

Good numbers are the size of your database pool, or what an API's rate limit
allows.

Like `Iter.map`, `Task.map` does nothing until you read its results. In the
program above, `Iter.to_list()` reads them. If you don't need the results and only
want the calls to happen, end the pipe with `Iter.run()`:

```nomi
users |> Task.map(send_welcome) |> Iter.run()
```

### Stopping at the first `Err`

Sometimes one failure means the whole batch is no use.
[`Task.map_ok`](/reference/tasks/#taskmap_ok) stops at the first
`Err`. With the same files:

```nomi
["b.txt", "a.txt", "missing.txt"] |> Task.map_ok(words)
// Err(NotFound{path: "missing.txt"})
```

If every call returns `Ok`, you get `Ok` with all the values, in the order of
the list. If one returns an `Err`, the other calls are stopped and you get
that `Err`.

Unlike `Task.map`, it runs as soon as you call it, so there is nothing
to read afterward.

## Different things at once

`Task.map` calls one function many times. To run two or three different
functions at the same time, start each one yourself inside a `concurrent`
block. This program looks up a customer's name and their order count
together:

```nomi-run
import
    std::duration.Duration
    std::tasks.Task
    std::timer
end

fn main()
    summary =
        concurrent scope
            name = Task.spawn(scope, fn -> fetch_name(7))
            orders = Task.spawn(scope, fn -> count_orders(7))
            "${Task.await(name)} has ${Task.await(orders)} orders"
        end

    dbg summary
end

// Each stands in for a slow query.
fn fetch_name(_id: Int) -> String
    timer.sleep(Duration.milliseconds(50))
    "Ada"
end

fn count_orders(_id: Int) -> Int
    timer.sleep(Duration.milliseconds(50))
    3
end
```
<!-- expect
dbg line 15: summary = "Ada has 3 orders"
-->

Each lookup takes 50 ms. The two run at the same time, so the whole block
also takes about 50 ms.

- `concurrent scope` ... `end` is the block. Like an `if`, it has a value:
  its last line.
- [`Task.spawn(scope, fn -> ...)`](/reference/tasks/#taskspawn) starts a
  function as a task. It doesn't wait. It gives you back a `Task<T>`, which
  stands for the result that is coming.
- [`Task.await(task)`](/reference/tasks/#taskawait) waits for that task to
  finish and gives you its result.

Every task runs in a *scope*, and cannot outlive it. When the scope ends,
the task has finished or is stopped. Here the scope is the block's, and
`scope` is the name you use to refer to it.

The compiler holds you to two rules. You must await or cancel every task you
start, and a task can't be passed out of its block. Together they mean that
when the block ends, none of its tasks are still running.

A function takes a scope when what it starts is still running after the
call returns. `Task.spawn` returns right away and its task runs on, so you
tell it which scope the task runs in.

`Task.map` took no scope. Its tasks run only while you read its
results, and they are all finished when the reading is done. Nothing is left
for a scope to look after. That holds inside a `concurrent` block too:
`Task.map` there doesn't use the block's scope.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A task you bind to a name is awaited or canceled on every path to the end
  of the block. An await in only one branch of an `if` does not count.
- For a task nobody awaits, write `_ = Task.spawn(scope, fn -> ...)`. Its
  body returns `Unit`, and the block waits for it at its end.
- `return`, `try`, `break` and `continue` in the block act on the function or
  the loop around it, as in an `if`. The block's tasks have stopped by then.
- A function that starts tasks for its caller's block takes the block's
  scope as a parameter, `scope: ConcurrentScope`.

Spec: [`concurrent` and tasks](/spec/concurrency/#concurrent-and-tasks),
[Static guarantees](/spec/concurrency/#static-guarantees).

</div>

## When a task goes wrong

A task can go wrong in two ways. It can return an `Err`, or it can trap.

### It returns an `Err`

An `Err` is an ordinary value, so `Task.await` gives it to you like any other
result, and you decide what to do with it.

If you put `try` in front of the await, an `Err` returns from the function
the block is in, as `try` does anywhere. The block stops its other tasks
first:

```nomi-run
import
    std::duration.Duration
    std::tasks.Task
    std::timer
end

fn main()
    dbg run_both()
end

fn run_both() -> Result<Int, String>
    concurrent scope
        short = Task.spawn(scope, short_fail)
        long = Task.spawn(scope, long_sleep)
        n = try Task.await(short)
        _ = try Task.await(long)
        Ok(n)
    end
end

fn short_fail() -> Result<Int, String>
    timer.sleep(Duration.milliseconds(10))
    Err("boom")
end

fn long_sleep() -> Result<Int, String>
    timer.sleep(Duration.seconds(5))
    Ok(0)
end
```
<!-- expect
dbg line 8: run_both() = Err("boom")
-->

`run_both` returns after about 10 ms. It doesn't wait five seconds for `long`,
because `long` was stopped.

The order of the awaits matters. The block only finds out about an `Err` when
you await the task that returned it. If you swap the two awaits, the program
waits five seconds for `long`, and only then sees that `short` failed. So
await first the task that is most likely to fail.

Spec: [Errors and cancellation](/spec/concurrency/#errors-and-cancellation).

### It traps

A trap stops the code that hit it. A `must` on `None` traps, and so do `todo`
and `unreachable`
([Where a run can still stop](/runtime-failures/#where-a-run-can-still-stop)).
A task that traps has *failed*. It stopped partway, so it has no result.

`Task.await` has nothing to give you for a failed task, so it traps too. That
trap stops the block, and then the function the block is in. If nothing handles it, the program
ends with a report.

To handle a failed task instead, use
[`Task.outcome`](/reference/tasks/#taskoutcome) in place of `Task.await`. It
also waits for the task, but it never traps. It tells you how the task
ended:

```nomi
case Task.outcome(worker)
    .Completed(v) -> io.print("done: ${v}")
    .Canceled     -> io.print("we stopped it")
    .Failed(e)    -> io.print("broke: ${e}")
end
```

| Outcome | Meaning |
| --- | --- |
| `Completed` | The function returned a value. That value may be an `Err`. |
| `Canceled` | Something stopped it. |
| `Failed` | It trapped. |

Spec: [Failures](/spec/concurrency/#failures).

## Stopping work early

Sometimes you don't need a task to finish. You already have what you need,
or it has taken too long. This section shows three ways to stop work. In each
one, Nomi stops the tasks and waits until they have really stopped, so
nothing keeps running behind your back.

### The first result

By default, `Task.map` gives results in the order of the list. With
`ordered: False` it gives each result as soon as its call finishes. The first
result you read is then from whichever call was fastest:

```nomi-run
import
    std::duration.Duration
    std::tasks.Task
    std::timer
end

fn main()
    fastest =
        [("eu", 300), ("us", 20), ("ap", 600), ("sa", 150)]
        |> Task.map(ask, max_running: 4, ordered: False)
        |> Iter.first()

    dbg fastest
end

// Stands in for a request to a mirror that takes `delay` ms to respond.
fn ask((mirror, delay): (String, Int)) -> String
    timer.sleep(Duration.milliseconds(delay))
    mirror
end
```
<!-- expect
dbg line 13: fastest = Some("us")
-->

All four mirrors are asked at the same time. `us` responds first, after
20 ms. `Iter.first` reads that one result and stops, and the other three
calls are then stopped too. For the first two results, use `Iter.take(2)`
in its place.

`max_running: 4` makes sure all four are asked at once, whatever the machine.
With `max_running: 1`, only the first mirror would be asked.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- Reading the results a second time runs the calls again.
- To wait for the first of several different things, put a function for each
  in a list. They must all return the same type, so wrap their results in an
  enum of your own. Here that is `Arrived`, with a variant for an order and
  one for a refund:

  ```nomi
  next =
      [fn -> Arrived.Order(next_order()), fn -> Arrived.Refund(next_refund())]
      |> Task.map(fn wait -> wait(), max_running: 2, ordered: False)
      |> Iter.first()
  ```

</div>

### A time limit

[`timer.with_timeout`](/reference/timer/#timerwith_timeout) runs a function
and stops it if it takes too long. You get `Ok` with the function's result,
or `Err(TimedOut)`:

```nomi-run
import
    std::duration.Duration
    std::timer
end

fn main()
    limit = Duration.milliseconds(200)
    dbg timer.with_timeout(limit, fn -> fetch_rates(10))
    dbg timer.with_timeout(limit, fn -> fetch_rates(5_000))
end

// Stands in for a request that takes `delay` ms.
fn fetch_rates(delay: Int) -> String
    timer.sleep(Duration.milliseconds(delay))
    "today's rates"
end
```
<!-- expect
dbg line 8: timer.with_timeout(limit, fn -> fetch_rates(10)) = Ok("today's rates")
dbg line 9: timer.with_timeout(limit, fn -> fetch_rates(5_000)) = Err(TimedOut)
-->

The second call gives up after 200 ms. `fetch_rates` is stopped; it doesn't
keep running for the other 4.8 seconds.

The function can be anything, and it doesn't have to use tasks. The same call
limits a database query, an HTTP request, a wait on an actor, or a slow
calculation.

To give several tasks one time limit, put the `concurrent` block inside the
function:

```nomi
timer.with_timeout(Duration.seconds(2), fn ->
    concurrent scope
        name = Task.spawn(scope, fn -> fetch_name(7))
        orders = Task.spawn(scope, fn -> count_orders(7))
        (Task.await(name), Task.await(orders))
    end
end)
```

### Canceling one task

[`Task.cancel`](/reference/tasks/#taskcancel) stops one task and leaves the
others running. This program looks up a price in two places at once: a cache,
which is fast, and a request, which is slow. If the cache has the price, the
request is no longer needed:

```nomi-run
import
    std::duration.Duration
    std::tasks.Task
    std::timer
end

fn main()
    price =
        concurrent scope
            cached = Task.spawn(scope, read_cache)
            fresh = Task.spawn(scope, fetch_price)

            case Task.await(cached)
                Some(price) ->
                    Task.cancel(fresh)
                    price

                None ->
                    Task.await(fresh)
            end
        end

    dbg price
end

fn read_cache() -> Option<Int>
    Some(120)
end

fn fetch_price() -> Int
    // Stands in for a slow request.
    timer.sleep(Duration.seconds(30))
    125
end
```
<!-- expect
dbg line 23: price = 120
-->

The program finishes right away. It doesn't wait 30 seconds for `fetch_price`.
If the cache had answered `None`, `main` would have waited for the request
instead.

A canceled task has no result, so you can't `Task.await` it.
[`Task.outcome`](/reference/tasks/#taskoutcome) tells you how any task ended,
and for this one it answers `Canceled`.

### What canceling does

You never write code to check whether a task was canceled. A canceled task
stops by itself the next time it calls a function, goes around a loop, or
waits for something. Its `defer` calls still run. Any tasks it started in
blocks of its own are stopped too.

A task that is stopped halfway can't leave a value half changed, because
values in Nomi never change. But anything it already wrote to a file or a
database stays written.

Spec: [Safe points](/spec/concurrency/#safe-points).

## Values that arrive over time

Some work produces many values, one after another: pages of search results,
notifications from a database, changes to a watched folder.

Often you need no task for that. `fs.lines(path)` gives you a file's lines one
at a time, and so does every lazy `Iter`: each value is made when you ask for
it ([Files](/files/)).

A [`Stream`](/reference/streams/) is for the case where a task should make
the values while you handle them. You give it a function that makes the
values, and it runs that function as a task. Like any task, it needs a scope
to run in, which is `Stream.new`'s first argument:

```nomi-run
import
    std::duration.Duration
    std::streams.{Emitter, Stream}
    std::timer
end

fn main()
    concurrent scope
        pages = Stream.new(scope, fetch_pages)
        Iter.each(pages, fn page -> dbg page)
    end
end

// Hands over each page of names as soon as it has it.
fn fetch_pages(out: Emitter<List<String>>)
    Iter.each(1..=3, fn number ->
        Emitter.emit(out, fetch_page(number))
    end)
end

// Stands in for a slow request to a search service.
fn fetch_page(number: Int) -> List<String>
    timer.sleep(Duration.milliseconds(20))

    case number
        1 -> ["Ada", "Ben"]
        2 -> ["Cy", "Dee"]
        _ -> ["Eve"]
    end
end
```
<!-- expect
dbg line 10: page = ["Ada", "Ben"]
dbg line 10: page = ["Cy", "Dee"]
dbg line 10: page = ["Eve"]
-->

The search has three pages of names, and each takes a while to fetch.
`fetch_pages` calls `Emitter.emit` with each page as soon as it has it.
`main` prints the first page while the second is still being fetched.

`fetch_pages` is never more than one page ahead of `main`. `Emitter.emit`
waits until `main` takes the page, so `fetch_pages` fetches the next page
while `main` handles this one, and then waits. A slow reader slows the
producer down, and pages never pile up in memory.

When the values are small and there are many of them, such as rows from a
database, give the stream room to run further ahead: `buffer: 100` lets a
hundred values wait unread.

Here `main` reads all three pages. It doesn't have to. A stream's task is
stopped when its block ends, so if `main` read two pages and left the block,
`fetch_pages` would be stopped there, and `main` would not wait for the third
page.

A stream is an `Iter`, so you can pass it to `Iter.each`, `Iter.map` and the
other `Iter` functions. One thing differs from a list: a stream gives each
value only once. After `Iter.take(pages, 2)`, the next read gets the third
page.

`Task.map` takes any `Iter`, so it takes a stream too. This saves
each page in a task of its own, two pages at a time:

```nomi
Stream.new(scope, fetch_pages)
|> Task.map(save_page, max_running: 2)
|> Iter.run()
```

`Task.map` doesn't read the whole stream first. It takes a page when
one of its two places is free, so `fetch_pages` is never far ahead of the
work. That makes it safe on a stream with no end, such as incoming
connections.

Some std functions give you a stream.
[`signals.stream`](/reference/signals/) is a stream of the signals the
process receives, and a file watcher's `Watcher.events` is a stream of
changes to files.

Spec: [Streams](/spec/concurrency/#streams).

## The program's scope

Every task on this page ran in a scope that ended while you waited: a block's,
or the one `Task.map` makes for itself. A program has a scope of its own too.
It exists before `boot` runs, and it lasts until the program has shut down.

`boot` receives it when it declares a `scope: ConcurrentScope` parameter. Store it
in your app struct, and any function can reach it
([App Fields](/app-fields/)):

```nomi
struct App
    scope: ConcurrentScope
end

fn boot(scope: ConcurrentScope) -> Result<App, String>
    Ok(App{scope:})
end
```

What you start in that scope keeps running after your function returns:

```nomi
_ = Task.spawn(App.scope, fn -> record_audit(id))
```

The next two pages use it. [Shared State](/shared-state/) keeps actors in it,
and [Background Work](/background-work/) runs tasks in it.

## Which one to use

| You want | Use |
| --- | --- |
| One function's result for every item of a list | `Task.map` |
| The same, stopping at the first `Err` | `Task.map_ok` |
| Several different results | `Task.spawn` and `Task.await` in a `concurrent` block |
| The first result, or the first few | `Task.map` with `ordered: False` |
| A time limit | `timer.with_timeout` |
| Values from one task as it makes them | `Stream.new` |
| State that changes while the program runs | An actor ([Shared State](/shared-state/)) |
| Work that goes on after you return | A task on the program's scope ([Background Work](/background-work/)) |

[Shared State](/shared-state/) is next. It shows how to keep state that
changes while the program runs.
