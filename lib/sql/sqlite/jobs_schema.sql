-- The tables lib/sql/sqlite keeps jobs in, for a project's migrations to
-- copy. `sqlite::jobs.install(conn)` runs this file as it is, for tests and
-- small apps, so every statement is IF NOT EXISTS.
--
-- A time is TIMESTAMPTZ, which the driver reads as an Instant and writes as
-- UTC text that sorts in time order. `args` is the arguments' JSON text: a
-- column declared JSON has numeric affinity, which would keep a JSON number
-- as an SQLite number.

CREATE TABLE IF NOT EXISTS nomi_jobs (
    id            INTEGER     PRIMARY KEY AUTOINCREMENT,
    queue         TEXT        NOT NULL DEFAULT 'default',
    kind          TEXT        NOT NULL,
    args          TEXT        NOT NULL,
    state         TEXT        NOT NULL DEFAULT 'available'
                  CHECK (state IN ('available', 'running', 'completed', 'discarded')),
    attempt       INTEGER     NOT NULL DEFAULT 0,
    max_attempts  INTEGER     NOT NULL,
    run_at        TIMESTAMPTZ NOT NULL,
    locked_until  TIMESTAMPTZ,
    locked_by     TEXT,
    errors        JSON        NOT NULL DEFAULT '[]',
    inserted_at   TIMESTAMPTZ NOT NULL,
    finished_at   TIMESTAMPTZ,
    priority      INTEGER     NOT NULL DEFAULT 0,
    unique_key    TEXT,
    unique_until  TEXT        CHECK (unique_until IN ('finished', 'deleted'))
);

-- Due jobs, highest priority first, then oldest.
CREATE INDEX IF NOT EXISTS nomi_jobs_ready ON nomi_jobs (queue, priority DESC, run_at, id) WHERE state = 'available';
CREATE INDEX IF NOT EXISTS nomi_jobs_lease ON nomi_jobs (locked_until)                    WHERE state = 'running';
CREATE INDEX IF NOT EXISTS nomi_jobs_done  ON nomi_jobs (finished_at)                     WHERE state IN ('completed', 'discarded');

-- A job holds its unique key while it is available or running, or, when its
-- unique_until is 'deleted', while the table keeps it.
CREATE UNIQUE INDEX IF NOT EXISTS nomi_jobs_unique ON nomi_jobs (unique_key)
    WHERE unique_key IS NOT NULL AND (unique_until = 'deleted' OR state IN ('available', 'running'));

-- Each schedule's latest tick a scheduler reached.
CREATE TABLE IF NOT EXISTS nomi_jobs_schedules (
    name      TEXT        PRIMARY KEY,
    last_tick TIMESTAMPTZ NOT NULL
);
