// Package std is Nomi's standard library: the `.nomi` source of every std
// module, embedded into the binaries (std.go), and the Go side that analyzes
// it once per process ([Shared], [Load], [All]) and makes the artifact a
// release embeds ([StdArtifact]). How the stdlib is built from its modules'
// interfaces and a module at a time is in shared.go's file comment.
//
// This comment says what std holds and what lib/ holds, what `host` means,
// and how the std modules written only in Nomi are built. The steps for a new host function are in
// internal/stdlibbindings' package doc.
//
// # Std and lib
//
// std holds what Go's standard library and a few small libraries the
// compiler's module requires can back (std/fs, std/sql's vocabulary,
// std/http over net/http, std/toml over BurntSushi/toml, std/passwords'
// Argon2id, scrypt and bcrypt and std/cipher's ChaCha20-Poly1305 over
// golang.org/x/crypto). lib/ holds
// first-party packages that carry an engine of their own or are
// opinionated layers over std: lib/sql/sqlite (SQLite) and lib/image
// (C image codecs), each compiled to WebAssembly in the package and run by
// std::wasm, and lib/markdown (CommonMark with GitHub's extensions),
// lib/play (the book's companion library for animations and small
// games, over std::picture and std::canvas),
// lib/sql/postgres (the Postgres driver, over std::net and std::tls),
// lib/sql/migrate (the migration runner sqlkit's `migrate` calls),
// lib/sql/sqlkit, lib/jobs/postgres, lib/jobs/sqlite and lib/storage/s3,
// which are Nomi alone over std and the drivers. No lib package binds Go.
//
// Each lib package is a directory of this repository with its own
// nomi.toml, and holds no Go. One release tag versions the repository, so
// every lib package a project depends on is taken at that one tag. A package
// that depends on a sibling names it in [dependencies] by the sibling's
// directory alone (`sqlite = { dir = "../sqlite" }`), which a project that
// fetches the package reads as the sibling at the same tag (internal/pkgcache
// package doc), so a sibling's entry never needs a version.
//
// TestLibModules in cmd/nomi runs their Nomi tests, the shop example's
// generated-code check and `nomi effects --check` on each. Its postgres
// runs skip without `initdb` and `postgres` on PATH and on
// Windows. The tour attaches the Nomi sources of each lib package a block
// imports, read from the package's directory, which lib/embed.go, the one
// Go file under lib/, embeds (internal/tourpackages package doc).
//
// # What host means
//
// `host` means the implementation is outside Nomi and the standard library
// owns it. Where the Go code sits is a layout question the binding table
// (internal/stdlibbindings) answers, not something the declaration spells.
// That is OCaml's arrangement under one keyword rather than two:
// `external length : string -> int = "%string_length"` marks a compiler
// primitive and `external open : ... = "unix_open"` marks a C stub, both
// `external`, with the symbol saying which.
//
// The implementation sits in one of two places:
//
//   - rt, the runtime library the VM runs over. The language primitives:
//     `String.trim`, `Map.get`, `Int.add`, `Bytes.length`, the `Iter`
//     adapters.
//   - A package in the compiler's module (internal/stdcalendar,
//     internal/stdio, internal/stdregex, ...). These wrap a library or an
//     OS facility, and keeping them out of rt puts their dependency and
//     their binary size on the programs that ask for them. std/calendar is
//     why a hello-world artifact contains no `time/tzdata`. The stdlib is
//     one Nomi package, so such a Go package is not separately distributable
//     and carries no nomi.toml.
//
// # Modules written only in Nomi
//
// The modules below have no Go package of their own. Each is lowered with
// each program (`programStdModules`, internal/irbuild/programstd.go), so its
// structs can stand in public signatures. Where one crosses into Go, the
// crossing is named with the package that implements it.
//
// # Logging and actors
//
// std/log and std/log/testing are Nomi alone, no `host fn`, and so is
// std/actors but for an actor's inbox and the slot a call waits on
// (std/actors/host's `Inbox` and `Slot`, rt's ActorInbox and ReplySlot)
// and what `Owner.serve` and `Owner.spawn` call: `Scope.start_serving?`,
// `Supervisor.start_serving?`, and `Closer.start` and
// `Closer.start_serving?` for `Actor.as_owner`. A
// `Logger` is an opaque struct over a private `Sink`: text, JSON, discard,
// or the recorder's, which writes each record as one JSON array (time in
// nanoseconds, level, message, then `[key, kind, value]` per field) that
// `std::log::testing.run` decodes into `Record`s; an array keeps field order,
// which a JSON object does not. Each record is one `Writer.write_text`; a
// failed write is dropped. std/log names a level `Debug` and a std file has
// no prelude, so it imports `debug.Debug` for the synthesized `impl Debug`
// headers, which the unused-import check counts as a use.
//
// An actor is a task of the owner `Actor.new` is passed, a supervisor or
// a block's scope, looping (`hold`) over `Inbox.take` on its inbox (64
// letters unless the call says otherwise) and ending when the inbox
// closes. It holds a private `Held`: the value, the callers whose
// function answered `Wait`, oldest first, each its slot and its attempt,
// whether the step just taken changed the value, and the length at which
// that list is next pruned. The inbox holds `Letter`s: a
// change sent with no caller, a call's step with its slot, and `Closed`,
// which the inbox was made with and which `take` answers once it is
// closed and drained, so a take answers a value of the type parameter on
// its own and the generated adapter builds no Option around one. Each
// letter's step is a function on `Held`. `Inbox<M>`'s parameter is
// phantom to the builder (internal/irbuild's stdHostSpecs), since every
// inbox is one rt handle; its functions that name `M` elsewhere cross it
// as the machine's own value. `get_and_update`'s `on_undelivered` is a default
// before the trailing function, so an omitted one is filled as in
// any cross-file call: the callback goes to the last slot and the
// instance's accessor fills the default (`slottedOperands`,
// `methodInstAccessors` in internal/irbuild).
//
// A sent change runs in the actor's task, so its trap ends the run. A call
// puts a `Slot` in its letter and waits on it. The slot is a `host type`
// of the nested internal module std/actors/host, since a module lowered
// with each program declares no `host type`; it holds a value of any type,
// so a `Letter<T>` carries it whatever the call answers. The caller's
// `defer on error`, which runs when the caller traps or is canceled and
// does not wait, withdraws from it. The actor runs a call's step with
// `Slot.run` (rt's ReplySlotRun, through `answer`): in the actor's own
// task, stopped as a canceled task is when the caller withdraws, and not
// run at all when it withdrew first. Its `Outcome` gives the next `Held`,
// or keeps the old one when the step trapped (the caller gets `Trapped`
// with the trap's text from the `Failed` outcome, and the trap fails no
// block) or was stopped. The step answers the slot with `Slot.answer?`,
// and the actor's `Trapped` or `Stopped` refuses it; neither waits. An
// answer the slot refuses, or the caller's withdrawal finds and did not
// return, goes to the caller's `back`. For a call given `on_undelivered`, that
// sends the change `on_undelivered` makes of it with `Inbox.hand_back` (rt's
// ActorInboxHandBack), which never waits, past the inbox's size, since the
// actor's own task may hand an answer back into its own full inbox.
// `Actor.send_or_drop` puts with `Inbox.put_now` (rt's ActorInboxPutNow),
// which answers whether the inbox had room and never waits.
// `Actor.send_after` puts with `Inbox.put_after` (rt's ActorInboxPutAfter):
// a runtime timer, no task, that queues the change as a hand-back does
// once it fires, and drops it on an inbox closed by then. A change the
// actor's own task sent belongs to that run of the task: rt drops it,
// pending or queued, when the run ends, so a restart that runs `on_start`
// again does not double a timer.
//
// `get`, `update` and `get_and_update` send one kind of call, built by
// `attempted`: its step runs the caller's attempt once, inside the call
// (`arrived`). The attempt turns the function's `Turn` into a `Tried`:
// `Answered` with the next value, `Waits`, or `Done` for a `get` that
// was answered, which leaves the value as it was. Only an attempt that
// waits is kept, as a `Waiter`, so a call answered at once keeps nothing.
// After a step that changed the value, `settled` tries the callers
// waiting, each attempt through `answer` on the caller's own slot, so a
// caller that left is skipped and a trap answers its own caller
// `Trapped`. A slot therefore runs as many times as its caller waits (rt's
// ReplySlotRun makes each run's context afresh). An arrival that finds the
// list at its prune length first drops the callers that left, found by a
// `Slot.run` of nothing, which runs nothing on a withdrawn slot. A run that
// ends with a trap or a cancellation (a `defer on error` per letter), and
// the run's end, refuse each caller still waiting `Stopped`, since a
// deferred call has no trap text. Both keep the state with the inbox too
// (`run_ended`, rt's ActorInboxKeep), where a restart finds it: the run's
// closure gives it to `on_restart`, which makes the state of the new run.
// What is kept is dropped once `on_start` has returned, so a start that
// traps before then leaves it for the next, and when the task has ended for
// good. `on_start` runs at the start of each run, after `on_restart` and
// before the first take.
//
// An actor that will not run again shuts its inbox (`shut`): it closes
// the inbox and answers each queued call `Stopped`, so a later change or
// call answers `Stopped` too. `Actor.new` starts the actor with
// `Owner.serve`, the one function both owners answer, passing the
// inbox's `Closer` (`Inbox.closer`, rt's Closer: the inbox with its
// element type left out, so `Owner` stays non-generic and std's impls of
// it are lowered once for the process) and `shut` as
// the function to run once the task will not run again. A Scope serves
// with `Scope.start_serving?` (rt's ScopeServe) and a Supervisor with
// `Supervisor.start_serving?` (rt's SupervisorServe), `host fn`s std
// declares without `pub`. Both owners end what they serve by one rule (rt
// package doc, "Ending what an owner serves"): a stream's queue closes when
// the owner begins to end, and the actors' inboxes close after the owner's
// other tasks have ended (a block's spawned tasks, `Scope.start`, or every
// supervisor's ordinary tasks after their grace period), one at a time,
// the actor started last first, each ended before the next closes. So an
// actor's `on_stop` function finds the actors started before it open,
// whichever owner holds them. A block's task runs `ended` as it ends, on a
// trap or a cancel among other ways; a supervisor runs `ended` once the
// task has ended for good: it completed, or it failed and the restart rule
// gave up. It never runs between restarts, so a restarted actor keeps its
// queue and its place in the order. A task the drain closed is not
// restarted. An owner that has ended, or whose actors have begun to close,
// starts nothing, and `ended` runs at once. A completed actor's inbox is
// already closed and empty, so `shut` does nothing there; a task the drain
// cancels runs nothing, and its inbox is already closed.
//
// `Actor.as_owner(actor)` answers a third `Owner`, std::actors'
// `ActorOwner`, which holds the actor's `Closer`. Its `serve`
// calls `Closer.start_serving?` and its `spawn` `Closer.start`, std::tasks'
// `host fn`s, which the machine answers on the actor's own owner, read
// from rt (rt's ActorOwnerOf), with the actor as the task's parent: the
// task is the actor's helper, which closes just before it and ends with
// its run (rt/served.go, "An actor's helpers"). A spawn is an ordinary
// task of the actor's owner, and on an actor that has closed or ended
// nothing starts.
//
// # Background jobs
//
// std/jobs and std/jobs/testing are Nomi alone. A `Job<A>` erases to a
// `AnyJob` through `impl AnyJob for Job<A> where A: FromJson`, so a worker
// keys a `List<AnyJob>` of mixed argument types by kind in a `Map`. No
// `AnyJob` or `JobStore` function returns `self` or takes two `self` operands,
// so both dispatch on interface values. `jobs.enqueue<A>` is a free function
// writing through `Queue.insert` on the caller's `Conn`.
//
// `run_one` runs the handler in a task and waits for its `Task.outcome`
// under `Task.within(timeout)`, so it sees a trap at once and a timeout
// before the handler ends; then it cancels the task, which reaches a host
// call in progress through the frame it runs on. A library cannot set
// `App.context`, so the timeout is the worker's.
//
// `Worker.new` creates two supervisors, so it can run while boot builds the
// app value: `loops` (`.Transient`) holds the claimer, the scheduler and
// what the queue's watcher starts; `runs` holds the jobs, with
// `max_running`. Both have the worker's shutdown timeout. Handlers arrive in
// `Worker.start`, in `main`, because boot runs what it references and a
// handler reads app fields. The claimer is an actor of a private
// `Claiming`, and each change it runs calls one `claim` with an `Event`:
// `Woken` (from the queue's `watch`, sent with `Actor.send_or_drop`, so a
// wake never waits), `SlotFreed` (from each run as it ends) and `TimerDue`
// (its own, sent with `send_after`). `on_start` sends the first `Woken`
// with `send_after` at once, at each start, and `on_restart` forgets the
// timer, which ended with the run that armed it. Each change captures the
// actor, which `claim` passes on to what arms a timer or starts a run.
// Each change claims one job at a time while a slot is free and the
// rate's `next_allowed` has passed, spawning
// each under `runs` with `Supervisor.spawn_with_end`, whose `ended` sends
// `SlotFreed`. A slot is free while `runs` has fewer than `max_running`
// unfinished tasks (`Supervisor.unfinished`, rt's SupervisorUnfinished),
// a count a run leaves before its `ended` runs, so the claimer keeps no
// count of its own, and one its supervisor starts again after a crash
// counts the runs still going. A freed slot claims only when the claimer
// had stopped for want of one, since otherwise a wake or its timer comes
// next. A claim moves `next_allowed` to `max(next_allowed, now - slack) +
// interval`, with `slack` the burst's `interval * (burst - 1)`. An empty
// claim runs `rescue` and `prune` and arms a tick a poll later; a rate that
// says wait arms one at the instant it allows. One tick is armed at a time:
// one that a sooner one replaced still arrives, as one more claim. Once the
// program starts shutting down the claimer claims nothing (`timer.slept?`
// of no time answers `False`). The drain gives `runs` its grace period and
// cancels what is left, then closes the claimer's inbox before the store's
// actors, which were started before it: it handles what was queued, and
// its `on_stop` calls `release` for its worker id. A task beside the handler
// renews the lease every third of it, and is canceled when the run ends.
//
// A unique key is resolved in Nomi: `Unique.key_for` writes kind, key and,
// with a period, the period's start as one JSON array, so no two part lists
// write one key; `NewJob` carries the string and when the key is free again.
// A backend compares strings only. Priority orders claims before due time.
//
// Schedules. Given any, `Worker.start` starts a second actor in `loops`,
// with one change, that calls `enqueue_due` per schedule and sends itself
// the next with `send_after` at the earliest next tick, the first from
// `on_start`; the drain drops that change. `enqueue_due` reads
// `JobStore.last_tick`,
// finds the latest tick at or before now, and passes its job to
// `JobStore.record_tick`, which records the tick and inserts the job in one
// transaction. The job's unique key is the schedule's name and the tick,
// held until the job is deleted, so a racing second process's duplicate is turned
// away by the key; the record only spares the insert. With no record a
// scheduler records now and enqueues nothing, which tells a new schedule
// from one that was down. Interval ticks are whole multiples since the
// epoch, so processes agree without talking. A cron tick is found on Int
// wall times (month, day, hour, minute, each step jumping to the next
// possible start, with Vixie cron's either-day rule), then resolved through
// std/calendar: a fold takes `Disambiguation.Earlier` and the search
// continues past a time not after the start, so the second occurrence never
// ticks; a gap resolves to the transition, found by bisecting seconds
// between the `Earlier` and `Later` readings. The latest tick at or before
// now comes from a window before now that doubles until it holds a tick,
// then a walk forward. `Cron` is a `CheckedLiteral` refusing any slot, so
// `build` cannot fail; `Cron.parse` is the same at check and run time.
//
// Postgres. lib/jobs/postgres is Nomi over lib/sql/postgres. Renew, settle
// and release match on id, attempt and worker, so a settle after a rescue
// changes nothing; the table name option rewrites `nomi_jobs` in each
// statement. The watcher is an actor whose changes connect and report a
// listener lost. `on_start` sends the first connect with `send_after`, and
// `on_restart` drops the listener, which ended with the last run.
// A connect opens a listener under the watcher (`Actor.as_owner`), known by
// when it was opened, and starts a task under the worker's `loops` that
// reads `Listener.stream`, wakes the worker for each notification, and
// sends `lost` with that time when the stream ends with an error. `lost`
// closes the listener and connects again five seconds later with
// `send_after`, but only for the listener it holds: a restart ends the
// earlier start's listener, whose reader runs on and reports it lost to
// the new start. The drain stops the stream, so the reading task returns. A unique key
// is a partial unique index over rows that hold one
// (`unique_until = 'deleted' OR state IN ('available', 'running')`); an insert
// is `ON CONFLICT ... DO NOTHING`, then, if nothing was stored, a select of
// the holder (the insert waits for an open transaction holding the key, so
// the select sees its outcome). Ticks are rows of `<table>_schedules`,
// upserted with `GREATEST`. `install` also runs schema_upgrade.sql's
// `ADD COLUMN IF NOT EXISTS` statements.
//
// SQLite. lib/jobs/sqlite is Nomi over lib/sql/sqlite, with the same
// statements where SQLite has them. `install` runs schema.sql, which an
// `embed` declaration carries, so the tables are written once. A claim is
// one `UPDATE ... WHERE id IN (SELECT ... LIMIT n) RETURNING`, never a
// select then an update, which a second connection's write would make
// busy; RETURNING has no order, so the claim sorts. Every time is
// `Instant.now()` bound as a parameter, written as the driver's UTC text,
// which sorts in time order with or without a fraction. Queue and kind
// lists are JSON arrays read by `json_each`. With no `NOTIFY`, the store
// is an actor under the owner `store` takes, holding each worker's wake;
// an insert that stores a job sends it, with `send_or_drop`, a change that
// calls them. The woken claim runs on the store's connection, which runs a
// statement only after a transaction open on it ends, so it sees the
// enqueue once committed. Ticks are upserted with `max`.
//
// `std::jobs::testing.conformance` is the backend suite: `Memory` passes
// it without the rollback rule, lib/jobs/postgres passes all of it on
// `postgres.scratch()`, and lib/jobs/sqlite on an in-memory database and
// on two connections to one file.
//
// # Mail
//
// std/mail and std/mail/testing are Nomi. Two encodings are Go's, through
// std/mail/host (rt/mail.go, pure): quoted-printable bodies
// (mime/quotedprintable) and the `Date` header (RFC1123Z in UTC). The SMTP
// client is Nomi over std/net's `Connection`: it upgrades with `tls.client`
// for STARTTLS or dials `tls.dial` for implicit TLS, and reads replies with
// `Reader.read_line`. So mail inherits std/net's `connect` class (no row of
// its own for `nomi build`'s target check), its cancellation rule, and the
// network runner. Go's net/smtp is frozen, takes no context and has no
// implicit TLS. `SmtpConfig.timeout` is set as the connection's deadline
// before each command and reply. One send is one connection.
//
// `mail.render` is the one encoder every backend (`Smtp`, `Memory`, others)
// calls, and it checks the message before anything connects. Output is
// 7-bit: RFC 2047 base64 encoded words, cut between graphemes (Go's
// `mime.BEncoding` cuts between runes, so this stays in Nomi), for a
// subject, display name or header value that is not printable ASCII or
// holds `=?`; quoted-printable bodies; base64 attachments; CRLF; header
// lines folded before spaces at 78 characters. Boundaries are fixed strings
// starting `=_`, which neither encoding can produce, so output is
// deterministic for a given Message-ID and date.
//
// `std::mail::testing.with_smtp_server` serves one connection at a time on a task
// of its `concurrent` block, with `std::http::host.test_certificate` for
// STARTTLS; `conformance` runs against `Memory` and `mail.smtp` on it in
// std's `//!` cases. vmhost/mail_smtp_test.go runs a program against a Go
// fake server (STARTTLS with AUTH PLAIN and LOGIN, implicit TLS, no TLS)
// and parses what arrives with Go's net/mail, mime and mime/multipart,
// independent parsers.
//
// # Sessions
//
// std/sessions is Nomi. It seals with std::cipher: a `SessionKey` holds an
// AES-256-GCM `Key`, and `cipher.seal` puts a random 12-byte nonce before
// the ciphertext and tag. A cookie's value is that, in unpadded base64url,
// over a JSON object: `c` and `s` (Unix seconds the session began and was
// last written), `f` (flash messages for the next request) and `v` (the
// app's value through `ToJson`, absent for none). The additional data is
// `nomi session 1 <cookie name>`, so a value sealed for one cookie does not
// open as another, and a format change is a label change.
// `SessionKey.derive` is the secret's HMAC-SHA256 under a fixed label.
// `open` tries `key`, then each of `previous_keys`; anything that fails to
// open, decode or parse, or is past `max_age` or `idle_timeout`, is no
// session. `with_session` writes nothing when the response already sets the
// cookie (`Response.cookies`); otherwise it deletes a cookie that did not
// open and rewrites one whose flash was read or whose last-seen time is a
// minute old under an idle timeout. `write` replaces any `Set-Cookie` of
// the same name, so the last write wins. There is no server-side store; one
// would keep an id in the same sealed cookie behind the same `Session` and
// `write`.
//
// # Passwords and JWTs
//
// std/passwords, std/signatures and std/jwt are Nomi. passwords' hashers
// cross into `hash.pbkdf2_sha256` (crypto/pbkdf2 in rt/digest.go) and its
// internal std/passwords/host (internal/stdpasswords, over
// golang.org/x/crypto): Argon2id, scrypt and bcrypt. PBKDF2, Argon2id and
// scrypt are salted from `random.secure_bytes` and their key derivations
// are Pure and Unbounded rows; bcrypt draws its own salt, so its hash is an
// effect named std::passwords and its verify a Pure, Unbounded row. A
// stored hash is a PHC string (`Phc`), or bcrypt's own `$2a$` encoding
// passed through; `verify` picks the first `PasswordHasher` whose
// `recognizes` accepts the string's algorithm id, so a module adds an
// algorithm by implementing the interface. Every PHC hasher compares with
// `hash.equal_in_constant_time?`.
//
// std/signatures crosses into internal/stdhttp (its package doc,
// "Signatures"). jwt uses `hash.hmac_sha256` for HS256 and
// `signatures.sign_with` and `valid_with?` for the rest; a key holds the one
// algorithm it was made for, which a token's `alg` must name.
//
// # Encryption and key exchange
//
// std/cipher and std/key_exchange are Nomi over their internal host
// modules, both internal/stdcipher (its package doc): AES-GCM and AES-CTR
// over Go's crypto/aes, ChaCha20-Poly1305 and XChaCha20-Poly1305 over
// golang.org/x/crypto, and ECDH over Go's crypto/ecdh. They are the one
// AEAD and the one key agreement in the implementation; std/sessions seals
// with std::cipher. The Nomi side holds each algorithm's lengths, checks
// keys and nonces, and draws a seal's nonce and a cipher key with
// `random.secure_bytes`, so every crossing but a key-exchange key's
// generation is a Pure row. HKDF is `hash.hkdf` over Go's crypto/hkdf in
// internal/stdhash, with the HMAC of any `hash.Algorithm`. None is in a
// family, so a program that encrypts runs on the lean runner.
//
// # Compression
//
// std/compress is Nomi over std/compress/host, internal/stdcompress (its
// package doc): gzip, zlib and raw deflate over Go's compress packages.
// It is the one compressor in the implementation: std/http's `compress`
// middleware and `testing.decompressed` call it. Its readers and writers
// are rt's streams made as they are read or written (rt.NewPullReader,
// rt.NewPushWriter), so a read of the wrapped stream runs on the frame of
// the read; a stream that is not valid fails a read with std::io's
// `Error.Corrupt` or `Error.Truncated`. It is in no family, so a program
// that compresses runs on the lean runner. Formats whose engines Go's
// standard library lacks (zstd, brotli) belong in lib/, compiled to
// WebAssembly as lib/image's codecs are.
//
// # System information and the monotonic clock
//
// std/system is Nomi over std/system/host, internal/stdsystem (its package
// doc): the operating system, the architecture, the CPU count, the
// hostname, the executable's path, the user, the user's directories and
// the memory the program holds. Each row is Outside with no class: every
// target answers it, a js/wasm or wasip1 module with `Error.Unsupported`
// for what it has none of, so nothing refuses a program at build. The
// directories read the process's environment in the host, not the
// program's `Startup`. std/process's `process.id` is a row of the same
// kind in std/process/host.
//
// std/instant's `Monotonic` is an opaque Int of nanoseconds since a reading
// rt takes when the process starts (rt.MonotonicNow), on Go's monotonic
// clock, which setting the wall clock does not move. Under a virtual clock
// the reading is the bubble's clock, so a test's sleeps add up exactly.
// It has a row in internal/irbuild's opaqueSpecs, since `Monotonic.now`'s
// Go signature names it.
//
// # Object storage
//
// std/storage and std/storage/testing are Nomi alone. No `Store` function
// returns `self` or takes two `self` operands, so it dispatches on interface
// values; `storage.local` and `s3.store` each return a `Store` over a
// private struct, so boot code can pick a backend with an `if`.
//
// Keys. Every backend calls `check_key` first, and `check_content_type` in
// `put`. The key grammar (no empty segment, no segment starting with `.`,
// no control character, no `\`) is what keeps the local store inside its
// root, with no path cleaning. Every other character is allowed, as in S3,
// so the local store writes `%`, characters Windows refuses, a trailing `.`
// or space, and a device name's first letter as `%XX` (`file_names`);
// escaping `%` keeps the mapping one-to-one. `storage.join_key` escapes each
// segment for a public URL, since `Url.join_path` takes segments as already
// escaped and drops a join whose `%` is not an escape. There is no rule
// that keys `a` and `a/b` coexist: S3 allows it and a directory tree
// cannot.
//
// Local store. It goes through std/fs, so `std::fs::testing.run` sandboxes it.
// `put` writes the content type to `<root>/.nomi-storage/types/<key>`, then
// the bytes to `<root>/<key>`, each with `WriteMode.ReplaceAtomically`,
// whose temporary file starts with `.` so no key names it. A key whose path
// is a directory or runs through a file is `NotFound`; a file without a
// type file is typed by `http.detect_content_type`. `storage.handler`
// responds through `Response.content` (Go's `ServeContent`, for ranges and
// conditional requests), then sets the stored type on a 200 or single-range
// 206.
//
// Listing. `Store.list` pages by `storage.page`: entries under the prefix
// in key order, each key holding the delimiter after the prefix folded into
// its common prefix and deduplicated, then those after the continuation,
// `limit` of them; the continuation is the last key or prefix shown. Keys
// under one prefix are contiguous, so a prefix continuation skips all of
// them. `Memory` and the local store use it; the local store walks its
// root, skips every path with a segment starting with `.` (types directory,
// temporary files) and decodes `%XX`. S3's `ListObjectsV2` pages on the
// server with an opaque token.
//
// `Memory` keeps a `Map<String, Object>` in an `Actor<State>`, as
// `std::jobs::testing.Memory` does. `std::storage::testing.conformance` runs
// each rule on a fresh store from `open`; `Memory` passes it, and the
// corpus runs the local store through it in a sandbox and in a temporary
// directory.
//
// S3. lib/storage/s3 is Nomi over std/http, no Go. Its signer follows SigV4
// for S3: one URI encoding of the path (no double encoding, no `.`
// normalization), the query re-encoded and sorted, every header signed with
// `host`, and the body's SHA-256 or `UNSIGNED-PAYLOAD`. The path is escaped
// for every byte outside `A-Z a-z 0-9 - _ . ~` by its own `uri_encode`
// (std/url's escapers keep `$` and write a space as `+`), also used for a
// listing's query, and the request's `Url` carries it in `raw_path` when it
// differs, so Go sends what was signed. Error documents and `ListObjectsV2`
// pages are read with std/xml. Each attempt is signed afresh; one that ends
// `Unavailable` (transport failure, 429 or 5xx) retries after 100 ms, then
// 400 ms, plus up to half again from the clock's nanoseconds. A library
// cannot read the context, so a retry does not check the deadline; a passed
// deadline unwinds the task. Tests sign AWS's three published examples and
// use std/http/testing, including a fake server over a `Memory` that runs
// the conformance suite and refuses a request whose escaped path differs
// from `uri_encode`'s. lib/storage/minio runs the suite against a real
// MinIO; TestLibModules skips it without `minio` on PATH.
package std
