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

- [Background Work](/background-work/) is for work that goes on after your
  function returns.
- [Shared State](/shared-state/) is for state that changes while the program
  runs, such as a counter or a cache. A task of its own, called an
  actor, holds it.

## One function over a list

The most common need is the same work for every item of a list.
[`Task.spawn_all`](/reference/tasks/#taskspawn_all) runs a function on every
item, each call in a task of its own. This program counts the words of three
files at once:

```nomi-run
// FILE: main.nomi
import
    std::fs
    std::io
    std::tasks.Task
end

fn main()
    ["b.txt", "a.txt", "missing.txt"]
    |> Task.spawn_all(words, max_running: 8)
    |> Iter.to_list()
    |> dbg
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
dbg line 11:
  ["b.txt", "a.txt", "missing.txt"]
  |> Task.spawn_all(words, max_running: 8)
  |> Iter.to_list()
  = [Ok(2), Ok(6), Err(NotFound{path: "missing.txt"})]
-->

- The results come in the order of the list, whichever call finished first.
- An `Err` is a result like any other. The missing file doesn't stop the
  other two.
- `max_running: 8` lets at most eight calls run at once.

`max_running` is required. Tasks are cheap, but what they talk to is not: ten
thousand queries at once use up the connection pool. Choose what the service
behind the tasks can take, such as a database pool's size or an API's rate
limit. For work that only uses the CPU, use the number of cores. If you don't
know, start low. A limit that is too low is only slower.

`Task.spawn_all` is lazy, as `Iter.map` is: nothing runs until something reads
the results. When you want only what the calls do, read the results with
`Iter.each`:

```nomi
users |> Task.spawn_all(send_welcome, max_running: 8) |> Iter.each(fn _ -> Unit)
```

### Stopping at the first `Err`

[`Task.spawn_all_ok`](/reference/tasks/#taskspawn_all_ok) is for a batch where
one `Err` makes the rest useless. With the same files:

```nomi
["b.txt", "a.txt", "missing.txt"] |> Task.spawn_all_ok(words, max_running: 8)
// Err(NotFound{path: "missing.txt"})
```

It returns `Ok` with every value in order, or the first `Err` to arrive, and
it stops the calls still running before it returns. It is not lazy: it has to
run the calls to know which of the two to return.

## Different things at once

`Task.spawn_all` is one function, many times. When the pieces of work differ,
start each one yourself in a `concurrent` block. This program looks up two
things at once:

```nomi-run
import
    std::duration.Duration
    std::io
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

    io.print(summary)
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
Ada has 3 orders
-->

Each lookup takes 50 ms, and so does the block, since they run at the same
time.

- `concurrent scope` ... `end` is the block. Its value is its last
  expression.
- [`Task.spawn(scope, fn -> ...)`](/reference/tasks/#taskspawn) starts the
  function as a task and returns a `Task<T>` at once.
- [`Task.await(task)`](/reference/tasks/#taskawait) waits for the task and
  returns its result.

Every task has an *owner*, which waits for the task and stops it when it is no
longer needed. Here the owner is the block, and `scope` is its name. The
compiler checks that you await or cancel every task you start, and that no
task leaves the block. So when the block ends, all its tasks have ended too.

`Task.spawn_all` needs no block because it opens one of its own.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A task you bind to a name is awaited or canceled on every path to the end
  of the block. An await in only one branch of an `if` does not count.
- For a task nobody awaits, write `_ = Task.spawn(scope, fn -> ...)`. Its
  body returns `Unit`, and the block waits for it at its end.
- `return`, `try`, `break` and `continue` in the block leave the block, as in
  a lambda, not the function around it.
- A function that starts tasks for its caller's block takes the scope as a
  parameter, `scope: Scope`.

Spec: [`concurrent` and tasks](/spec/concurrency/#concurrent-and-tasks),
[Static guarantees](/spec/concurrency/#static-guarantees).

</div>

## When a task goes wrong

A task can go wrong in two ways, and they are handled differently.

### It returns an `Err`

An `Err` is a value, so `Task.await` hands it to you like any other result.
When a `try` on an await sees one, it leaves the block. The block then
cancels its other tasks, waits for them to stop, and returns the error:

```nomi-run
import
    std::duration.Duration
    std::tasks.Task
    std::timer
end

fn main()
    outcome =
        concurrent scope
            short = Task.spawn(scope, short_fail)
            long = Task.spawn(scope, long_sleep)
            n = try Task.await(short)
            _ = try Task.await(long)
            Ok(n)
        end

    dbg outcome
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
dbg line 17: outcome = Err("boom")
-->

The block returns after about 10 ms, and the five-second sleep is canceled.

The block sees an `Err` only when you await the task that returned it. Swap
the two awaits, and the program waits the full five seconds for `long` before
it returns `Err("boom")`. So await first the task you most want to hear from.
`Task.spawn_all_ok` has no such order: it sees the first `Err` as soon as it
arrives.

Spec: [Errors and cancellation](/spec/concurrency/#errors-and-cancellation).

### It traps

A trap is a stop your code asked for, such as a `must` on `None`, a `todo` or
an `unreachable`
([Where a run can still stop](/runtime-failures/#where-a-run-can-still-stop)).
A task that traps has *failed*, and has no value to return.

So `Task.await` on a failed task traps too. The trap passes to the block, and
from the block to the function around it. If nothing handles it, the program
ends with a report.

[`Task.outcome`](/reference/tasks/#taskoutcome) handles it. It waits as
`Task.await` does, returns how the task ended, and never traps:

```nomi
case Task.outcome(worker)
    .Completed(v) -> io.print("done: ${v}")
    .Canceled     -> io.print("we stopped it")
    .Failed(e)    -> io.print("broke: ${e}")
end
```

| Outcome | Meaning |
| --- | --- |
| `Completed` | The function returned. An `Err` it returned counts too. |
| `Canceled` | Something stopped it. |
| `Failed` | It trapped. |

Spec: [Failures and restarts](/spec/concurrency/#failures-and-restarts).

## Stopping work early

Sometimes the work is no longer needed: you have your answer, or the time
ran out. In each case below, Nomi cancels the tasks still running and waits
for them to stop, so nothing is left behind.

### The first answer

With `ordered: False`, `Task.spawn_all` gives each result as its call
finishes, so the first one you read is the fastest:

```nomi-run
import
    std::duration.Duration
    std::tasks.Task
    std::timer
end

fn main()
    answers =
        [("eu", 300), ("us", 20), ("ap", 600), ("sa", 150)]
        |> Task.spawn_all(ask, max_running: 4, ordered: False)

    first = Iter.first(answers)
    dbg first

    first_two = answers |> Iter.take(2) |> Iter.to_list()
    dbg first_two
end

// Stands in for a request to a mirror that takes `delay` ms to answer.
fn ask((mirror, delay): (String, Int)) -> String
    timer.sleep(Duration.milliseconds(delay))
    mirror
end
```
<!-- expect
dbg line 13: first = Some("us")
dbg line 16: first_two = ["us", "sa"]
-->

When you stop reading, the calls still running are canceled. Each read of
`answers` asks the mirrors again.

Here `max_running` is how many calls compete, so set it to at least the
number you want to compare.

To wait for whichever of several different things happens first, make a list
of functions, and wrap their answers in an enum of your own:

```nomi
next =
    [fn -> Arrived.Order(next_order()), fn -> Arrived.Refund(next_refund())]
    |> Task.spawn_all(fn wait -> wait(), max_running: 2, ordered: False)
    |> Iter.first()
```

### A time limit

[`timer.with_timeout`](/reference/timer/#timerwith_timeout) runs any function
with a time limit. It returns `Ok` with the function's value, or
`Err(TimedOut)` when the time runs out first:

```nomi-run
import
    std::duration.Duration
    std::timer
end

// Stands in for a request that takes `delay` ms.
fn fetch_rates(delay: Int) -> String
    timer.sleep(Duration.milliseconds(delay))
    "today's rates"
end

fn main()
    limit = Duration.milliseconds(200)
    dbg timer.with_timeout(limit, fn -> fetch_rates(10))
    dbg timer.with_timeout(limit, fn -> fetch_rates(5_000))
end
```
<!-- expect
dbg line 14: timer.with_timeout(limit, fn -> fetch_rates(10)) = Ok("today's rates")
dbg line 15: timer.with_timeout(limit, fn -> fetch_rates(5_000)) = Err(TimedOut)
-->

The second call returns after 200 ms, with nothing left running.

To put one limit on several tasks, open the block inside the function:

```nomi
timer.with_timeout(Duration.seconds(2), fn ->
    concurrent scope
        name = Task.spawn(scope, fn -> fetch_name(7))
        orders = Task.spawn(scope, fn -> count_orders(7))
        (Task.await(name), Task.await(orders))
    end
end)
```

### One task

[`Task.cancel`](/reference/tasks/#taskcancel) stops one task and leaves the
others running:

```nomi-run
import
    std::duration.Duration
    std::tasks.Task
    std::timer
end

fn main()
    outcome =
        concurrent scope
            conn = Task.spawn(scope, serve_conn)
            Task.cancel(conn)
            // `Task.await` on a canceled task would cancel this block too;
            // `Task.outcome` reports it instead.
            Task.outcome(conn)
        end

    dbg outcome
end

fn serve_conn() -> Int
    // Would take half a minute if left alone.
    timer.sleep(Duration.seconds(30))
    1
end
```
<!-- expect
dbg line 17: outcome = Canceled
-->

This returns at once, without the 30-second wait.

### What canceling does

A canceled task stops at its next function call, loop round or wait, so your
code never has to check whether it was canceled. It runs its deferred calls on
the way out. Everything it started in blocks of its own is canceled with it.

Nomi values are immutable, so a task that stops halfway can't leave in-memory
data half written. Writes it made outside the program, to a file or a
database, stay made.

Spec: [Safe points](/spec/concurrency/#safe-points).

## Values that arrive over time

Sometimes one task makes values and another reads them as they come: pages
of results, lines of a log, notifications from a database. A
[`Stream`](/reference/streams/) runs its producer as a task, so the producer
can work on the next value while you handle this one:

```nomi-run
import
    std::io
    std::streams.{Emit, Stream}
end

// Hands over each page of results as it fetches it.
fn fetch_pages(emit: Emit<List<Int>>)
    Iter.each(1..=3, fn page ->
        Emit.emit(emit, [page * 10, page * 10 + 1])
    end)
end

fn main()
    concurrent scope
        pages = Stream.new(scope, buffer: 1, fetch_pages)
        Iter.each(pages, fn page -> io.print("${page}"))
    end
end
```
<!-- expect
[10, 11]
[20, 21]
[30, 31]
-->

The producer runs at most `buffer` values ahead of the reader, then waits,
so a slow reader slows the producer down. The producer is canceled when its
block ends, so a reader that wants only the first few values does not wait
for the rest.

A stream is an `Iter`, so `Iter.each`, `Iter.map` and `Task.spawn_all` work
on it. Unlike a list, it gives each value once: after `Iter.take(pages, 2)`,
the next read starts at the third.

std hands out streams too: [`signals.stream`](/reference/signals/) for
signals, and a file watcher's `Watcher.events` for changes to files.

Spec: [Streams](/spec/concurrency/#streams).

## Which one to use

| You want | Use |
| --- | --- |
| One function's result for every item of a list | `Task.spawn_all` |
| The same, stopping at the first `Err` | `Task.spawn_all_ok` |
| Several different results | `Task.spawn` and `Task.await` in a `concurrent` block |
| The first result, or the first few | `Task.spawn_all` with `ordered: False` |
| A time limit | `timer.with_timeout` |
| Values from one task as it makes them | `Stream.new` |
| Work that goes on after you return | A task pool ([Background Work](/background-work/)) |
| State that several tasks change | An actor ([Shared State](/shared-state/)) |

[Background Work](/background-work/) is next. Its tasks have an owner that
outlives the function that started them.
