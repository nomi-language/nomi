---
title: "Background Work"
description: "Start work that keeps running after your function returns, in the scope boot receives: decide what happens when the work goes wrong, run workers, shut down cleanly, and test it."
---

On the [Concurrency](/concurrency/) page, every task finished before the
function that started it returned. Sometimes you don't want the caller to
wait. A signup shouldn't wait for the welcome email to be sent. A request
shouldn't wait for its audit record to be written.

For that work there is the program's own *scope*. It is like the one a
`concurrent` block gives you, but it lasts as long as the program. You start a
task on it, your function returns, and the task keeps running.

## Starting work in the background

This program accepts an order. It writes the order's audit record in the
background:

```nomi-run
import
    std::duration.Duration
    std::io
    std::tasks.{Task, TaskScope}
    std::timer
end

struct Config
    background: TaskScope
end

fn boot(scope: TaskScope) -> Result<Config, String>
    Ok(Config{background: scope})
end

fn main()
    io.print(handle_order(1))
    TaskScope.flush(Config.background)
    io.print("done")
end

fn handle_order(id: Int) -> String
    _ = Task.spawn(Config.background, fn -> record_audit(id))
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

- `boot` receives the program's scope and stores it in `Config`. Any function
  can then reach it as `Config.background` ([App Fields & Defer](/app-fields/)).
- `Task.spawn` is the function you used in a `concurrent` block. Its first
  argument is the task's scope. There it was the block's, and here it is
  `Config.background`.
- `_ =` means you are not keeping the task, so nothing will await it.
- [`TaskScope.flush`](/reference/tasks/#taskscopeflush) waits until
  every task in the scope has finished. It is here so the program doesn't end
  before the audit is written.

A function can use a block and the program's scope together. This one needs the customer
and the price before it can respond, so it waits for those in a block. It
doesn't need the audit, so that goes on `Config.background`:

```nomi-run
import
    std::io
    std::tasks.{Task, TaskScope}
end

struct Config
    background: TaskScope
end

fn boot(scope: TaskScope) -> Result<Config, String>
    Ok(Config{background: scope})
end

fn main()
    first = handle_order(1)
    second = handle_order(2)
    TaskScope.flush(Config.background)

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
    _ = Task.spawn(Config.background, fn -> record_audit(id, response))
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
dbg line 19: first = Ok("Ada pays 40")
dbg line 20: second = Err("no customer 2")
-->

Both lookups can fail, so each returns a `Result`, and each `Task.await` has
a `try`.

Order 2 has no customer, so `fetch_customer` returns an `Err`. Two things
then happen:

1. The `try` on the await leaves the block with that `Err`.
2. The `try` in front of the block returns it from `handle_order`.

`handle_order` never reaches the audit line, so no audit is recorded for
order 2.

## One scope for the program

A program has one scope of its own. It is made before `boot` runs, and it
lasts until the program has shut down. `boot` receives it when it declares a
`scope: TaskScope` parameter, after the `Startup` if it takes that too:

```nomi
import
    std::log.Logger
    std::tasks.TaskScope
end

struct Config
    background: TaskScope
    // Where background work reports failures nobody is awaiting.
    alerts:     Logger
end

fn boot(scope: TaskScope) -> Result<Config, String>
    Ok(Config{background: scope, alerts: Logger.text()})
end
```

A function that `boot` calls and that needs the scope takes it as a
parameter.

Spec: [The program's scope](/spec/concurrency/#the-programs-scope).

## When background work goes wrong

In a `concurrent` block, you await each task, so you see what went wrong.
Nothing awaits a background task. You have to decide in advance what should
happen. As [on the Concurrency page](/concurrency/#when-a-task-goes-wrong),
a task can return an `Err`, or it can trap.

### It returns an `Err`

This code does not compile:

```nomi
// send_email returns a Result, and nobody is around to look at it.
_ = Task.spawn(Config.background, fn -> send_email(user.email, body))
```

If the email failed, `send_email` would return an `Err`, and nothing would
ever look at it. So Nomi refuses to compile it. The error is
`` `_ =` discards a task whose body returns a value nobody reads ``.

The fix is a function that deals with the `Err` and returns nothing:

```nomi
_ = Task.spawn(Config.background, fn -> send_welcome(user))

fn send_welcome(user: User) -> Unit
    case send_email(user.email, welcome_body(user))
        Ok(_)  -> Unit
        Err(e) -> log.error(Config.alerts, "welcome to ${user.email} failed: ${e}")
    end
end
```

### It traps

A task that traps has failed. The program prints a report of the failure and
carries on. The task is gone: nothing runs it again.

Spec: [Failures](/spec/concurrency/#failures).

## A worker that runs forever

Some background work never finishes. A worker might send queued emails every
second, for as long as the program runs. Write a worker as a function that
never returns. [`timer.every`](/reference/timer/#timerevery) helps: it runs a
function, waits, and runs it again, forever:

```nomi
fn main()
    _ = Task.spawn(Config.background, outbox_worker)
    serve_requests()
end

fn outbox_worker()
    timer.every(Duration.seconds(1), send_queued_emails)
end
```

`main` starts the worker once, on the program's scope.

If one run of `send_queued_emails` traps, `timer.every` reports it and starts
the next run a second later. The worker goes on.

When the program shuts down, `timer.every` lets the current run finish and
then returns. If the worker has cleanup to do, put it in a `defer`.

## Limiting and stopping a task

A background task has no time limit of its own. To give it one, use
[`timer.with_timeout`](/concurrency/#a-time-limit) inside the task. The task
then decides what to do when the time runs out:

```nomi
_ = Task.spawn(Config.background, sync_prices)

fn sync_prices() -> Unit
    case timer.with_timeout(Duration.minutes(5), fetch_prices)
        Ok(prices)    -> save_prices(prices)
        Err(TimedOut) -> log.warn(Config.alerts, "price sync took over 5 minutes")
    end
end
```

To stop a task yourself, keep the `Task` that `Task.spawn` returns, and call
`Task.cancel` on it later.

## Waiting for a background task

So far nothing has waited for a background task. You can, though: the task
can return a value, and `Task.await` gets it. If you stop waiting, at a
`timer.with_timeout` for example, the task itself is not stopped.

## Shutdown

A program starts shutting down when `main` returns. It also starts when the
process receives `SIGINT` (you pressed Ctrl-C) or `SIGTERM` (for example, its
container is being stopped). These steps follow:

1. The program waits for its background tasks to finish, for up to five
   seconds.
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

Suppose `signup` starts the welcome email on `Config.background`. A test calls
`signup`, and `signup` returns before the email is sent. If the
test checks for the email right away, it fails. Adding a sleep makes the test
slow, and it still fails when the machine is busy.

Use `TaskScope.flush` instead. It waits until the scope's tasks have finished,
and no longer:

```nomi
test "signup sends a welcome email"
    signup("ada@example.com")

    TaskScope.flush(Config.background)

    assert was_sent_to("ada@example.com")
end
```

Workers involve real waits, such as a second between runs. To
test them without waiting, use
[`clock Clock.Virtual`](/testing/#virtual-time). The program behaves the
same, but the waits take no real time.

## Work that must survive a crash

Background tasks live in your program's memory. If the machine loses power
before a welcome email is sent, that email is never sent. Nothing on this
page prevents that.

For a welcome email, that is acceptable. For a password reset or a receipt,
it isn't. Save that kind of work in your database as a *job*. If the program
dies, the job is still in the database, and a worker runs it after the
program starts again. [Jobs](/jobs/) covers this, after
[Databases](/databases/).

[Shared State](/shared-state/) is next. It shows how to keep state that
changes while the program runs.
