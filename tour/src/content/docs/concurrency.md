---
title: "Concurrency"
description: "Run work at the same time with `concurrent` blocks and tasks: batches, errors and cancellation, races and time limits, deadlines, and streams of values."
---

In Nomi, every task has an owner. The owner makes sure the task finishes, is
canceled, or has its failure reported. You can't start a task that nothing
owns.

When the work should end picks the owner:

- Should it finish before this call returns? Use a `concurrent scope` ...
  `end` block and `Task.spawn(scope, fn -> …)`. This page is about that.
- Should it keep running after this call returns? Use
  `Supervisor.spawn(supervisor, fn -> …)`, which
  [Background Work](/background-work/) covers.

When several callers share state that changes, give it to an actor: one task
that holds the state and makes one change at a time. A block or a supervisor
owns it, like any other task. [Shared State](/shared-state/) covers actors.

One function can use both a block and a supervisor. A request handler can
compute its response in a block and give an audit write to a supervisor, so
the response goes back without waiting for the audit.

A task is cheap to start, since it is not an operating system thread. A
limit on how many run at once is for what the work talks to: a database
pool, an API's rate limit, a single worker, or the CPU cores.

## `concurrent`, `Task.spawn`, `Task.await`

Start with a block:

```nomi-run
import std::tasks.Task

fn main()
    total =
        concurrent scope
            a = Task.spawn(scope, fn -> double(10))
            b = Task.spawn(scope, fn -> double(20))
            c = Task.spawn(scope, fn -> double(30))
            Task.await(a) + Task.await(b) + Task.await(c)
        end

    dbg total
end

fn double(n: Int) -> Int
    n * 2
end
```
<!-- expect
dbg line 12: total = 120
-->

- `concurrent scope` ... `end` owns every task started on `scope`, the name
  its first line gives it. Every call that starts a task names its owner, so
  the call shows who owns the task. The block's value is its last
  expression.
- [`Task.spawn(scope, fn -> expr)`](/reference/tasks/#taskspawn) starts the
  lambda as a task of that block and returns a handle, a `Task<T>`, at once.
  A function of no arguments can go by name: `Task.spawn(scope, refresh)`.
- [`Task.await(task)`](/reference/tasks/#taskawait) waits for the task and returns its result.

The compiler checks two rules: you await or cancel each task you bind, and
neither the handle nor `scope` leaves the block.
[`Task.cancel`](#canceling-one-task) and [`Task.outcome`](#when-a-task-fails),
later on this page, settle a task too. A function that starts tasks takes
the scope as a parameter:

```nomi
fn double_both(scope: Scope, a: Int, b: Int) -> (Int, Int)
    x = Task.spawn(scope, fn -> double(a))
    y = Task.spawn(scope, fn -> double(b))
    (Task.await(x), Task.await(y))
end
```

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A handle is awaited or canceled on every path to the end of the block or
  function that binds it, or a function returns it to its caller. An await
  in one branch of an `if` only, or in a lambda that captures the handle,
  does not count. The errors are
  `Task bound to 't' is never awaited or canceled` and
  `Task<T> cannot escape its enclosing concurrent block`. A function that
  captures the scope or a handle cannot leave the block either.
- For a task nobody awaits, use `Owner.spawn(scope, fn -> …)`. The block waits for it at its end; `Task.cancel` on its handle stops it sooner.
- `return`, `try`, `break` and `continue` in the block leave the block, as in
  a lambda, not the function around it.
- A task body is a lambda, so it can't `assert`. An `assert` in the block's
  own body needs the block's value to be a `Result<_, AssertionFailure>`.

Spec: [`concurrent` and tasks](/spec/concurrency/#concurrent-and-tasks),
[Static guarantees](/spec/concurrency/#static-guarantees).

</div>

## Running a batch

You could start one task per item:

```nomi
// Ten thousand items, ten thousand simultaneous database queries.
concurrent scope
    handles =
        ids
        |> Iter.map(fn id -> Task.spawn(scope, fn -> fetch_user(id)))
        |> Iter.to_list()

    handles
    |> Iter.map(Task.await)
    |> Iter.to_list()
end
```

The tasks are cheap, but ten thousand queries at once use up the connection
pool.

[`Task.spawn_all`](/reference/tasks/#taskspawn_all) starts a batch with a
limit on how many run at once. `Task.await_all` collects the results in
order, and `Task.await_all_ok` stops at the first `Err`:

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

At most eight run at a time. With ten thousand ids, the rest wait their
turn.

`Task.await_all` returns the results in the order the tasks were started,
not the order they finished: `b.txt`, `a.txt`, then `missing.txt`. The
missing file is an `Err` in the list, and the other two still finish. Use it
when you want every answer.

[`Task.await_all_ok`](/reference/tasks/#taskawait_all_ok) is for a batch
where one `Err` makes the rest useless. It returns `Ok` with every value in
order, or the first `Err` to finish, after canceling the tasks still running
and waiting for them to stop.

`max_running` is required, and it is a `PositiveInt`. For work that only
uses the CPU, use the number of cores. Otherwise the limit protects what the
tasks talk to. If you don't know, start low: a limit that is too low is only
slower.

The limit goes on the spawn, because by the time you await, the work is
already running. Each batch has its own limit, since one block may talk to
more than one service:

```nomi
concurrent scope
    users =
        Task.spawn_all(scope, ids, fetch_user, max_running: 8)
        |> Task.await_all()

    Task.spawn_all(scope, users, send_digest, max_running: 50)
    |> Task.await_all()
end
```

This runs eight database queries at a time, then fifty API calls.

For a source too long to start at once, use
[`Task.stream`](/reference/tasks/#taskstream). It is a pipeline stage that
runs at most `max_running` tasks and yields their results in order as they
are read, or as they finish with `ordered: False`. It needs no `concurrent`
block of your own.

## Errors cancel siblings

Outside a batch, a `try` does the stopping. When it sees an `Err` from
[`Task.await`](/reference/tasks/#taskawait), the block cancels the other
tasks, waits for them to stop, and returns the error:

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

The order of the awaits matters. The block notices a problem only when you
await the task that has it. Swap the two awaits above:

```nomi
_ = try Task.await(long) // blocks the full five seconds

n = try Task.await(short) // the Err has been sitting here the whole time
```

Now the program takes five seconds before it returns `Err("boom")`. A
runtime failure, such as a `must` on `None`, also shows up only when you
await that task. So await first the task you most want to hear from.

[`Task.await_all` and `Task.await_all_ok`](#running-a-batch) wait for a
whole batch, so a failure in any of its tasks, or for `await_all_ok` an
`Err`, shows up as soon as it happens.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A canceled task doesn't see the cancellation as a value. It stops at its
  next safe point, running its deferred calls on the way out.
- Safe points are every function call, every loop round and every
  operation that waits, so pure computation stops too.
- A call to a std function the runtime implements, such as `String.repeat`,
  isn't interrupted. The task stops at the first safe point after it returns.

Spec: [Errors and cancellation](/spec/concurrency/#errors-and-cancellation),
[Safe points](/spec/concurrency/#safe-points).

</div>

## Canceling one task

`Task.cancel` stops one task and leaves the others running. The task stops
at its next call, loop round or wait. `Task.outcome` tells you whether a
task finished or was canceled:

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

This returns at once, though the task was in a 30-second sleep: canceling
interrupts a wait.

Canceling a task also cancels everything it started, such as read and
write loops `serve_conn` might run in a `concurrent` block of its own.

Spec: [Errors and cancellation](/spec/concurrency/#errors-and-cancellation).

## When a task fails

So far, tasks ended because they finished or because you stopped them. A
task can also break: a bug, a `todo` it reaches, an index past the end.

A task ends in one of three ways:

| Outcome | Meaning |
| --- | --- |
| Completed | The function returned normally. |
| Canceled | Something stopped it: `Task.cancel`, a deadline, or shutdown. |
| Failed | It broke. |

`Task.await` returns the value of a completed task. A task that returns
`Err` completed, as `Completed(Err(e))`, and `try` passes the `Err` on. A
canceled or failed task is passed on by `Task.await` itself, as if it had
happened where you awaited, up through owners until `Task.outcome`, a
supervisor or the top of the program stops it. Nothing at the call site
shows this: `Task.await` on a `Task<Int>` returns an `Int`. A failed task is
like an index past the end, not like an `Err` your code chose to return.

To look at what happened instead, ask for the outcome:

```nomi
case Task.outcome(worker)
    .Completed(v) -> io.print("done: ${v}")
    .Canceled     -> io.print("we stopped it")
    .Failed(e)    -> io.print("broke: ${e}")
end
```

`Task.await` is `Task.outcome` with `Canceled` and `Failed` passed on for
you. Use `outcome` when you canceled the task yourself, or to check on
background work.

So programs can still crash, but an owner always sees the failure. Under a
supervisor, a failure doesn't stop the program: the supervisor reports it,
restarts the task, or gives up, as you told it to
([Background Work](/background-work/#restarting-work-that-breaks)). A
failure that nothing catches ends the program with a report, not a crash
dump.

Nomi values are immutable, so a task that dies halfway can't leave in-memory
data half written. Writes it made outside the program, to a file or a
database, stay made.

Spec: [Errors and cancellation](/spec/concurrency/#errors-and-cancellation),
[Failures and restarts](/spec/concurrency/#failures-and-restarts).

## The first answer, and a time limit

[`Task.race`](/reference/tasks/#taskrace) runs several bodies at once and
returns the value of the first to finish. It cancels the others and waits
for them to stop. [`Task.within`](/reference/tasks/#taskwithin) runs one
body and returns `Ok` with its value, or `Err(TimedOut)` when the wait runs
out first, after canceling it. Each owns its own tasks, so neither needs a
`concurrent` block around it:

```nomi-run
import
    std::duration.Duration
    std::tasks.Task
    std::testing.Clock
    std::timer
end

// Asks one mirror, which answers after its own delay.
fn ask(mirror: String, delay: Duration) -> String
    timer.sleep(delay)
    mirror
end

group "the first to answer"
    // Waits take no real time under a virtual clock.
    clock Clock.Virtual

    test "race answers with the fastest and cancels the rest"
        winner = Task.race([
            fn -> ask("eu", Duration.seconds(3)),
            fn -> ask("us", Duration.seconds(1)),
        ])

        assert winner == "us"
    end

    test "within gives up on an answer that takes too long"
        assert Task.within(Duration.seconds(2), fn -> ask("us", Duration.seconds(1))) == Ok("us")

        late = Task.within(Duration.seconds(2), fn -> ask("eu", Duration.seconds(3)))
        assert late is Err(_)
    end
end
```
<!-- expect
ok the first to answer / race answers with the fastest and cancels the rest
ok the first to answer / within gives up on an answer that takes too long
test result: ok. 2 passed, 0 failed
-->

The waits count on the clock in force. In `main` the same `Task.within`
waits two real seconds at most.

To wait for whichever of several things happens first, race a body for
each, with the answers wrapped in an enum of your own:

```nomi
next = Task.race([
    fn -> Arrived.Order(Stream.next(orders)),
    fn -> Arrived.Refund(Stream.next(refunds)),
])
```

The losing [`Stream.next`](#a-stream-of-values) is canceled while it
waits, and a canceled `next` takes no value, so the next read still gets it.

## A task's own context

Inside a task, the app's context field, `Config.context` here, is that
task's own context, not the one `boot` built.

You don't check whether your task was canceled. The runtime checks at every
function call, loop round and wait, and stops the task there. A `Context`
holds a deadline and any typed values you add to it, and no "canceled" flag.

You give work a deadline by deriving a new context:

```nomi
fn send_welcome(user: User) -> Unit
    // The deadline covers `deliver` and everything it calls.
    with Config.context = Context.with_timeout(Config.context, Duration.seconds(30))
    deliver(user)
end
```

A task in a `concurrent` block gets the caller's deadline, because the
caller is waiting for it. The task stops at whichever comes first: the
deadline or `Task.cancel`. A deadline can only get shorter: a context made
inside it can't extend it.

### A deadline aborts; it doesn't return

When a deadline passes, you don't get a value back. The work stops at its
next call, loop round or wait, and the rest of the code under the deadline
is skipped: in `main` the program ends, and in a task the task ends. A
fallback written under the same deadline is skipped too.
[`Task.within`](#the-first-answer-and-a-time-limit) is the one that returns:

```nomi
fn attempt() -> String
    case Task.within(Duration.seconds(1), slow)
        Ok(v)  -> "got ${v}"
        Err(_) -> "timed out, falling back"
    end
end
```

Use a deadline when there is nothing worth doing after the limit. To find
out whether a deadline over a region of calls ran out, set it inside a
spawned task and read that task's `Task.outcome` from outside: `Canceled`
means it ran out.

Spec: [Errors and cancellation](/spec/concurrency/#errors-and-cancellation),
[Context](/spec/program-execution/#context).

## A stream of values

Sometimes one task makes values and another reads them as they come: pages
of results, lines of a log, notifications from a database. A
[`Stream`](/reference/streams/) runs its producer as a task under an owner,
and the reader takes each value with `Stream.next` or `Stream.iter`:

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
        Stream.iter(pages) |> Iter.each(fn page -> io.print("${page}"))
    end
end
```
<!-- expect
[10, 11]
[20, 21]
[30, 31]
-->

The producer runs at most `buffer` values ahead of the reader, then waits,
so a slow reader slows the producer down. `Stream.stop` cancels it, and so
does the end of its block, so a reader that wants only the first few values
does not wait for the rest.
`Task.within(Duration.seconds(5), fn -> Stream.next(pages))` waits for the
next value with a limit.

std hands out streams too: [`signals.stream`](/reference/signals/) for
signals, and a file watcher's `Watcher.events` for changes to files. Each
ends when its owner does.

Spec: [Streams](/spec/concurrency/#streams).

State that several tasks share and change goes to an actor, which
[Shared State](/shared-state/) covers.

[Background Work](/background-work/) is next. It keeps work running after
the call that started it, under supervisors.
