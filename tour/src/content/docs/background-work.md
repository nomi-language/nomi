---
title: "Background Work"
description: "Start work that keeps running after your function returns, in the program's scope: decide what happens when the work goes wrong, run workers, shut down cleanly, and test it."
---

On the [Concurrency](/concurrency/) page, every task finished before the
function that started it returned. Sometimes you don't want the caller to
wait. A signup shouldn't wait for the welcome email to be sent. A request
shouldn't wait for its audit record to be written.

For that work there is
[the program's scope](/concurrency/#the-programs-scope), which `boot` gets
from its `Startup`. You start a task in it, your function returns, and the
task keeps running.

## Starting work in the background

This program accepts an order. It writes the order's audit record in the
background:

```nomi-run
import
    std::duration.Duration
    std::io
    std::tasks.Task
    std::timer
end

struct App
    scope: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{scope: Startup.scope(startup)})
end

fn main()
    io.print(handle_order(1))
    ConcurrentScope.flush(App.scope)
    io.print("done")
end

fn handle_order(id: Int) -> String
    _ = Task.spawn(App.scope, fn -> record_audit(id))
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

- `boot` gets the program's scope from `startup` and stores it in `App`. Any
  function can then reach it as `App.scope`.
- `Task.spawn` is the function you used in a `concurrent` block. Its first
  argument is the task's scope. There it was the block's, and here it is
  `App.scope`.
- `_ =` means you are not keeping the task, so nothing will await it.
- [`ConcurrentScope.flush`](/reference/concurrency/#concurrentscopeflush)
  waits until every task in the scope has finished. It is here so the program doesn't end
  before the audit is written.

A function can use a block and the program's scope together. This one needs
the customer and the price before it can respond, so it waits for those in a
block. It doesn't need the audit, so that goes on `App.scope`:

```nomi-run
import
    std::io
    std::tasks.Task
end

struct App
    scope: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{scope: Startup.scope(startup)})
end

fn main()
    first = handle_order(1)
    second = handle_order(2)
    ConcurrentScope.flush(App.scope)

    dbg first
    dbg second
end

fn handle_order(id: Int) -> Result<String, String>
    (customer, price) =
        concurrent scope
            customer = Task.spawn(scope, fn -> fetch_customer(id))
            price = Task.spawn(scope, fn -> fetch_price(id))
            (try Task.await(customer), try Task.await(price))
        end

    response = "${customer} pays ${price}"
    _ = Task.spawn(App.scope, fn -> record_audit(id, response))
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
a `try`. As in an `if`, a `try` inside the block returns from `handle_order`.

Order 2 has no customer, so `fetch_customer` returns an `Err`. The `try` on
that await returns it from `handle_order`, once the block's other task has
stopped. `handle_order` never reaches the audit line, so no audit is recorded
for order 2.

## When background work goes wrong

In a `concurrent` block, you await each task, so you see what went wrong.
Nothing awaits a background task. You have to decide in advance what should
happen. As [on the Concurrency page](/concurrency/#when-a-task-goes-wrong),
a task can return an `Err`, or it can trap.

### It returns an `Err`

This code does not compile:

```nomi
// send_email returns a Result, and nobody is around to look at it.
_ = Task.spawn(App.scope, fn -> send_email(user.email, body))
```

If the email failed, `send_email` would return an `Err`, and nothing would
ever look at it. So Nomi refuses to compile it. The error is
`` `_ =` discards a task whose body returns a value nobody reads ``.

The fix is a function that deals with the `Err` and returns nothing. Here
`App.alerts` is a [`Logger`](/reference/log/) that `boot` put in `App`:

```nomi
_ = Task.spawn(App.scope, fn -> send_welcome(user))

fn send_welcome(user: User) -> Unit
    case send_email(user.email, welcome_body(user))
        Ok(_)  -> Unit
        Err(e) -> log.error(App.alerts, "welcome to ${user.email} failed: ${e}")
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
never returns. [`Task.every`](/reference/tasks/#taskevery) helps: it runs a
function, waits, and runs it again, forever:

```nomi-run
import
    std::actors.Actor
    std::actors.Turn.{Ready, Wait}
    std::duration.Duration
    std::io
    std::tasks.Task
end

struct App
    scope: ConcurrentScope
    // How many times the worker has run.
    runs: Actor<Int>
end

fn boot(startup: Startup) -> Result<App, String>
    scope = Startup.scope(startup)
    Ok(App{scope:, runs: Actor.new(scope, 0)})
end

fn main()
    _ = Task.spawn(App.scope, outbox_worker)
    io.print("main carries on")
    // Waits for the worker's third run.
    _ = Actor.wait(App.runs, fn n -> if n >= 3 then Ready({reply: Unit, new_state: n}) else Wait)
end

fn outbox_worker()
    Task.every(Duration.milliseconds(100), send_queued_emails)
end

// This has a bug: it expects the queue to hold an email every time.
fn send_queued_emails()
    run = must Actor.get_and_update(App.runs, fn n -> {reply: n + 1, new_state: n + 1})
    email = must List.first(queue(run))
    io.print("run ${run}: sent ${email}")
end

// Stands in for a queue that is empty on the second run.
fn queue(run: Int) -> List<String>
    if run == 2 then
        []
    else
        ["a welcome to ada@example.com"]
    end
end
```
<!-- expect
main carries on
run 1: sent a welcome to ada@example.com
nomi: a `Task.every` run trapped: line 34: `List.first(queue(run))` found nothing
run 3: sent a welcome to ada@example.com
-->

`main` starts the worker once, on the program's scope, and carries on. Here
it waits for the worker's third run, where a real program would serve
requests.

The worker's function has a bug, and the second run traps. `Task.every`
reports the trap and starts the next run 100 ms later, so the third run
sends its email. One bad run doesn't end the worker or the program.

`App.runs` is an [actor](/shared-state/) that counts the runs. It is only
here so the example can make its second run fail and `main` can
[wait](/shared-state/#waiting-until-its-ready) for the third.

When the program shuts down, `Task.every` lets the current run finish and
then returns. If the worker has cleanup to do, put it in a `defer`.

## A time limit for a background task

A background task has no time limit of its own. To give it one, use
[`Task.with_timeout`](/concurrency/#a-time-limit) inside the task. The task
then decides what to do when the time runs out:

```nomi
_ = Task.spawn(App.scope, sync_prices)

fn sync_prices() -> Unit
    case Task.with_timeout(Duration.minutes(5), fetch_prices)
        Ok(prices)    -> save_prices(prices)
        Err(TimedOut) -> log.warn(App.alerts, "price sync took over 5 minutes")
    end
end
```

## Waiting for a background task

So far nothing has waited for a background task. You can, though. Keep the
`Task` that `Task.spawn` returns, and use it as you would in a block:

```nomi-run
import
    std::duration.Duration
    std::tasks.Task
    std::timer
end

struct App
    scope: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{scope: Startup.scope(startup)})
end

fn main()
    report = Task.spawn(App.scope, fn -> build_report(100))
    dbg Task.with_timeout(Duration.milliseconds(10), fn -> Task.await(report))
    dbg Task.await(report)

    slow = Task.spawn(App.scope, fn -> build_report(5_000))
    Task.cancel(slow)
    dbg Task.outcome(slow)
end

// Stands in for a report that takes `delay` ms to build.
fn build_report(delay: Int) -> Int
    timer.sleep(Duration.milliseconds(delay))
    delay
end
```
<!-- expect
dbg line 17: Task.with_timeout(Duration.milliseconds(10), fn -> Task.await(report)) = Err(TimedOut)
dbg line 18: Task.await(report) = 100
dbg line 22: Task.outcome(slow) = Canceled
-->

The first wait gives up after 10 ms, and the report goes on being built. The
second wait gets it.

`slow` would take five seconds. `Task.cancel` stops it, and `Task.outcome`
says so.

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
immediately. A program can't ignore `SIGINT` or `SIGTERM`. `SIGHUP`, `SIGUSR1`
and `SIGUSR2` end it at once, with none of these steps, unless it reads them
from a stream that [`std::signals`](/reference/signals/) gives it.

Spec: [Flushing and shutdown](/spec/concurrency/#flushing-and-shutdown).

## Testing background work

Suppose `signup` starts the welcome email on `App.scope`. A test calls
`signup`, and `signup` returns before the email is sent. If the
test checks for the email right away, it fails. Adding a sleep makes the test
slow, and it still fails when the machine is busy.

Use `ConcurrentScope.flush` instead. It waits until the scope's tasks have
finished, and no longer. Each test gets a scope of its own, which `Startup.new()`
carries, so one test's background work never runs into the next:

```nomi-run
import
    std::actors.Actor
    std::duration.Duration
    std::tasks.Task
    std::timer
end

struct App
    scope: ConcurrentScope
    // Every address a welcome email went to.
    sent: Actor<List<String>>
end

fn boot(startup: Startup) -> Result<App, String>
    scope = Startup.scope(startup)
    Ok(App{scope:, sent: Actor.new(scope, [])})
end

fn main()
    signup("ada@example.com")
end

fn signup(email: String) -> Unit
    _ = Task.spawn(App.scope, fn -> send_welcome(email))
end

fn send_welcome(email: String) -> Unit
    // Stands in for a slow mail server.
    timer.sleep(Duration.milliseconds(50))
    _ = Actor.update(App.sent, fn all -> [..all, email])
end

group "signup"
    boot boot(Startup.new())

    test "sends a welcome email"
        signup("ada@example.com")

        ConcurrentScope.flush(App.scope)

        assert Actor.get(App.sent, fn all -> all) == Ok(["ada@example.com"])
    end
end
```
<!-- expect
ok signup / sends a welcome email
test result: ok. 1 passed, 0 failed
-->

`App.sent` is an [actor](/shared-state/) that keeps a list of the addresses a
welcome went to, so the test has something to check.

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

This is the last page on the language. The Libraries pages are next. They
show the standard library at work, starting with
[Input & Output](/input-and-output/). The [Standard Library](/reference/)
reference covers every module.
