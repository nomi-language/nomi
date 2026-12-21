---
title: "Background Work"
description: "Start work that keeps running after your function returns, on a task pool: declare pools, decide what happens when the work goes wrong, run workers, shut down cleanly, and test it."
---

On the [Concurrency](/concurrency/) page, every task finished before the
function that started it returned. Sometimes you don't want the caller to
wait. A signup shouldn't wait for the welcome email to be sent. A request
shouldn't wait for its audit record to be written.

For that work you use a *task pool*. A pool is an owner, like a `concurrent`
block, but it lasts as long as the program. You start a task on it, your
function returns, and the task keeps running.

## Starting work in the background

This program accepts an order. It writes the order's audit record in the
background:

```nomi-run
import
    std::duration.Duration
    std::io
    std::supervisors.TaskPool
    std::tasks.Task
    std::timer
end

struct Config
    audit: TaskPool
end

fn boot() -> Result<Config, String>
    Ok(Config{audit: TaskPool.new(max_running: 4)})
end

fn main()
    io.print(handle_order(1))
    TaskPool.flush(Config.audit)
    io.print("done")
end

fn handle_order(id: Int) -> String
    _ = Task.spawn(Config.audit, fn -> record_audit(id))
    "order ${id} accepted"
end

fn record_audit(id: Int) -> Unit
    // Stands in for a slow write.
    timer.sleep(Duration.milliseconds(50))
    io.print("order ${id} audited")
end
```
<!-- expect
order 1 accepted
order 1 audited
done
-->

"order 1 accepted" prints first. `handle_order` returned before the audit
was written.

- `boot` makes the pool and stores it in `Config`. Any function can then
  reach it as `Config.audit` ([App Fields & Defer](/app-fields/)).
- `Task.spawn` is the function you used in a `concurrent` block. Its first
  argument is the task's owner. There it was `scope`, and here it is the
  pool.
- `_ =` means you are not keeping the task, so nothing will await it.
- [`TaskPool.flush`](/reference/supervisors/#taskpoolflush) waits until
  every task on the pool has finished. It is here so the program doesn't end
  before the audit is written.

A function can use a block and a pool together. This one needs the customer
and the price before it can respond, so it waits for those in a block. It
doesn't need the audit, so that goes on the pool:

```nomi-run
import
    std::io
    std::supervisors.TaskPool
    std::tasks.Task
end

struct Config
    audit: TaskPool
end

fn boot() -> Result<Config, String>
    Ok(Config{audit: TaskPool.new(max_running: 4)})
end

fn main()
    first = handle_order(1)
    second = handle_order(2)
    TaskPool.flush(Config.audit)

    dbg first
    dbg second
end

fn handle_order(id: Int) -> Result<String, String>
    (customer, price) =
        try concurrent scope
            customer = Task.spawn(scope, fn -> fetch_customer(id))
            price = Task.spawn(scope, fn -> fetch_price(id))
            Ok((try Task.await(customer), try Task.await(price)))
        end

    response = "${customer} pays ${price}"
    _ = Task.spawn(Config.audit, fn -> record_audit(id, response))
    Ok(response)
end

fn fetch_customer(id: Int) -> Result<String, String>
    if id == 1 then
        Ok("Ada")
    else
        Err("no customer ${id}")
    end
end

fn fetch_price(id: Int) -> Result<Int, String>
    Ok(id * 40)
end

fn record_audit(id: Int, response: String) -> Unit
    io.print("audit ${id}: ${response}")
end
```
<!-- expect
audit 1: Ada pays 40
dbg line 20: first = Ok("Ada pays 40")
dbg line 21: second = Err("no customer 2")
-->

Both lookups can fail, so each returns a `Result`, and each `Task.await` has
a `try`.

Order 2 has no customer, so `fetch_customer` returns an `Err`. Two things
then happen:

1. The `try` on the await leaves the block with that `Err`.
2. The `try` in front of the block returns it from `handle_order`.

`handle_order` never reaches the audit line, so no audit is recorded for
order 2.

## Declaring pools

Each pool has its own settings: how many of its tasks run at the same time,
how long shutdown waits for them, and what happens when one fails. Make one
pool for each kind of work that needs different settings:

```nomi
import
    std::duration.Duration
    std::log.Logger
    std::supervisors.TaskPool
end

struct Config
    audit:  TaskPool
    notify: TaskPool
    // Where background work reports failures nobody is awaiting.
    alerts: Logger
end

fn boot() -> Result<Config, String>
    Ok(Config{
        audit:  TaskPool.new(max_running: 4, shutdown_timeout: Duration.seconds(30)),
        notify: TaskPool.new(max_running: 50, shutdown_timeout: Duration.milliseconds(200)),
        alerts: Logger.text(),
    })
end
```

- `max_running:` is how many of the pool's tasks run at the same time. If
  more are started, they wait for a free place. You always have to give it.
  Choose it the way you would for
  [`Task.map`](/concurrency/#one-function-over-a-list).
- `shutdown_timeout:` is how long the program waits for this pool's tasks
  when it [shuts down](#shutdown). The default is five seconds. Here the
  audit pool gets 30 seconds, because audit records matter. The notify pool
  gets 200 ms, because a lost notification is not serious.

Put work in the same pool when it should share a limit. Every outgoing
notification goes on `notify`, whatever feature sent it, so no more than 50
are being sent at any moment.

You can only make a pool in `boot`, or in a function `boot` calls.
`TaskPool.new` anywhere else is a compile error. Here is why: suppose each
request made its own pool with `max_running: 8`. A thousand requests would
then run eight thousand tasks, and the limit would mean nothing.

Spec: [Supervision](/spec/concurrency/#supervision).

## When background work goes wrong

In a `concurrent` block, you await each task, so you see what went wrong.
Nothing awaits a background task. You have to decide in advance what should
happen. As [on the Concurrency page](/concurrency/#when-a-task-goes-wrong),
a task can return an `Err`, or it can trap.

### It returns an `Err`

This code does not compile:

```nomi
// send_email returns a Result, and nobody is around to look at it.
_ = Task.spawn(Config.notify, fn -> send_email(user.email, body))
```

If the email failed, `send_email` would return an `Err`, and nothing would
ever look at it. So Nomi refuses to compile it. The error is
`` `_ =` discards a task whose body returns a value nobody reads ``.

The fix is a function that deals with the `Err` and returns nothing:

```nomi
_ = Task.spawn(Config.notify, fn -> send_welcome(user))

fn send_welcome(user: User) -> Unit
    case send_email(user.email, welcome_body(user))
        Ok(_)  -> Unit
        Err(e) -> log.error(Config.alerts, "welcome to ${user.email} failed: ${e}")
    end
end
```

### It traps

A task that traps has failed. The pool prints a report of the failure. By
default it does nothing more, and the task is gone.

You can tell a pool to run a failed task again:

```nomi
// Emails: run a failed one again a few times, then report it and move on.
notify = TaskPool.new(max_running: 50, restart: Restart.Transient)

// A worker: keep restarting it for up to an hour. If it still fails, shut
// the program down.
outbox = TaskPool.new(
    max_running: 1,
    restart:     Restart.Permanent,
    backoff:     Backoff.Exponential{max_restarts: 60, max_elapsed: Duration.hours(1)},
    on_give_up:  GiveUp.Exit,
)
```

`restart:` takes one of three rules:

| Rule | If the task fails | If the task returns | Use it for |
| --- | --- | --- | --- |
| `Temporary`, the default | Reported, not run again | Done | Work you can afford to lose |
| `Transient` | Run again | Done | Work that should finish, such as sending an email |
| `Permanent` | Run again | Reported, and run again | A worker that should never stop |

Only a trap counts as a failure. A task that returns an `Err` is not run
again. A task that was canceled is not run again either.

A pool doesn't restart a task forever. It waits a little before each
restart, and longer each time. It stops after `max_restarts` restarts, or
after it has spent `max_elapsed` trying.
[`Backoff`](/reference/supervisors/#enum-backoff) lists the waits and the
default limits.

`on_give_up` says what happens when the pool stops trying:

- `GiveUp.Report`, the default, prints a report. The pool's other tasks keep
  running.
- `GiveUp.Exit` shuts the whole program down, with a non-zero exit status.
  Use it when the program is useless without that task, and something outside
  the program will start it again.

Spec: [Failures and restarts](/spec/concurrency/#failures-and-restarts).

## A worker that runs forever

Some background work never finishes. A worker might send queued emails every
second, for as long as the program runs. Write a worker as a function that
never returns. [`timer.every`](/reference/timer/#timerevery) helps: it runs a
function, waits, and runs it again, forever:

```nomi
fn main()
    _ = Task.spawn(Config.outbox, outbox_worker)
    serve_requests()
end

fn outbox_worker()
    timer.every(Duration.seconds(1), send_queued_emails)
end
```

`main` starts the worker once, on the `outbox` pool from the last section.

Give a worker its own pool, with `max_running: 1` and `Restart.Permanent`,
as `outbox` has. A worker never finishes, so it
never frees its place in the pool. On a shared pool it would take a place
from other work for good.

When the program shuts down, `timer.every` lets the current run finish and
then returns. If the worker has cleanup to do, put it in a `defer`.

## Limiting and stopping a task

A background task has no time limit of its own. To give it one, use
[`timer.with_timeout`](/concurrency/#a-time-limit) inside the task. The task
then decides what to do when the time runs out:

```nomi
_ = Task.spawn(Config.notify, sync_prices)

fn sync_prices() -> Unit
    case timer.with_timeout(Duration.minutes(5), fetch_prices)
        Ok(prices)    -> save_prices(prices)
        Err(TimedOut) -> log.warn(Config.alerts, "price sync took over 5 minutes")
    end
end
```

To stop a task yourself, keep the `Task` that `Task.spawn` returns, and call
`Task.cancel` on it later.

## Waiting for a pool's task

So far nothing has waited for a pool's task. You can, though: a pool's task
can return a value, and `Task.await` gets it.

This is useful when you want to limit some kind of work across the whole
program. Suppose building a report is expensive. Here many requests can ask
for a report, but only two reports are built at the same time. The other
requests wait their turn:

```nomi
// In boot:
reports = TaskPool.new(max_running: 2)

fn report_for(id: Int) -> Result<Report, TimedOut>
    timer.with_timeout(Duration.seconds(10), fn ->
        Task.spawn(Config.reports, fn -> build_report(id)) |> Task.await()
    end)
end
```

If ten seconds pass, `report_for` returns `Err(TimedOut)`. The report itself
is not stopped. The pool finishes building it.

One thing to avoid: a task on a pool should not await another task on the
same pool. The waiting task keeps its place. If every place is held by a
task that is waiting for a place, they all wait forever. Put the inner work
on a different pool.

## Shutdown

A program starts shutting down when `main` returns. It also starts when the
process receives `SIGINT` (you pressed Ctrl-C) or `SIGTERM` (for example, its
container is being stopped). These steps follow:

1. Every pool waits for its tasks to finish, for up to its
   `shutdown_timeout:`. The pools wait at the same time. With a 30-second
   pool and a 200 ms pool, the wait is at most 30 seconds, not 30.2.
2. Tasks that are still running are canceled. The program gives them up to a
   second to run their `defer` calls.
3. [Actors](/shared-state/#when-an-actor-stops) stop.
4. The `defer` calls in `boot` run.

A task canceled in step 2 may have done only part of its work. If it writes
two rows and is canceled after the first, the first row stays written.

Pressing Ctrl-C a second time skips the waiting, and the program exits
immediately. A program can't ignore `SIGINT` or `SIGTERM`. Other signals,
such as `SIGHUP`, don't stop the program. You read them from a stream that
[`std::signals`](/reference/signals/) gives you.

Spec: [Flushing and shutdown](/spec/concurrency/#flushing-and-shutdown).

## Testing background work

Suppose `signup` starts the welcome email on the `notify` pool. A test calls
`signup`, and `signup` returns before the email is sent. If the
test checks for the email right away, it fails. Adding a sleep makes the test
slow, and it still fails when the machine is busy.

Use `TaskPool.flush` instead. It waits until the pool's tasks have finished,
and no longer:

```nomi
test "signup sends a welcome email"
    signup("ada@example.com")

    TaskPool.flush(Config.notify)

    assert was_sent_to("ada@example.com")
end
```

Restarts and workers involve real waits, such as a second between runs. To
test them without waiting, use
[`clock Clock.Virtual`](/testing/#virtual-time). The program behaves the
same, but the waits take no real time.

## Work that must survive a crash

A pool's tasks live in your program's memory. If the machine loses power
before a welcome email is sent, that email is never sent. Nothing on this
page prevents that.

For a welcome email, that is acceptable. For a password reset or a receipt,
it isn't. Save that kind of work in your database as a *job*. If the program
dies, the job is still in the database, and a worker runs it after the
program starts again. [Jobs](/jobs/) covers this, after
[Databases](/databases/).

[Shared State](/shared-state/) is next. It shows how to keep state that
changes while the program runs.
