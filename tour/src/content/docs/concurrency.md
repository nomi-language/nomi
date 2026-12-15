---
title: "Concurrency"
description: "Run work at the same time with `concurrent` blocks and tasks: batches, errors and cancellation, races and time limits, then agents and actors for state that several callers share."
---

In Nomi, every task has an owner. The owner makes sure the task finishes, is
canceled, or has its failure reported. You can't start a task that nothing
owns.

Three questions pick the tool:

- Do you need the result here? Use a `concurrent scope` ... `end` block
  and `Task.spawn(scope, fn -> …)`. Most of this page is about that.
- Should the work keep running after this call returns? Use
  `Owner.spawn(supervisor, fn -> …)`, which
  [Background Work](/background-work/) covers.
- Do several callers share state that changes? Give it to an agent or an
  actor, one task that takes messages one at a time.
  [Shared state](#shared-state-agents-and-actors) is near the end of this
  page.

One function can use both. A request handler might compute its response in
a `concurrent` block, then give an audit write to a supervisor. The response
goes back without waiting for the audit.

A task is cheap to start, since it is not an operating system thread. When
you limit how many tasks run at once, the reason is usually what the work
talks to: a database pool, an API's rate limit, a single worker, or the
number of CPU cores.

Most concurrent code needs only the task functions on this page: run a few
things at once, run a batch, stop at the first error, take the first answer,
or give up after a wait. State that tasks share goes to an agent or an
actor, and values one task makes for another go through a stream, both near
the end of this page.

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
  its first line gives it. Its value is its last expression.
- [`Task.spawn(scope, fn -> expr)`](/reference/tasks/#taskspawn) starts the
  lambda as a task of that block and returns a handle, a `Task<T>`, at once.
  A function of no arguments can go by name: `Task.spawn(scope, refresh)`.
- [`Task.await(task)`](/reference/tasks/#taskawait) waits for the task and returns its result.

The compiler checks two rules: you await or cancel each task you bind, and
neither the handle nor `scope` leaves the block.
[`Task.outcome`](#when-a-task-fails) and [`Task.cancel`](#canceling-one-task),
later on this page, settle a task too. The name makes each call show who
owns the task, so a function that starts tasks takes the scope as a parameter:

```nomi
fn double_both(scope: Scope, a: Int, b: Int) -> (Int, Int)
    x = Task.spawn(scope, fn -> double(a))
    y = Task.spawn(scope, fn -> double(b))
    (Task.await(x), Task.await(y))
end
```

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- Every path to the end of the block or function that binds a handle must await or cancel it, or a function may return it to its caller; an await in one branch of an `if` only, or in a lambda that captures
  the handle, does not count. A handle left unsettled is `Task bound to 't' is never awaited or canceled`, and one that leaves its block is `Task<T> cannot escape its enclosing concurrent block`. A function that captures the scope or a handle cannot leave the block either.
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

The tasks are cheap, but the queries are not. Ten thousand database queries
at once will use up the connection pool.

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

At most eight run at a time, however many inputs you pass. With ten
thousand ids, the rest wait their turn instead of opening ten thousand
connections.

`Task.await_all` returns the results in the order the tasks were started,
not the order they finished: `b.txt`, `a.txt`, then `missing.txt`. `words`
returns a `Result`, so the file that isn't there is an `Err` in the list, and
the other two still finish. Use it when you want every answer.

[`Task.await_all_ok`](/reference/tasks/#taskawait_all_ok) is for a batch
where one `Err` makes the rest useless. It returns `Ok` with every value in
order, or the first `Err` to arrive, in the order the tasks finish. When an
`Err` arrives, it cancels the tasks still running and waits for them to stop
before it returns.

`max_running` is required, and it is a `PositiveInt`: `max_running: 0` does
not compile. For work that only uses the CPU, the number of
cores is a good choice. For most other work, the limit protects something
the tasks talk to: a pool, a queue, an API, or a single worker. If you don't
know, start low; a limit that is too low is only slower, and you can measure
it and raise it.

The limit goes on the spawn, because by the time you await, the work is
already running. Each batch has its own limit, because one block may talk to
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

This runs eight database queries at a time, then fifty API calls at a time.
One limit for the whole block couldn't do both. For a source too long to start at once, [`Task.stream`](/reference/tasks/#taskstream) is the lazy form: a pipeline stage that runs at most `max_running` tasks, yields their results in order as they are read (or as they finish, with `ordered: False`), and needs no `concurrent` block of your own.

## Errors cancel siblings

Outside a batch, a `try` does the stopping. Suppose one task in a block returns
an `Err`. When a `try` sees that `Err` from
[`Task.await`](/reference/tasks/#taskawait), the block stops. It cancels the
other tasks, waits for them to stop, and returns the error:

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

The block returns after about 10 ms. The five-second sleep is canceled; it
doesn't keep running after the error.

The order of the awaits matters. The block only notices a problem when you
await the task that has it. It doesn't watch all its tasks in the
background. Swap the two awaits above:

```nomi
_ = try Task.await(long) // blocks the full five seconds

n = try Task.await(short) // the Err has been sitting here the whole time
```

Now the program takes five seconds. It still returns `Err("boom")`, but only
after waiting for the slow task.

A runtime failure, such as a `must` on `None`, works the same way. You find
out about it when you await that task. So await first the task you most want
to hear from.

[`Task.await_all` and `Task.await_all_ok`](#running-a-batch) are different.
They wait for a whole batch, so a failure in any task of the batch, or for
`await_all_ok` an `Err`, shows up as soon as it happens.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A canceled task doesn't see the cancellation as a value. It stops at its
  next safe point, running its deferred calls on the way out.
- Safe points are every function call, every loop round and every
  operation that waits, so pure computation stops too.
- A call to a std function the runtime implements, such as `String.repeat`,
  isn't interrupted. The task stops at the first safe point after it returns.
- A task that returns `Err` completed: its outcome is `Completed(Err(e))`.
  `Failed` means it trapped.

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

This returns immediately, even though the task was in a 30-second sleep.
Canceling interrupts a task that is waiting.

Canceling a task also cancels everything it started. If `serve_conn` ran
its read and write loops in its own `concurrent` block, canceling the task
stops those loops too.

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

To wait for whichever of several different things happens first, race a
body for each. The bodies answer one type, so things of different types
come wrapped in an enum of your own:

```nomi
next = Task.race([
    fn -> Arrived.Order(Stream.next(orders)),
    fn -> Arrived.Refund(Stream.next(refunds)),
])
```

The losing [`Stream.next`](#a-stream-of-values) is canceled while it
waits, and a canceled `next` takes no value, so the next read still gets it.

## A task's own context

Inside a task, the app's context field, `Config.context` in these examples,
is that task's own context, not the one `boot` built. This has two effects.

First, you don't need to check whether your task was canceled. The runtime
checks for you at every loop iteration, every function call, and every
operation that waits, and stops the task there. Your own check would run
later than that anyway. So you write a worker as if it runs forever.
[`timer.every`](/reference/timer/#timerevery) runs a job, waits, and runs it
again:

```nomi
fn outbox_worker()
    timer.every(Duration.seconds(1), fn -> drain_pending(Config.outbox))
end
```

Canceling it interrupts the wait, ends `timer.every`, and makes
`Task.outcome` return `Canceled`. When the program starts shutting down,
`timer.every` returns as soon as the job in progress does. Put cleanup in a
`defer`, which runs however the work ends.

A `Context` holds a deadline and any typed values you add to it. It has no
"canceled" flag. `Context.deadline_remaining` returns `Some` of a zero
`Duration` once the deadline has passed, but that only tells you about the
clock. A task
never reads whether it was canceled; the runtime stops it.

Second, you can give the work a deadline by deriving a new context:

```nomi
fn send_welcome(user: User) -> Unit
    // The deadline covers `deliver` and everything it calls.
    with Config.context = Context.with_timeout(Config.context, Duration.seconds(30))
    deliver(user)
end
```

A task in a `concurrent` block gets the caller's deadline, because the
caller is waiting for it. The task stops at whichever comes first: the
deadline or `Task.cancel`.

A deadline can only get shorter: a context made inside it can't extend it.

### A deadline aborts; it doesn't return

When a deadline passes, you don't get a value back. The work stops at the
next point where the runtime checks, and the rest of the code under that
deadline is skipped. In `main`, the program ends. In a task, the task ends.

So this attempt to try for a while and then fall back does not work:

```nomi
fn attempt() -> String
    // Broken: the deadline covers the `case` too, so the `case` never runs.
    with Config.context = Context.with_timeout(Config.context, Duration.seconds(1))

    outcome =
        concurrent scope
            t = Task.spawn(scope, slow)
            Task.outcome(t)
        end

    case outcome
        .Completed(v) -> "got ${v}"
        .Canceled     -> "timed out, falling back"
        .Failed(_)    -> "broke"
    end
end
```

[`Task.within`](#the-first-answer-and-a-time-limit) is the one that returns:

```nomi
fn attempt() -> String
    case Task.within(Duration.seconds(1), slow)
        Ok(v)  -> "got ${v}"
        Err(_) -> "timed out, falling back"
    end
end
```

Use a deadline when there is nothing worth doing after the limit. When it
should cover a region of calls and you still want to find out, set it inside
a spawned task and read that task's `Task.outcome` from outside, which is
`Canceled` when the deadline ran out.

## When a task fails

So far, tasks ended because they finished or because you stopped them. A
task can also break: a bug, a `todo` it reaches, an index past the end.

A task ends in one of three ways:

| Outcome | Meaning |
| --- | --- |
| Completed | The function returned normally. |
| Canceled | Something stopped it: `Task.cancel`, a deadline, or shutdown. |
| Failed | It broke. |

`Task.await` returns the value of a completed task. If the task was
canceled or failed, `await` passes that on to the code that awaited it, as
if it had happened there.

A task that returns `Err` completed; `try` passes the `Err` on, as in
[Errors cancel siblings](#errors-cancel-siblings). A failed or canceled
task is passed on by `Task.await` itself, up through owners until
`Task.outcome`, a supervisor or the top of the program stops it. Nothing at
the call site shows this. `Task.await` on a `Task<Int>` returns an `Int`.
A failed task is like an index past the end, not like an `Err` your code chose
to return.

To look at what happened instead of having it passed on, ask for the
outcome:

```nomi
case Task.outcome(worker)
    .Completed(v) -> io.print("done: ${v}")
    .Canceled     -> io.print("we stopped it")
    .Failed(e)    -> io.print("broke: ${e}")
end
```

`Task.await` is `Task.outcome` with the `Canceled` and `Failed` cases passed
on for you. Use `outcome` when you canceled the task yourself, or when you
want to check on background work.

So programs can still crash, but an owner always sees the failure:

- A failure under a supervisor doesn't stop the program. The supervisor
  reports it, restarts the task, or gives up, as you told it to
  ([Background Work](/background-work/#restarting-work-that-breaks)).
- A failure that nothing catches ends the program with a report, not a
  crash dump.
- You can catch it at any owner along the way with `Task.outcome`.

Nomi values are immutable, so a task that dies halfway can't leave in-memory
data half written. Writes it made outside the program, to a file or a
database, stay made.

## Shared state: agents and actors

Nomi has no variable you can change, and app fields can't change once
`boot` returns. When several callers share something that changes, such as
a hit counter, a cache or a rate limiter's tokens, give it to one task and
send the task messages. It handles one at a time, so no two changes overlap
and no locks are needed. [`std::actors`](/reference/actors/) has two ways to do it.

An `Agent` holds a value. Callers send it functions on the value, and it
runs them one at a time, in the order they were sent.
[`Agent.new(scope, 5)`](/reference/actors/#agentnew) starts one owned by a
block, as the block's tasks are. Here eight tasks fetch pages and share a
budget of five fetches:

```nomi-run
import
    std::actors.Agent
    std::tasks.Task
end

fn main()
    (pages, left) =
        concurrent scope
            budget = Agent.new(scope, 5)

            pages =
                Task.spawn_all(scope, 1..=8, max_running: 4, fn page -> fetch(page, budget))
                |> Task.await_all()

            (pages, Agent.get(budget, fn left -> left))
        end

    fetched = pages |> Iter.filter(fn page -> page != "skipped") |> Iter.count()

    dbg fetched
    dbg left
end

// Takes one from the budget if any is left, and fetches only then.
fn fetch(page: Int, budget: Agent<Int>) -> String
    took = Agent.get_and_update(budget, fn left ->
        if left > 0 then
            (True, left - 1)
        else
            (False, left)
        end
    end)

    case took
        Ok(True) -> "page ${page}"
        _        -> "skipped"
    end
end
```
<!-- expect
dbg line 20: fetched = 5
dbg line 21: left = Ok(0)
-->

`Agent.get_and_update` asks and changes in one step, so no two tasks take
the same one of the five. `Agent.update` changes the value and returns once
the change has run, `Agent.cast` returns once it is queued, and `Agent.get`
reads the value.

When the block's body ends, the block lets the agent finish the changes
already queued, then stops it, so read its last value inside the block.

Use an agent in a block when the tasks must see each other's changes while
they run. For a total at the end, have each task return its part and add
them up, which costs no messages.

An agent that should live as long as the program is owned by a supervisor,
made in `boot` and kept in an app field. A block's scope and a supervisor
are both an `Owner`, so `counter` below works with either. This is the
smallest supervisor that will do; [Background Work](/background-work/) has more:

```nomi-run
import
    std::actors.{Agent, CallError}
    std::io
    std::supervisors.{Restart, Supervisor}
    std::tasks.Owner
    std::testing.Clock
end

struct Config
    context: Context
    hits:    Agent<Int>
end

fn boot() -> Result<Config, String>
    workers = Supervisor.new(max_running: 1, restart: Restart.Transient)
    Ok(Config{context: Context.root(), hits: counter(workers)})
end

// A hit counter, owned by whatever the caller passes.
fn counter(owner: Owner) -> Agent<Int>
    Agent.new(owner, 0)
end

fn main()
    _ = Agent.update(Config.hits, fn n -> n + 2)
    io.print("hits: ${hits()}")
end

fn hits() -> Result<Int, CallError>
    Agent.get(Config.hits, fn n -> n)
end

group "a hit counter"
    clock Clock.Virtual

    boot boot()

    test "changes run in order, and a read sees every one sent before it"
        _ = Agent.cast(Config.hits, fn n -> n + 5)
        _ = Agent.cast(Config.hits, fn n -> n + 7)
        assert hits() == Ok(12)
    end

    test "a counter a block owns stops with the block"
        mine =
            concurrent scope
                counter(scope)
            end

        assert Agent.get(mine, fn n -> n) == Err(CallError.Stopped)
    end
end
```
<!-- expect
hits: Ok(2)
ok a hit counter / changes run in order, and a read sees every one sent before it
ok a hit counter / a counter a block owns stops with the block
test result: ok. 2 passed, 0 failed
-->

An `Actor` is for a protocol: messages that mean different things, as an
enum of your own, and a handler that folds each one into the state. This
rate limiter hands out tokens until none are left, and a `Refill` message
gives it more:

```nomi-run
import
    std::actors.{Actor, CallError, Reply}
    std::io
    std::supervisors.{Restart, Supervisor}
    std::testing.Clock
end

enum Limiter
    Take {reply: Reply<Bool>}
    Refill
end

struct Config
    context: Context
    limiter: Actor<Limiter>
end

fn boot() -> Result<Config, String>
    workers = Supervisor.new(max_running: 1, restart: Restart.Transient)
    Ok(Config{context: Context.root(), limiter: Actor.new(workers, 2, handle)})
end

fn handle(tokens: Int, message: Limiter) -> Int
    case message
        .Take{reply:} ->
            Reply.send(reply, tokens > 0)
            if tokens > 0 then tokens - 1 else 0

        .Refill ->
            2
    end
end

fn main()
    io.print("first: ${allowed()}")
    io.print("second: ${allowed()}")
    io.print("third: ${allowed()}")
    _ = Actor.cast(Config.limiter, .Refill)
    io.print("after a refill: ${allowed()}")
end

fn allowed() -> Result<Bool, CallError>
    Actor.call(Config.limiter, fn reply -> .Take{reply:})
end

group "a rate limiter"
    clock Clock.Virtual

    boot boot()

    test "it allows two, then none until a refill"
        assert allowed() == Ok(True)
        assert allowed() == Ok(True)
        assert allowed() == Ok(False)
        _ = Actor.cast(Config.limiter, .Refill)
        assert allowed() == Ok(True)
    end
end
```
<!-- expect
first: Ok(True)
second: Ok(True)
third: Ok(False)
after a refill: Ok(True)
ok a rate limiter / it allows two, then none until a refill
test result: ok. 1 passed, 0 failed
-->

In a running service a [`timer.every`](/reference/timer/#timerevery) job
under the same supervisor would send `Refill` each second.
[`Actor.new`](/reference/actors/#actornew) takes any owner, as `Agent.new` does. A `stopped:` function, if it is given one, runs once with the last state when the actor ends, to release what the state holds. Actors close in reverse order of start, so a `stopped:` function can call the actors started before its own. What an actor starts for itself later, as a pool opens its connections, goes under [`Actor.owner(actor)`](/reference/actors/#actorowner) and closes just before that actor.

`Actor.cast` returns once its message is queued, and waits while the inbox is full, so a sender can't get far ahead of the handler. `Actor.cast_now` never waits: it answers `Ok(False)` then.
Many tasks may cast to one actor. Its inbox keeps their messages in the order they arrived, and the handler takes them one at a time, so an actor is also where values from several tasks come together.
`Actor.cast_after(actor, delay, message)` sends a message later, with no task waiting for it.
`Actor.call` builds its message around a new `Reply`, which the handler answers with `Reply.send`,
and waits until it is answered. Each call has its own `Reply`, so callers can't get each other's
replies. To give up after a while, wrap the call in `Task.within(Duration.seconds(1), fn -> ...)`.

A call belongs to its caller. If the caller stops waiting, because it was
canceled or a `Task.within` around it ran out, its message is withdrawn: a
message still queued is never handled, and a handler already running it is
stopped. The actor keeps the state it had before that message. A caller can
also stop after the answer came and before it read it, so a call whose answer
hands something out, as a pool lends a connection, passes `unclaimed:` to get
it back as a message: `Actor.call(pool, unclaimed: Some(Pool.Return), fn
reply -> .Borrow{reply:})`.

A call to an agent or an actor fails with a
[`CallError`](/reference/actors/#enum-callerror):

- `Crashed(message)`, at once, when the handler or the change traps on the
  message, with the trap's text. The actor keeps its state and goes on. A
  trap on a cast ends the task instead, and a supervisor's restart rule
  decides whether it starts again, with the state it was started with.
- `Stopped`, when the agent or actor has stopped, or its owner has ended.

Each call costs a send on the actor's inbox, a slot for its answer, and
switches between tasks. If the state is mostly read, ask whether it
needs to live in the program and change at all. A value you can compute
again, or a row in a database you already query, needs none of this.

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
so a slow reader slows the producer down. With `buffer: 1` it hands over one
value at a time. `Stream.stop` cancels it, and so does the end of its block,
so a reader that wants only the first few values does not wait for the
rest. `Task.within(Duration.seconds(5), fn -> Stream.next(pages))` waits for the
next value with a limit, and a value that comes as the limit runs out stays
in the stream.

std hands out streams too: [`signals.stream`](/reference/signals/) for
signals, and a file watcher's `Watcher.events` for changes to files. Each
ends when its owner does.

[Background Work](/background-work/) is next. It keeps work running after
the call that started it, under supervisors.
