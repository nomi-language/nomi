---
title: "Concurrency"
description: "Run work at the same time with `concurrent` blocks and tasks: batches, the first answers of several, errors, cancellation, time limits, and streams of values."
---

A task runs a function at the same time as the code that started it. Every
task has an owner, which waits for the task, stops it, or reports its
failure. You can't start a task that nothing owns.

This page is about work that ends before the function that started it
returns. Its owner is a `concurrent` block. The next two pages cover the other
owners:

- A *task pool* runs tasks that go on after the function returns
  ([Background Work](/background-work/)).
- A *supervisor* holds actors, which keep state that several tasks change
  ([Shared State](/shared-state/)).

## `concurrent`, `Task.spawn`, `Task.await`

This program looks up two things at once:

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

- `concurrent scope` ... `end` owns every task started on `scope`, the name
  its first line gives it. The block's value is its last expression.
- [`Task.spawn(scope, fn -> ...)`](/reference/tasks/#taskspawn) starts the
  function as a task of that block and returns a handle, a `Task<T>`, at
  once.
- [`Task.await(task)`](/reference/tasks/#taskawait) waits for the task and
  returns its result.

The compiler checks two rules. You await or cancel every task you bind, and
neither a handle nor `scope` leaves the block. So when the block ends, all its
tasks have ended too.

Most functions open a block of their own. One that starts a task for its
caller's block takes the scope as a parameter:

```nomi
fn start_fetch(scope: Scope, id: Int) -> Task<String>
    Task.spawn(scope, fn -> fetch_name(id))
end
```

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A handle is awaited, canceled or read with
  [`Task.outcome`](#when-a-task-fails) on every path to the end of the block
  or function that binds it, or a function returns it to its caller. An await
  in only one branch of an `if`, or in a lambda that captures the handle,
  does not count. The errors are
  `Task bound to 't' is never awaited or canceled` and
  `Task<T> cannot escape its enclosing concurrent block`.
- For a task nobody awaits, write `_ = Task.spawn(scope, fn -> ...)`. Its
  body returns `Unit`, and the block waits for it at its end.
- `return`, `try`, `break` and `continue` in the block leave the block, as in
  a lambda, not the function around it.
- A task body is a lambda, so it can't `assert`. An `assert` in the block's
  own body needs the block's value to be a `Result<_, AssertionFailure>`.

Spec: [`concurrent` and tasks](/spec/concurrency/#concurrent-and-tasks),
[Static guarantees](/spec/concurrency/#static-guarantees).

</div>

## Running a batch

Tasks are cheap to start, since they are not operating system threads. What
they talk to is not: ten thousand queries at once use up the connection pool.

[`Task.spawn_all`](/reference/tasks/#taskspawn_all) runs one function on every
item of a list, with a limit on how many run at once. `Task.await_all`
collects the results, and `Task.await_all_ok` stops at the first `Err`:

```nomi-run
// FILE: main.nomi
import
    std::fs
    std::io
    std::tasks.Task
end

fn main()
    paths = ["b.txt", "a.txt", "missing.txt"]

    counts =
        concurrent scope
            Task.spawn_all(scope, paths, words, max_running: 8)
            |> Task.await_all()
        end

    dbg counts

    all_or_nothing =
        concurrent scope
            Task.spawn_all(scope, paths, words, max_running: 8)
            |> Task.await_all_ok()
        end

    dbg all_or_nothing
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
dbg line 16: counts = [Ok(2), Ok(6), Err(NotFound{path: "missing.txt"})]
dbg line 24: all_or_nothing = Err(NotFound{path: "missing.txt"})
-->

[`Task.await_all`](/reference/tasks/#taskawait_all) returns every result, in
the order of the list and not the order they finished. The missing file is an
`Err` in the list, and the other two still finish.

[`Task.await_all_ok`](/reference/tasks/#taskawait_all_ok) is for a batch
where one `Err` makes the rest useless. It returns `Ok` with every value in
order, or the first `Err` to finish, after canceling the tasks still running
and waiting for them to stop.

`max_running` is required. For work that only uses the CPU, use the number of
cores. Otherwise choose what the service behind the tasks can take: a
database pool's size, or an API's rate limit. If you don't know, start low. A
limit that is too low is only slower.

## The first answers

Sometimes you don't need every result.
[`Task.stream`](/reference/tasks/#taskstream) runs a function on every item too,
and is a pipeline stage. With `ordered: False` it yields each result as its
call finishes, so the first one you read is the fastest:

```nomi-run
import
    std::duration.Duration
    std::tasks.Task
    std::timer
end

fn main()
    answers =
        [("eu", 300), ("us", 20), ("ap", 600), ("sa", 150)]
        |> Task.stream(ask, max_running: 4, ordered: False)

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

When you stop reading, the calls still running are canceled, and the pipeline
waits for them to stop. You open no `concurrent` block, because the stage owns
the tasks it starts. Nothing runs until something reads the results, and each
read of `answers` asks the mirrors again.

`max_running` is how many calls compete, so set it to at least the number you
want to compare.

To wait for whichever of several different things happens first, make a list
of functions, and wrap their answers in an enum of your own:

```nomi
next =
    [fn -> Arrived.Order(next_order()), fn -> Arrived.Refund(next_refund())]
    |> Task.stream(fn wait -> wait(), max_running: 2, ordered: False)
    |> Iter.first()
```

`Task.stream` also suits a source too long to start at once, since it reads the
source only as you read the results. Without `ordered: False` they come in the
source's order. Then one slow call holds up the start of later ones, so for a
whole list whose results you want in order, `Task.spawn_all` can be faster.

## Errors cancel siblings

In a block, a `try` on an await stops the rest. When it sees an `Err`, the
block cancels the other tasks, waits for them to stop, and returns the error:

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

The order of the awaits matters, because the block sees an `Err` only when you
await the task that returned it. Swap the two awaits, and the program waits
the full five seconds for `long` before it returns `Err("boom")`. So await
first the task you most want to hear from, or use
[`Task.await_all_ok`](#running-a-batch), which sees the first `Err` as soon as
it happens.

Spec: [Errors and cancellation](/spec/concurrency/#errors-and-cancellation).

## When a task fails

An `Err` is a value the task returned. A task *fails* when it traps. A trap is
a stop your code asked for, such as a `must` on `None`, a `todo` or an
`unreachable`
([Where a run can still stop](/runtime-failures/#where-a-run-can-still-stop)).

`Task.await` on a task that trapped traps too, since there is no value to
return. So a trap passes from each await to the task or block around it. A
task's trap that nobody read fails the block when the block ends. If nothing
handles a trap, the program ends with a report.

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
| `Canceled` | Something stopped it: `Task.cancel`, a time limit that ran out, or shutdown. |
| `Failed` | It trapped. |

A task pool handles traps as well: it reports them, and can run the task again
([Background Work](/background-work/#restarting-work-that-breaks)).

Spec: [Failures and restarts](/spec/concurrency/#failures-and-restarts).

## Canceling one task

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

This returns at once, without the 30-second wait. A canceled task stops at
its next function call, loop round or wait, so your code never has to check
whether it was canceled. Canceling a task also cancels everything it runs in
`concurrent` blocks of its own.

Nomi values are immutable, so a task that stops halfway can't leave in-memory
data half written. Writes it made outside the program, to a file or a
database, stay made.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A canceled task doesn't see the cancellation as a value. It runs its
  deferred calls on the way out.
- A call to a std function the runtime implements, such as `String.repeat`,
  isn't interrupted. The task stops once it returns.

Spec: [Errors and cancellation](/spec/concurrency/#errors-and-cancellation),
[Safe points](/spec/concurrency/#safe-points).

</div>

## A time limit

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

When the time runs out it cancels the function and waits for it to stop, so
the second call returns after 200 ms with nothing left running. Like
`Task.stream`, it needs no `concurrent` block.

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

The limit stops the tasks of blocks opened inside the function. A task the
function starts on a block around the `with_timeout` call, or on a task pool,
belongs to that owner and runs on.

## A stream of values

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
so a slow reader slows the producer down. The producer is canceled by
`Stream.stop` or at the end of its block, so a reader that wants only the
first few values does not wait for the rest.

A stream is an `Iter`, so `Iter.each`, `Iter.map` and the rest work on it.
Unlike a list, it gives each value once: after `Iter.take(pages, 2)`, the next
read starts at the third. `Stream.next` reads a single value.

std hands out streams too: [`signals.stream`](/reference/signals/) for
signals, and a file watcher's `Watcher.events` for changes to files.

Spec: [Streams](/spec/concurrency/#streams).

## Which one to use

| You want | Use |
| --- | --- |
| Several different results | `Task.spawn` and `Task.await` in a `concurrent` block |
| One function's result for every item of a list | `Task.spawn_all` and `Task.await_all` in a block |
| The same, stopping at the first `Err` | `Task.spawn_all` and `Task.await_all_ok` in a block |
| The first result, or the first few | `Task.stream` with `ordered: False` |
| Results from a source too long to start at once | `Task.stream` |
| A time limit | `timer.with_timeout` |
| Values from one task as it makes them | `Stream.new` on a block or a supervisor |
| Work that goes on after you return | `Task.spawn` on a task pool ([Background Work](/background-work/)) |
| State that several tasks change | `Actor.new` on a block or a supervisor ([Shared State](/shared-state/)) |

A function whose first argument is an owner leaves something
running when it returns, so you say what owns it. `Task.stream` and
`timer.with_timeout` own the tasks they start, so you can call them anywhere.

[Background Work](/background-work/) is next. It keeps work running after
the call that started it, on a task pool.
