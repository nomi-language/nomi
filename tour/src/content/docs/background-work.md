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
  run at once. A supervisor for one long-lived worker uses
  `max_running: 1`. For anything else, choose it as for
  [a batch](/concurrency/#running-a-batch).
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

    _ = Owner.spawn(Config.audit, fn -> record_audit(id, resp))
    _ = Owner.spawn(Config.notify, fn -> try_notify(id))

    resp
end
```

`handle_order` returns right away, and the audit write and the notification
keep running under their supervisors. `Owner.spawn` returns a `Task`, which
this code throws away with `_ =`.

In this complete program the handler returns before either audit task
finishes. [`Supervisor.flush`](/reference/supervisors/#supervisorflush) waits until
every task under the supervisor has finished:

```nomi-run
import
    std::actors.Agent
    std::duration.Duration
    std::supervisors.Supervisor
    std::tasks.Owner
    std::timer
end

struct Config
    context: Context

    audit: Supervisor
    // Adds up what the audit tasks wrote, so `main` can look.
    written: Agent<Int>
end

fn boot() -> Result<Config, String>
    // The agent runs until shutdown, so it has a supervisor of its own,
    // and flushing `audit` waits only for the audit tasks.
    books = Supervisor.new(max_running: 1)

    Ok(Config{
        context: Context.root(),
        audit:   Supervisor.new(max_running: 4),
        written: Agent.new(books, 0),
    })
end

fn main()
    dbg handle_order(1)
    dbg handle_order(2)

    // Wait for the audit trail only here, at the end.
    _ = Supervisor.flush(Config.audit)
    dbg audited_total()
end

fn handle_order(id: Int) -> String
    _ = Owner.spawn(Config.audit, fn -> record_audit(id))
    "order ${id} accepted"
end

fn record_audit(id: Int) -> Unit
    // Stands in for the slow part: a write or an API call.
    timer.sleep(Duration.milliseconds(50))
    _ = Agent.update(Config.written, fn total -> total + id)
end

// The two ids arrive in either order, so the agent sums them.
fn audited_total() -> Int
    must Agent.get(Config.written, fn total -> total)
end
```
<!-- expect
dbg line 30: handle_order(1) = "order 1 accepted"
dbg line 31: handle_order(2) = "order 2 accepted"
dbg line 35: audited_total() = 3
-->

Both responses come back before either audit is written. Either audit may
finish first. `max_running` limits how many run at once, not their order.
`Supervisor.flush` waits for everything the supervisor holds, an agent
included, which never finishes. That is why the agent has its own.

Each function lives on the type it needs. `Supervisor.new` and
`Supervisor.flush` need the supervisor, `Owner.spawn` needs an owner, and
`Task.await`, `Task.outcome` and `Task.cancel` need only the handle,
whichever kind of owner the task has. A block's task must be awaited or
canceled before the block can end. A supervisor's task need not be, because
the supervisor waits for it.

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
    _ = Owner.spawn(Config.audit, fn -> record_audit(id, resp))
    resp
end
```

## Failures can't vanish quietly

Here is a common bug with background work:

```nomi
// send_email returns a Result, and nobody is around to look at it.
_ = Owner.spawn(Config.notify, fn -> send_email(user.email, body))
```

Nobody has to await a supervisor's task, so its `Err` would be lost. Nomi
refuses it: ``this function returns Result<Unit, String>, but a function returning Unit is expected here, so an `Err` would be lost``.

Instead, the task decides, before it returns, what to do if its work
failed:

```nomi
_ = Owner.spawn(Config.notify, fn -> send_welcome(user))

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

`Owner.spawn` has no `timeout:` argument; a context deadline limits how
long work can take. The task stops at whichever comes first: the deadline,
`Task.cancel`, or shutdown.

A task under a supervisor doesn't get the deadline of the code that started
it, since background work is meant to outlast the request that started it.
Its limit is its supervisor's `shutdown_timeout:`. The context's values do
carry over: a value `Context.with_value(Config.context, TraceId("t-1"))`
adds, `Context.value(Config.context, TraceId)` reads in the background task
too.

## Restarting work that breaks

A supervised task fails when it traps, since its body cannot return a
`Result`. By default, `Restart.Temporary`, a supervisor restarts nothing and
only reports failures. Choose another restart rule in `boot` when a failed
task should run again:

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

`Restart.Transient` restarts a task that failed. A task that completed, or
that you canceled, is not restarted.

### Work that shouldn't finish

A restart happens when a task fails. For one-off work, a task that returns
is done, and running it again would be a bug. A worker that should run until
it is stopped is different. If it returns by itself, something went wrong.
Nomi can't tell these apart, so you say which one you have.

`Restart.Permanent`, as `workers` has above, means the work should never
end on its own. If a task returns, that counts as a failure, so it is
reported and restarted. Without it, a worker that returned would stay
stopped and nothing would report it.

When shutdown or `Task.cancel` stops a permanent task, it is canceled, not
failed, so shutdown still works.

### A worker that runs forever

Write a long-lived worker as if it runs forever. It never checks whether it
was canceled: the runtime stops it at its next call, loop round or wait.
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

A task can retry its own `Err` values in a loop. It can't catch a trap in
its own code. The restart rule is the first thing that sees those.

To test restart schedules, use
[`clock Clock.Virtual`](/testing/#virtual-time). The waits are the same as
in production, but they take no real time.

## Shutdown

Shutdown starts when `main` returns, or when the process gets `SIGINT`
(Ctrl-C) or `SIGTERM` (a container being stopped).

First, each supervisor's tasks get its `shutdown_timeout:` to finish the
work they already started. The supervisors wait in parallel, so a 30-second
timeout and a 200 ms timeout don't add up. Agents and actors stay open
meanwhile, so these tasks' last calls are answered.

Then agents and actors close one at a time, the last started first,
whichever supervisor holds them. Each handles the messages already queued
and runs its `stopped:` function before the next one closes, so it can
still call those started before it. The longest `shutdown_timeout` among
their supervisors bounds this step. [Shared State](/shared-state/) covers
`stopped:` and `Actor.owner`, which holds what an actor starts for itself.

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

The code a test of background work calls returns at once, and the work
happens somewhere else. A test that sleeps and hopes is slow and sometimes
fails.

`Supervisor.flush` waits until the supervisor's tasks have finished. Without
a limit it always returns `Flushed`, so the examples assign it to `_`:

```nomi
test "signup sends a welcome email"
    signup("ada@example.com")

    _ = Supervisor.flush(Config.notify)

    assert was_sent_to("ada@example.com")
end
```

To limit how long it waits, pass a `Wait`:

```nomi
case Supervisor.flush(Config.notify, Wait.UpTo(Duration.seconds(5)))
    .Flushed  -> report_sent()
    .TimedOut -> carry_on()
end
```

It returns as soon as the work is done, so a flush that usually takes 3 ms
still takes 3 ms. `TimedOut` cancels nothing: the work carries on until it
finishes or shutdown stops it.

A context deadline around the call is different: when it passes, it stops
all the code under it and returns nothing
([A deadline aborts](/concurrency/#a-deadline-aborts-it-doesnt-return)).
Use `Wait.UpTo` when you want to find out and then decide.

Outside tests, call flush at a checkpoint, such as before you report that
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
must be safe to run twice. `lib/jobs/postgres` keeps the jobs in a Postgres
table.

A test needs no database. std::jobs::testing's `Inline` queue keeps jobs in
memory, std::sql::testing's `Fake` stands in for the transaction, and
`run_queued` runs what was enqueued:

```nomi-run
import
    std::jobs.{self, Failure, Job}
    std::jobs::testing.{self, Inline}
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
        queue = Inline.new(scope)
        _ = must jobs.enqueue(queue, Fake.new(scope), receipt_job, 42)
        ran = testing.run_queued(queue, [receipt_job])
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

An enqueue can carry a `Unique` key, and a second enqueue while the first
job waits stores nothing. It can carry a `priority` too. Work that recurs is
a `Schedule`, such as
`must Schedule.cron("nightly", Cron"0 3 * * *", report_job, args, zone: "America/New_York")`,
passed to `Worker.start` with `schedules:`. Every process can run the same
schedules, and each tick is enqueued once.

[Shared State](/shared-state/) is next. It keeps state that several tasks
share and change in one task that takes messages.
