# sqlitejobs

A durable job store for `std/jobs`, kept in a SQLite database, over
[`lib/sql/sqlite`](../../sql/sqlite). `sqlitejobs.store(owner, db)` returns
a `JobStore`, std/jobs' interface, so code written against `JobStore` runs
on it unchanged. It is written in Nomi.

```sh
nomi add github.com/nomi-language/nomi/lib/jobs/sqlite
nomi add github.com/nomi-language/nomi/lib/sql/sqlite
```

A release `nomi` adds them with those commands; with a `nomi` built from
source, add each by its directory in a checkout of
the repository: `nomi add ../nomi/lib/jobs/sqlite`.

A job is enqueued in the same transaction as the write it follows, and a
worker started in `main` runs it:

```nomi
import
    std::io
    std::jobs.{self, Failure, Job, JobStore, Worker}
    std::json.{FromJson, ToJson}
    std::sql.{self, Conn, Sql}
    std::supervisors.Supervisor
    sqlite
    sqlitejobs
end

pub struct App
    context: Context
    workers: Supervisor
    db:      Conn
    store:   JobStore
    worker:  Worker
end

pub struct NotifyArgs
    post_id: Int
end

derive ToJson for NotifyArgs
derive FromJson for NotifyArgs

once notify_job = Job.new("notify", notify)

pub fn boot() -> Result<App, String>
    workers = Supervisor.new(max_running: 16)
    db = sqlite.open(workers, "app.db") |> try Result.map_err(fn e -> "${e}")
    defer on error sql.close_quietly(db)
    sqlitejobs.install(db) |> try Result.map_err(fn e -> "${e}")
    store = sqlitejobs.store(workers, db) |> try Result.map_err(fn e -> "${e}")

    Ok(
        App{
            context: Context.root(),
            workers:,
            db:,
            store:,
            worker: Worker.new(store, max_running: 4),
        }
    )
end

fn main()
    must Worker.start(App.worker, [notify_job])
    // ... serve requests that call publish
end

fn publish(post_id: Int) -> Result<Unit, sql.Error>
    Conn.transaction(App.db, fn tx ->
        _ = try Conn.exec(tx, Sql"UPDATE posts SET published = true WHERE id = ${post_id}")
        _ = try jobs.enqueue(App.store, tx, notify_job, NotifyArgs{post_id:})
        Ok(Unit)
    end)
end

fn notify(args: NotifyArgs) -> Result<Unit, Failure>
    io.print("post ${args.post_id} published")
    Ok(Unit)
end
```

## What it does

- `sqlitejobs.store(owner, db)` returns a `JobStore` in the table
  `nomi_jobs` of the database `db` is connected to. An enqueue writes on
  the `Conn` it is given, so the job exists only if that transaction
  commits. `owner` runs the actor that wakes the workers, so the store is
  built in boot, under a supervisor, before the workers start.
- `schema.sql` is the tables and their indexes, for a project's migrations
  to copy. `sqlitejobs.install(conn)` runs it; every statement in it is
  `IF NOT EXISTS`, so it is safe on tables that already exist.
- `sqlitejobs.store` checks for `nomi_jobs` and `nomi_jobs_schedules`
  before it answers a `JobStore`, and is an error naming the one that is
  missing, so a project's boot fails before any worker starts:

  ```console
  database error SQLITE_ERROR: sqlitejobs: the tables nomi_jobs and
  nomi_jobs_schedules do not exist. Call sqlitejobs.install(conn) before
  sqlitejobs.store, or create them in a migration from lib/jobs/sqlite's
  schema.sql.
  ```

- A claim is one `UPDATE ... RETURNING` statement, highest `priority`
  first, then oldest. SQLite runs one write at a time on a database, so
  workers on any number of connections to one file never take the same
  job.
- Every time the store writes or compares is `Instant.now()`, bound as a
  parameter, so a test's virtual clock governs claims, leases and
  retention.
- SQLite has no `NOTIFY`. An enqueue that stores a job wakes every worker
  watching the store, without waiting. A connection runs its statements
  one at a time, so a worker woken while the enqueue's transaction is open
  claims once it commits or rolls back. That holds when the enqueue's
  `Conn` is the store's `db` or a transaction on it. A job enqueued on
  another connection to the same file, or by another process, starts at a
  worker's next poll.
- A unique enqueue is an `INSERT ... ON CONFLICT DO NOTHING` against a
  partial unique index over the jobs that hold a key, on the caller's
  `Conn`. A duplicate answers the holder's id with `duplicate: True`, and
  a key taken in a transaction that rolls back is free again.
- A worker started with schedules records each schedule's latest tick in
  `nomi_jobs_schedules`, in the same transaction as the tick's job, so
  every process can run the same schedules and each tick is enqueued once.
- A claimed job holds a lease its worker renews. When a process dies, any
  other worker makes its jobs available again once the leases run out. A
  rescued run counts as an attempt.
- Finished jobs are deleted once they are older than `retention` (a
  `store` argument, 7 days unless given), by any worker after a claim
  finds nothing due, 1,000 rows at a time.
- `sqlitejobs.overdue(conn, older_than)` lists up to 100 jobs, oldest
  first, due for longer than `older_than` that no worker has claimed.
- Each failed run is kept on the row in `errors`, with its attempt and
  time.
- It passes `std/jobs/testing`'s conformance suite, on an in-memory
  database and on two connections to one file.

## Not built

- A rate shared across processes, and a web UI.
- A rate limit is per worker process, as `std/jobs`'s `Rate` says.
