# pgjobs

A durable queue for `std/jobs`, kept in a Postgres table, over
[`lib/sql/postgres`](../../sql/postgres). It is Nomi with no Go code of its
own.

```nomi
import {
    std/jobs.{self, Job, Worker}
    postgres
    pgjobs
}

fn boot() -> Result<App, String> {
    url = "postgres://localhost/app"
    db = postgres.pool(url)
    queue = pgjobs.queue(db, url)
    Ok(App{context: Context.root(), db, queue, worker: Worker.new(queue, max_running: 4)})
}

fn publish(post_id: Uuid) -> Result<Unit, sql.Error> {
    sql.transaction(App.db, fn tx -> {
        _ = Conn.exec(tx, Sql"UPDATE posts SET published = true WHERE id = ${post_id}")?
        _ = jobs.enqueue(App.queue, tx, notify_job, NotifyArgs{post_id})?
        Ok(Unit)
    })
}

fn main() {
    Worker.start(App.worker, [notify_job])
    ...
}
```

## What it does

- `pgjobs.queue(db, url, table: "nomi_jobs", retention: 7 days)` answers a
  `Queue`. An enqueue writes on the `Conn` it is given, so the job exists
  only if that transaction commits.
- `schema.sql` is the table and its indexes, for a project's migrations to
  copy. `pgjobs.install(conn)` creates them where they are missing, for
  tests and small apps. Another `table:` name renames the table, its
  indexes and its `NOTIFY` channel; it must be lowercase letters, digits and
  `_`.
- A worker claims due jobs with `FOR UPDATE SKIP LOCKED`, so workers in any
  number of processes never take the same job.
- A claimed job holds a lease its worker renews. When a process dies, any
  other worker makes its jobs available again once the leases run out, so
  no process leads. A rescued run counts as an attempt.
- An enqueue sends `NOTIFY` on the table's name, which Postgres delivers at
  commit. Each worker listens on it, so a job starts at once rather than at
  the next poll. The listener stops as soon as shutdown starts.
- Finished jobs are deleted once they are older than `retention`, by any
  worker after a claim finds nothing due, 1,000 rows at a time.
- `pgjobs.stuck(conn, older_than)` lists jobs due for longer than
  `older_than` that no worker has claimed: their kind is one no running
  worker handles, or no worker runs their queue.
- Each failed run is kept on the row in `errors`, with its attempt and
  time.
- It passes `std/jobs_testing`'s conformance suite.

## Not built

- Recurring and cron jobs, unique jobs, priorities, a rate shared across
  processes, and a web UI. See the design's *Out of the first version*.
- A rate limit is per worker process, as `std/jobs`'s `Rate` says.

## Tests

`nomi test lib/jobs/postgres` runs on `postgres.scratch()`'s throwaway
server, which needs `initdb` and `postgres` on `PATH`. The example in
[`../examples/notify`](../examples/notify) ports an app's notification jobs
from River and runs them on a real worker.
