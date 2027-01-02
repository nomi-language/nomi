---
title: "Jobs"
description: "Store work that must survive a crash as a job, in the same transaction as the change it belongs to, and let a worker run it until it succeeds."
---

[Background work](/background-work/) runs inside your program's process. If
the machine dies before a receipt goes out, the receipt is lost.

A *job* is stored in your database instead. You enqueue it with
[`std::jobs`](/reference/jobs/) in the same
[transaction](/databases/#transactions) as the change it belongs to, so both
are saved or neither is. A `Worker` runs each stored job, and runs it again if
the program died before it finished.

## Storing a job with the change

This program saves an order and its receipt job in one transaction. The
database is in memory, so that the example runs in this page:

```nomi-run
// FILE: main.nomi
import
    std::duration.Duration
    std::io
    std::jobs.{self, Failure, Job, JobStore, Worker}
    std::sql.{self, Conn, Sql}
    std::timer
    sqlite
end

struct App
    db:     Conn
    store:  JobStore
    worker: Worker
end

fn boot(startup: Startup) -> Result<App, sql.Error>
    scope = Startup.scope(startup)
    db = try sqlite.memory(scope)
    defer sql.close_quietly(db)
    try sqlite::jobs.install(db)
    _ = try Conn.exec(db, Sql"CREATE TABLE orders (item TEXT, price INTEGER CHECK (price > 0))")
    store = try sqlite::jobs.store(scope, db)
    Ok(App{db:, store:, worker: Worker.new(scope, store, max_running: 2)})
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

    // A real program keeps running. This one waits a moment, so that the
    // worker can run the job before `main` returns.
    timer.sleep(Duration.milliseconds(200))
end

// FILE: nomi.toml
[package]
name = "orders"
entry_points = ["main"]

[dependencies]
sqlite = { dir = "tour_packages/sqlite" }
```
<!-- expect
dbg line 46: place_order("cake", -1) = Err(Constraint{kind: Check, name: "orders_price_check", table: Some("orders"), column: Some("price")})
sending the receipt for tea
-->

`boot` passes the program's scope to the database, the job store and the
worker, and each of them starts tasks that run as long as the program does.
The `defer` in `boot` runs after `main` returns, so the database stays open
until then
([Databases](/databases/#one-connection-for-the-whole-program)).

The cake order enqueues its job first, and then the database refuses the
price. The transaction rolls back and takes the job with it, so only the
tea's receipt is sent. To keep jobs across a crash, open a file with
`sqlite.open(scope, "app.db")` instead of `sqlite.memory(scope)`.

In your own project, add the SQLite package, which has the driver and the job
store:

```console
$ nomi add github.com/nomi-language/nomi/lib/sql/sqlite
```

For Postgres, add `lib/sql/postgres` from the same repository, and make the
store with `postgres::jobs.store(db, url)`. The manuals for
[SQLite](https://github.com/nomi-language/nomi/blob/main/lib/sql/sqlite/JOBS.md)
and
[Postgres](https://github.com/nomi-language/nomi/blob/main/lib/sql/postgres/JOBS.md)
say how to create the tables in a migration, and what else each store does.

## Failures and restarts

A handler returns a [`Failure`](/reference/jobs/#enum-failure) in its `Err` to
say what happens to the job next:

- `Retry` runs it again later, and waits longer after each failed attempt.
- `Snooze` runs it again after a delay you give, and doesn't count as an
  attempt.
- `Discard` gives up on it.

A handler that traps, or runs past the job's `timeout`, counts as a `Retry`.
A job that has failed `max_attempts` times is discarded.

When the program shuts down, the worker takes no more jobs, and the ones it
is running get five seconds to finish. A job that doesn't finish stays in the
database and runs after the program starts again.

A job may run twice: the program can die after the receipt is sent and before
the job is marked done. So write a handler that is safe to run again, such as
one that checks whether the receipt was sent.

## Testing a job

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
        assert ran |> Iter.map(fn run -> run.outcome) |> Iter.to_list() == [Ok(Unit)]
    end
end
```
<!-- expect
ok a receipt job runs once it is enqueued
test result: ok. 1 passed, 0 failed
-->

This handler only checks the order. A real one sends the email with
[`std::mail`](/reference/mail/).

The [`std::jobs`](/reference/jobs/) reference has the rest:

- **Unique jobs:** a `Unique` key keeps the same job from being stored twice.
- **Priorities:** a worker runs the job with the highest `priority` first.
- **Schedules:** a `Schedule` runs a job every hour, or every night at 3:00.

[Pictures, Animation & Sound](/pictures-animation-and-sound/) is next. It
draws in the browser, and plays sounds there.
