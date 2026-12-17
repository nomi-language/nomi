---
title: "Background Work"
description: "Keep work running after the call that started it, under supervisors: declare them in boot, spawn into them, restart what fails, shut down cleanly, test it, and store work that must survive a crash as jobs."
---

[Concurrency](/concurrency/) showed tasks in a `concurrent` block, which
the caller waits for. Some work shouldn't make the caller wait. A signup
responds right away and sends the welcome email afterward. A request
returns before its audit record is written. A worker processes a queue for
as long as the program runs.

A `concurrent` block can't do these, since it waits for every task inside
it.

A `Supervisor` is an owner that lives longer. Your function can return while
the supervisor's tasks keep running. The supervisor decides what happens
when a task fails and when the program shuts down. Like a block's `scope`,
it is an `Owner`, so a function that takes one starts work under either.

Supervisors come from [`std::supervisors`](/reference/supervisors/), and
they live on the app value that `boot` builds
([App Fields, Defer & Context](/app-fields/)).

## Declaring your supervisors

Make one supervisor for each set of rules your app needs. Build them in
`boot`, and keep them in the app struct:

```nomi
import
    std::duration.Duration
    std::log.Logger
    std::supervisors.Supervisor
end

struct Config
    context: Context

    audit:  Supervisor
    notify: Supervisor
    // Where background work reports failures nobody is awaiting.
    alerts: Logger
end

fn boot() -> Result<Config, String>
    Ok(Config{
        context: Context.root(),
        audit:   Supervisor.new(max_running: 4, shutdown_timeout: Duration.seconds(30)),
        notify:  Supervisor.new(max_running: 50, shutdown_timeout: Duration.milliseconds(200)),
        alerts:  Logger.text(),
    })
end
```

- `max_running:` is required. It is how many of this supervisor's tasks can
  run at once. Actors take no slot. A supervisor for one
  long-lived worker uses `max_running: 1`. For anything else, choose it as
  for [a batch](/concurrency/#running-a-batch).
- `shutdown_timeout:` is how long the program waits for this supervisor's
  work when it shuts down. The default is five seconds. Set it when the
  work is slow, like a large upload, or when it doesn't matter much if it is
  lost, like a notification.
- You build supervisors during `boot`. A supervisor is a limit for the whole
  program. If each request built its own `max_running: 8` supervisor, a
  thousand requests at once could run eight thousand tasks against the same
  database.

"During `boot`" includes functions that `boot` calls. A server type can have
a constructor that builds its own supervisor, and `boot` calls it. Calling
that constructor from anywhere outside `boot` is a compile error.

Group work by how it should be handled, not by feature. The `notify`
supervisor handles all outgoing notifications, not one email or one request.
Its tasks share one `max_running` limit, one shutdown timeout, one restart
rule, and one `Supervisor.flush`.

A long-lived worker is different: its shutdown timeout and restart rule are
about that one worker, so it usually gets a supervisor of its own.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- Nobody has to await a supervised task. Its body's result is dropped, and
  a `Result` is refused. Its handle may be discarded with `_ =`.
- A supervised task may open its own `concurrent` block. The block owns the
  tasks it starts, and the supervisor owns the task.
- The order in which the program shuts down is under [Shutdown](#shutdown).

Spec: [Supervision](/spec/concurrency/#supervision),
[Flushing and shutdown](/spec/concurrency/#flushing-and-shutdown).

</div>

## Spawning

Read a supervisor from the app struct by its type name, with no parameter:

```nomi
fn handle_order(id: Int) -> Response
    resp = build_response(id)

    _ = Supervisor.spawn(Config.audit, fn -> record_audit(id, resp))
    _ = Supervisor.spawn(Config.notify, fn -> try_notify(id))

    resp
end
```

`handle_order` returns right away, and the audit write and the notification
keep running under their supervisors. `Supervisor.spawn` returns a `Task`,
which this code throws away with `_ =`.

In this complete program the order is accepted before its audit is written.
[`Supervisor.flush`](/reference/supervisors/#supervisorflush) waits until
every task under the supervisor has finished:

```nomi-run
import
    std::duration.Duration
    std::io
    std::supervisors.Supervisor
    std::timer
end

struct Config
    context: Context
    audit:   Supervisor
end

fn boot() -> Result<Config, String>
    Ok(Config{context: Context.root(), audit: Supervisor.new(max_running: 4)})
end

fn main()
    io.print(handle_order(1))
    Supervisor.flush(Config.audit)
    io.print("done")
end

fn handle_order(id: Int) -> String
    _ = Supervisor.spawn(Config.audit, fn -> record_audit(id))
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

With several tasks, any of them may finish first. `max_running` limits how
many run at once, not their order.

Each function lives on the type it needs. `Supervisor.new`,
`Supervisor.spawn` and `Supervisor.flush` need the supervisor. `Task.await`,
`Task.outcome` and `Task.cancel` need only the handle, whichever kind of
owner the task has. A function that takes any owner, `owner: Owner`, starts
its work with `Owner.spawn(owner, ...)`, and its caller passes a supervisor
or a block's scope.

For batches, `Task.spawn_each` starts a task per item on any owner. It
takes no `max_running`, because a supervisor already has one:

```nomi
_ = Task.spawn_each(Config.notify, users, send_welcome)
```

This handler uses both kinds of owner:

```nomi
fn handle_order(id: Int) -> Response
    // Need both values, right here, to build the response.
    priced =
        concurrent scope
            validation = Task.spawn(scope, fn -> validate(id))
            pricing = Task.spawn(scope, fn -> price(id))
            Ok((try Task.await(validation), try Task.await(pricing)))
        end

    resp =
        case priced
            Ok((v, p)) -> build_response(id, v, p)
            Err(e)     -> error_response(id, e)
        end

    // Outlives the call: the response goes back without waiting.
    _ = Supervisor.spawn(Config.audit, fn -> record_audit(id, resp))
    resp
end
```

## Failures can't vanish quietly

Here is a common bug with background work:

```nomi
// send_email returns a Result, and nobody is around to look at it.
_ = Supervisor.spawn(Config.notify, fn -> send_email(user.email, body))
```

Nobody has to await a supervisor's task, so its `Err` would be lost. Nomi
refuses it: ``this function returns Result<Unit, String>, but a function returning Unit is expected here, so an `Err` would be lost``.

Instead, the task decides, before it returns, what to do if its work
failed:

```nomi
_ = Supervisor.spawn(Config.notify, fn -> send_welcome(user))

fn send_welcome(user: User) -> Unit
    // The work. This is what takes time; the task isn't done until it returns.
    sent = send_email(user.email, welcome_body(user))

    // The decision. Both branches end in Unit, so nothing is left unhandled.
    case sent
        Ok(_)  -> Unit
        Err(e) -> log.error(Config.alerts, "welcome to ${user.email} failed: ${e}")
    end
end
```

## Stopping a task and giving it a deadline

`Task.cancel` stops a supervised task as it stops one in a `concurrent`
block ([Canceling one task](/concurrency/#canceling-one-task)). You can
drop a supervised task's handle. The supervisor still owns the task and
still waits for it at shutdown; the handle only gives you a way to stop
the task early.

`Supervisor.spawn` has no `timeout:` argument; a context deadline limits how
long work can take. The task stops at whichever comes first: the deadline,
`Task.cancel`, or shutdown.

A task under a supervisor doesn't get the deadline of the code that started
it, since background work is meant to outlast the request that started it.
It runs as long as it needs, until the program shuts down and its
supervisor's `shutdown_timeout:` starts to count. To limit it, set a deadline
inside the task.

The context's values do carry over: a value
`Context.with_value(Config.context, TraceId("t-1"))` adds,
`Context.value(Config.context, TraceId)` reads in the background task too.

## Restarting work that breaks

A supervised task fails when it [traps](/concurrency/#errors-cancel-siblings),
such as at a `must` on `None`. By default the supervisor reports the failure
and does not run the task again. Choose another restart rule in `boot` when
it should:

```nomi
// One-shot work: the built-in schedule, then give up and report it.
notify = Supervisor.new(max_running: 50, restart: Restart.Transient)

// A long-lived worker: retry patiently through a long outage, and if it
// still can't run, take the process down so it gets restarted clean.
workers = Supervisor.new(
    max_running: 8,
    restart:     Restart.Permanent,
    backoff:     Backoff.Exponential{max_restarts: 60, max_elapsed: Duration.hours(1)},
    on_give_up:  GiveUp.Exit,
)
```

| Rule | The task fails | The task returns | Use it for |
| --- | --- | --- | --- |
| `Temporary`, the default | Reported | Done | Work you can lose |
| `Transient` | Runs again | Done | Work with an end, such as sending an email |
| `Permanent` | Runs again | Reported, and runs again | A worker that should never stop |

A worker that returns by itself has a bug, and only `Permanent` says so. A
task that you or shutdown canceled never runs again, under any rule.

### A worker that runs forever

Write a long-lived worker as if it runs forever.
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

### When restarts stop

A task that fails at once and restarts at once could loop, use up the CPU,
and fill the logs. So each restart waits longer than the one before, and the
supervisor gives up after a number of restarts or a length of time spent
retrying, whichever comes first. `Backoff.Exponential`'s `max_restarts` and
`max_elapsed` set those two limits. The
[`Backoff`](/reference/supervisors/#enum-backoff) reference has the delays
and the defaults. When the supervisor gives up, `on_give_up` decides what
happens:

- `GiveUp.Report`, the default, reports the failure and carries on. The
  supervisor's other tasks keep running. This suits the welcome email.
- `GiveUp.Exit` ends the program. Every supervisor gets its shutdown
  timeout first, then the program exits with a non-zero status. This suits
  an outbox worker, where the program is no use if the queue isn't being
  processed.

`GiveUp.Exit` doesn't restart the program; whatever started the process
decides that. Where nothing will restart it, such as a desktop app, use
`GiveUp.Report`.

A task can retry its own `Err` values in a loop. It can't catch a trap in its
own code, so a restart is the only retry for one.

To test restart schedules, use
[`clock Clock.Virtual`](/testing/#virtual-time). The waits are the same as
in production, but they take no real time.

## Shutdown

Shutdown starts when `main` returns, or when the process gets `SIGINT`
(Ctrl-C) or `SIGTERM` (a container being stopped).

First, each supervisor's tasks get its `shutdown_timeout:` to finish the
work they already started. The supervisors wait in parallel, so a 30-second
timeout and a 200 ms timeout don't add up. Actors stay open
meanwhile, so these tasks' last calls are answered.

Then actors close one at a time, the last started first,
whichever supervisor holds them. Each handles the messages already queued
and runs its `on_stop:` function before the next one closes, so it can
still call those started before it. The longest `shutdown_timeout` among
their supervisors bounds this step. [Shared State](/shared-state/) covers
`on_stop:` and `Actor.as_owner`, which holds what an actor starts for itself.

Work still running when its bound runs out is canceled, and the program
waits up to a second for it to run its deferred calls. Anything a canceled
task already did stays done, so a write with several steps can be left half
finished. Boot's deferred calls run last.

A second Ctrl-C skips the wait and exits immediately.

A program can't catch `SIGINT` or `SIGTERM`: it always stops when asked. The
signals that mean "do something and keep running", such as `SIGHUP` to reread
configuration, arrive as values of a stream from
[std::signals](/reference/signals/).

## Testing background work

The function under test returns before its background work is done. A test
that sleeps and hopes is slow and sometimes fails. `Supervisor.flush` waits
until the supervisor's tasks have finished:

```nomi
test "signup sends a welcome email"
    signup("ada@example.com")

    Supervisor.flush(Config.notify)

    assert was_sent_to("ada@example.com")
end
```

To limit how long it waits, put `Task.within` around it:

```nomi
case Task.within(Duration.seconds(5), fn -> Supervisor.flush(Config.notify))
    Ok(_)         -> report_sent()
    Err(TimedOut) -> carry_on()
end
```

It returns as soon as the work is done, so a flush that usually takes 3 ms
still takes 3 ms. `TimedOut` ends the wait and not the work, which carries on
until it finishes or shutdown stops it.

A context deadline around the call is different: when it passes, it stops
all the code under it and returns nothing
([A deadline aborts](/concurrency/#a-deadline-aborts-it-doesnt-return)).

`Supervisor.flush` waits for tasks, not for actors, which run until shutdown.
Outside tests, call it at a checkpoint, such as before you report that
the queued notifications went out.

## Work that must survive a crash

Supervised work runs inside your program's process, so if the machine dies
before an email goes out, that email is lost. The shutdown timeout gives
work time to finish, but it doesn't promise that the work happens.

That's fine for a welcome email. It isn't fine for a password reset or a
receipt. A longer timeout won't fix it. Instead, enqueue a job with
[`std::jobs`](/reference/jobs/) in the same database transaction as the
change itself. The job is stored only if the transaction commits. A
`Worker`, built in boot and started in `main`, runs each stored job, and
runs it again if the process died before it finished, so a job's handler
must be safe to run twice.

This program saves an order and its receipt job in one transaction. The jobs
are in a SQLite database, kept in memory so that the example runs in this
page:

```nomi-run
// FILE: main.nomi
import
    std::duration.Duration
    std::io
    std::jobs.{self, Failure, Job, JobStore, Worker}
    std::sql.{self, Conn, Sql}
    std::supervisors.Supervisor
    std::timer
    sqlite
    sqlitejobs
end

struct App
    db:     Conn
    store:  JobStore
    worker: Worker
end

fn boot() -> Result<App, sql.Error>
    owner = Supervisor.new(max_running: 4)
    db = try sqlite.memory(owner)
    defer on error sql.close_quietly(db)
    try sqlitejobs.install(db)
    _ = try Conn.exec(db, Sql"CREATE TABLE orders (item TEXT, price INTEGER CHECK (price > 0))")
    store = try sqlitejobs.store(owner, db)
    Ok(App{db:, store:, worker: Worker.new(store, max_running: 2)})
end

once receipt_job = Job.new("receipt", send_receipt)

fn send_receipt(item: String) -> Result<Unit, Failure>
    io.print("sending the receipt for ${item}")
    Ok(Unit)
end

// Saves the order and its receipt job together, or neither.
fn place_order(item: String, price: Int) -> Result<Unit, sql.Error>
    Conn.transaction(App.db, fn tx ->
        _ = try jobs.enqueue(App.store, tx, receipt_job, item)
        _ = try Conn.exec(tx, Sql"INSERT INTO orders VALUES (${item}, ${price})")
        Ok(Unit)
    end)
end

fn main()
    must Worker.start(App.worker, [receipt_job])

    // The database refuses this price, so its receipt job goes too.
    dbg place_order("cake", -1)

    must place_order("tea", 4)

    // Give the worker time to send the receipt before the program ends.
    timer.sleep(Duration.seconds(1))
end

// FILE: nomi.toml
[package]
name = "orders"
entry_points = ["main"]

[dependencies]
sqlite = { dir = "tour_packages/sqlite" }
sqlitejobs = { dir = "tour_packages/sqlitejobs" }
```
<!-- expect
dbg line 48: place_order("cake", -1) = Err(Constraint{kind: Check, name: "orders_price_check", table: Some("orders"), column: Some("price")})
sending the receipt for tea
-->

The cake order enqueues its job first, and then the database refuses the
price. The transaction rolls back and takes the job with it, so only the
tea's receipt is sent. To keep jobs across a crash, open a file with
`sqlite.open(owner, "app.db")` instead of `sqlite.memory(owner)`.

In your own project, add the job store and the database driver:

```console
$ nomi add github.com/nomi-language/nomi/lib/jobs/sqlite
$ nomi add github.com/nomi-language/nomi/lib/sql/sqlite
```

For Postgres, add `lib/jobs/postgres` and `lib/sql/postgres` from the same
repository, and make the store with `pgjobs.store(db, url)`. The
[sqlitejobs](https://github.com/nomi-language/nomi/tree/main/lib/jobs/sqlite#readme)
and
[pgjobs](https://github.com/nomi-language/nomi/tree/main/lib/jobs/postgres#readme)
manuals say how to create the tables in a migration, and what else each
store does.

A test of what a job does needs no database.
[`std::jobs::testing`](/reference/jobs/testing/) has a `Memory` store, which
keeps jobs in memory, and `run_queued`, which runs what was enqueued.
[`std::sql::testing`](/reference/sql/testing/)'s `Fake` stands in for the
transaction:

```nomi-run
import
    std::jobs.{self, Failure, Job}
    std::jobs::testing.{self, Memory}
    std::sql::testing.Fake
end

fn send_receipt(order: Int) -> Result<Unit, Failure>
    if order > 0 then
        Ok(Unit)
    else
        Err(Failure.Discard("no such order"))
    end
end

once receipt_job = Job.new("receipt", send_receipt)

test "a receipt job runs once it is enqueued"
    concurrent scope
        store = Memory.new(scope)
        _ = must jobs.enqueue(store, Fake.new(scope), receipt_job, 42)
        ran = testing.run_queued(store, [receipt_job])
        assert ran |> Iter.map(fn run -> run.answer) |> Iter.to_list() == [Ok(Unit)]
        Ok(Unit)
    end
end
```
<!-- expect
ok a receipt job runs once it is enqueued
test result: ok. 1 passed, 0 failed
-->

This handler only checks the order. A real one sends the email with
[`std::mail`](/reference/mail/) ([Sending email](/http/#sending-email)).

The [`std::jobs`](/reference/jobs/) reference has the rest:

- **Unique jobs:** a `Unique` key keeps the same job from being stored twice.
- **Priorities:** a worker runs the job with the highest `priority` first.
- **Schedules:** a `Schedule` runs a job every hour, or every night at 3:00.

[Shared State](/shared-state/) is next. It keeps state that several tasks
share and change in one task that takes messages.
