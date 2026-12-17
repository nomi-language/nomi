---
title: "Background Work"
description: "Keep work running after the call that started it, under supervisors: spawn into them, limit and restart what they run, shut down cleanly, and test it."
---

A [`concurrent` block](/concurrency/) waits for every task in it. Some work
shouldn't make its caller wait: the welcome email after a signup, the audit
record of a request, a worker that runs as long as the program.

That work belongs to a *supervisor*, an owner that lives as long as the
program. Your function returns, and the supervisor's tasks keep running.

## Starting work that outlives the call

This program accepts an order, and writes its audit record in the background:

```nomi-run
import
    std::duration.Duration
    std::io
    std::supervisors.Supervisor
    std::timer
end

struct Config
    audit: Supervisor
end

fn boot() -> Result<Config, String>
    Ok(Config{audit: Supervisor.new(max_running: 4)})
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

`handle_order` returns before the audit is written.

- `boot` makes the supervisor, and the app struct keeps it, so any function
  can read it as `Config.audit` ([App Fields & Defer](/app-fields/)).
- `Supervisor.spawn` starts a task under it and returns the task's handle.
  You don't have to await a supervised task, so this code drops the handle
  with `_ =`.
- [`Supervisor.flush`](/reference/supervisors/#supervisorflush) waits until
  the supervisor's tasks have finished.

`Task.spawn_each` starts a task for each item of a list:

```nomi
_ = Task.spawn_each(Config.notify, users, send_welcome)
```

One function can use a block and a supervisor. This one needs two values to
build its response, so it waits for them in a block. The audit can finish
later:

```nomi
fn handle_order(id: Int) -> Response
    (customer, price) =
        concurrent scope
            customer = Task.spawn(scope, fn -> fetch_customer(id))
            price = Task.spawn(scope, fn -> fetch_price(id))
            (Task.await(customer), Task.await(price))
        end

    response = build_response(id, customer, price)
    _ = Supervisor.spawn(Config.audit, fn -> record_audit(id, response))
    response
end
```

A supervisor and a block's scope are both an `Owner`. A function that takes
`owner: Owner` starts its work with `Owner.spawn(owner, ...)`, and its caller
chooses which of the two owns it.

## Declaring your supervisors

A supervisor is a set of rules for the tasks under it. Make one for each set
of rules your app needs:

```nomi
import
    std::duration.Duration
    std::log.Logger
    std::supervisors.Supervisor
end

struct Config
    audit:  Supervisor
    notify: Supervisor
    // Where background work reports failures nobody is awaiting.
    alerts: Logger
end

fn boot() -> Result<Config, String>
    Ok(Config{
        audit:  Supervisor.new(max_running: 4, shutdown_timeout: Duration.seconds(30)),
        notify: Supervisor.new(max_running: 50, shutdown_timeout: Duration.milliseconds(200)),
        alerts: Logger.text(),
    })
end
```

- `max_running:` is required. It is how many of the supervisor's tasks can
  run at once; the others wait their turn. [Actors](/shared-state/) and
  [streams](/concurrency/#a-stream-of-values) don't count. Choose it as for
  [a batch](/concurrency/#running-a-batch).
- `shutdown_timeout:` is how long the program waits for this supervisor's
  work when it [shuts down](#shutdown). The default is five seconds. Give slow
  work more, like a large upload, and work you can lose less, like a
  notification.
- `restart:` says whether a task that breaks runs again
  ([Restarting work that breaks](#restarting-work-that-breaks)).

Group work by how it should be handled, not by feature. The `notify`
supervisor handles all outgoing notifications, so they share one limit. A
long-lived worker usually gets a supervisor of its own, since its timeout and
restart rule are about that one worker.

Supervisors are built while `boot` runs, in `boot` or in a function it calls.
`Supervisor.new` anywhere else is a compile error. If each request built its
own `max_running: 8` supervisor, a thousand requests could run eight thousand
tasks against the same database.

Spec: [Supervision](/spec/concurrency/#supervision).

## An `Err` nobody would see

Here is a common bug with background work:

```nomi
// send_email returns a Result, and nobody is around to look at it.
_ = Supervisor.spawn(Config.notify, fn -> send_email(user.email, body))
```

Nomi refuses it: ``this function returns Result<Unit, String>, but a function returning Unit is expected here, so an `Err` would be lost``.

The task handles the `Err` itself, before it returns:

```nomi
_ = Supervisor.spawn(Config.notify, fn -> send_welcome(user))

fn send_welcome(user: User) -> Unit
    case send_email(user.email, welcome_body(user))
        Ok(_)  -> Unit
        Err(e) -> log.error(Config.alerts, "welcome to ${user.email} failed: ${e}")
    end
end
```

## Stopping a task and limiting its time

A supervised task runs as long as it needs, until the program shuts down. To
limit it, use [`timer.with_timeout`](/concurrency/#a-time-limit) inside the
task, and decide there what a timeout means:

```nomi
_ = Supervisor.spawn(Config.notify, sync_prices)

fn sync_prices() -> Unit
    case timer.with_timeout(Duration.minutes(5), fetch_prices)
        Ok(prices)    -> save_prices(prices)
        Err(TimedOut) -> log.warn(Config.alerts, "price sync took over 5 minutes")
    end
end
```

To stop one task, keep its handle and call `Task.cancel`, as
[in a block](/concurrency/#canceling-one-task).

## Restarting work that breaks

A supervised task fails when it [traps](/concurrency/#when-a-task-fails),
such as at a `must` on `None`. By default the supervisor reports the failure
and does not run the task again. Choose another rule when it should:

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

A `Permanent` worker that returns has a bug, so its return is reported too. A
task that you or shutdown canceled never runs again, under any rule.

An `Err` is not a failure, so it restarts nothing. A task can retry its own
`Err` values in a loop. It can't catch a trap in its own code, so a restart is
the only retry for one.

### A worker that runs forever

Write a long-lived worker as if it runs forever.
[`timer.every`](/reference/timer/#timerevery) runs a job, waits, and runs it
again:

```nomi
fn outbox_worker()
    timer.every(Duration.seconds(1), fn -> drain_pending(Config.outbox))
end
```

When the program starts shutting down, `timer.every` returns as soon as the
job in progress does. Canceling the worker interrupts the wait. Put cleanup in
a `defer`, which runs however the work ends.

### When restarts stop

A task that fails at once and restarts at once would use up the CPU and fill
the logs. So each restart waits longer than the one before, and the
supervisor gives up after `max_restarts` restarts or after `max_elapsed` spent
retrying, whichever comes first. The
[`Backoff`](/reference/supervisors/#enum-backoff) reference has the delays
and the defaults. Then `on_give_up` decides what happens:

- `GiveUp.Report`, the default, reports the failure and carries on. The
  supervisor's other tasks keep running. This suits the welcome email.
- `GiveUp.Exit` shuts the program down and exits with a non-zero status. This
  suits an outbox worker, where the program is no use if the queue isn't
  processed. It doesn't start the program again; whatever started the process
  decides that. Where nothing will, such as in a desktop app, use
  `GiveUp.Report`.

Spec: [Failures and restarts](/spec/concurrency/#failures-and-restarts).

## Shutdown

Shutdown starts when `main` returns, or when the process gets `SIGINT`
(Ctrl-C) or `SIGTERM` (a container being stopped).

1. Each supervisor's tasks get its `shutdown_timeout:` to finish what they
   started. The supervisors wait in parallel, so a 30-second timeout and a
   200 ms timeout don't add up.
2. Work still running then is canceled, and the program waits up to a second
   for it to run its deferred calls.
3. Boot's deferred calls run last.

Anything a canceled task already did stays done, so a write with several
steps can be left half finished. [Actors](/shared-state/#when-an-actor-stops)
stop between the second step and the third.

A second Ctrl-C skips the wait and exits immediately. A program can't catch
`SIGINT` or `SIGTERM`, so it always stops when asked. Signals that mean "do
something and keep running", such as `SIGHUP` to reread configuration, arrive
as values of a stream from [`std::signals`](/reference/signals/).

Spec: [Flushing and shutdown](/spec/concurrency/#flushing-and-shutdown).

## Testing background work

The function under test returns before its background work is done. A test
that sleeps and hopes is slow and sometimes fails. `Supervisor.flush` waits
exactly as long as the work takes:

```nomi
test "signup sends a welcome email"
    signup("ada@example.com")

    Supervisor.flush(Config.notify)

    assert was_sent_to("ada@example.com")
end
```

Flush is useful outside tests too, before you report that the queued
notifications went out. Put `timer.with_timeout` around it to limit the wait.
When the time runs out only the wait ends, and the work carries on.

To test restarts and workers, use
[`clock Clock.Virtual`](/testing/#virtual-time). The waits are the same as in
production, but they take no real time.

## Work that must survive a crash

Supervised work runs inside your program's process. If the machine dies before
an email goes out, that email is lost, and no shutdown timeout changes that.

That's fine for a welcome email. It isn't fine for a password reset or a
receipt. Store that work in your database as a job, which a worker runs again
if the program died before it finished. [Jobs](/jobs/) shows how, after
[Databases](/databases/).

[Shared State](/shared-state/) is next. It keeps state that several tasks
change in an actor.
