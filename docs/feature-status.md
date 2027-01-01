# Nomi Implementation Status

A contributor dashboard. The spec, [`spec.md`](spec.md),
is canonical for what the language does: **if a feature appears there
without a "Status: not yet implemented" callout, it works.** This file does
not re-list language features. It tracks a punch list of spec sections that
are still aspirational, the parts of shipped features that are not built, the
tooling capabilities the spec does not describe, and known defects. How each
part is built is in the crate doc of the crate that builds it
(`rust/<crate>/src/lib.rs`; [`AGENTS.md`](../AGENTS.md) lists the crates).

For the forward view (big-ticket initiatives and their order) see
[`roadmap.md`](roadmap.md).

---

## Aspirational language features

Spec sections with a "Status: not yet implemented" callout.

None.

`grep -n "Status: not yet" docs/spec.md` should
match each item above.

## Decisions: intentionally not adopted

- **Interface composition / `extends`.** Multi-bound `where` clauses (`where T: A and B`) cover consumer-side composition, and `embeds` enums cover heterogeneous collections, so an interface-inheritance mechanism would add a second way to say both.
- **Variants as types.** A variant declared inside an enum is not a type (spec §4 *Variants as Parameter Types*). `embeds` already makes a struct or distinct type declared on its own a variant, a subtype of the enum and a narrowing target, so a function that takes one variant takes that type. Making inline variants types too would add a second way to say it, and a rule for whether `Shape.Rectangle{...}` builds a `Rectangle` or a `Shape`. Rust, Swift, Haskell, F#, Elm and Gleam make the same choice and write the wrapping struct; Scala 3 and Kotlin, whose enum cases are classes, do not.
- **Read-only (matchable but not constructable) fields.** `opaque` stays all-or-nothing: a type either exposes its fields for construction, matching and access, or hides all three behind its own functions.
- **Generic validated structs, and literals checked per instance.** A validated struct takes no type parameters; a generic subtype (`subtype Span<T> ...`) covers a rule over a generic type. A subtype literal whose type names a type parameter of the declaration around it (`Short[]` as a `Short<T>` in `fn empty<T>`) is an error naming `option_from`, and is not checked again at each instance of that declaration (spec §4 *Literals and `option_from`*).

## Known quirks and open defects

- **Some deadlocks are not reported.** A program stops with a report when every task waits for another of its tasks (spec §16 *Deadlock*), and the report errs toward silence where the engine cannot tell whether a wait could end. These are never reported: a task in `ConcurrentScope.flush`; a wait on a stream that only the program's shutdown ends (`signals.stream`), even where no shutdown signal can arrive (`nomi test`, a host's call); a program kept for a host's calls (`export fn`); and, in a process that runs programs one after another (the REPL, `nomi test`), a later program while a task an earlier one's drain abandoned is still in a call outside Nomi. Such a program waits as before, and `nomi test` fails the case at its time limit.
- **`continue` in `Iter.loop` retries with the same state.** By design, and stated in the spec's `loop` section. `continue (i + 1, s)` is a checker error naming the working form.
- **Programs the checker accepts and the engine cannot run.** The builder declines some bodies. `nomi check` lowers the program without running it and reports each declined body that `main` or a test reaches as an error at the expression the builder stopped at, one per function; a function only a declined function calls is reported once its caller lowers. It takes test files and directories of them, and lowers each case as `nomi test` would; on a stdlib module it lowers the module's `//!` cases. `nomi run` stops with the same errors before its first effect, and `nomi test` reports each case it cannot run as `BLOCKED` with the same error; `NOMI_DEBUG_LOWERING=1` adds the builder's own reason to each as a hint. The language server reports them when a file is opened or saved and 400 ms after the last edit of a burst. Each shape found is listed here. None is known.
- **Some names that are not UTF-8 stop a program.** An environment variable, the working directory, the directory for temporary files, the program's own path, and the name of the user or the machine are Strings, and the program that reads one that is not UTF-8 ends with an error.
- **A host outside ASCII stops the program that asks it.** `Client` sends no request to `http://münchen.example/`, and keeps no cookies for it: the program ends with `unsupported: a request to a host outside ASCII`. A server whose redirect names such a host ends the client's program so too. Its name in Punycode works.
- **A response body that fails looks whole.** When the function of a `Body.Produce` returns an `Err`, the server ends the response as if the function had finished, so the client takes what came for all of it.
- **Equal Decimals can be different keys.** `100d` and `Decimal.round(100.4d, -2, .HalfEven)` are equal, but a Map or a Set holds both.
- **A cancel does not end a wait for a `once`** that another task is computing. The canceled task goes on when the value is there.
- **A call to an actor can go unanswered.** When the function that the actor runs for a call awaits a canceled task, the actor goes on and the caller waits forever.
- **A function written inside a `concurrent` block makes no tail call.** The same holds inside an `assert`, the value of a `break` and a slot of a typed literal. One that calls itself there more than 100,000 times traps with a stack overflow.
- **An error after a redirect names the first address.** `Error.Connect` holds the address the program asked for, beside the reason the one it was sent to failed.
- **`String.ends_with?` traps on a regex that leaves a `\Q` open** (``Regex`\Qab` ``).
- **Decoders.** `Json.decode("1 ]")` and `Json.decode("1 }")` are `Ok(1)`. `Toml.decode` puts a table that only a dotted key makes after the other keys, where its doc comment promises the order written.
- **The disk and the sandbox of `std::fs::testing` differ.** `fs.create_dir(path, parents: True)` of a file is `NotADirectory` on the disk and `AlreadyExists` in the sandbox. `fs.rename` to a directory is always `AlreadyExists` on the disk; in the sandbox a file's is `IsADirectory`, and an empty directory is replaced. The sandbox also takes a path through a file (`b.txt/../new`) and then lists `new` twice.
- **WebAssembly modules.** A trap in an import that a module's start function calls becomes an `Err` of `wasm.instantiate`. A memory of 4 GiB says that its size is 0.
- **Compiling from a program.** `compiler.run` is an `Err` for a program that ends with status 0 through `Err(Exit{code: 0, ...})`, and its output is lost.
- **The REPL.** An interface with a default function cannot be typed, since the input ends at the function's `end`. A program run there has no standard input. Ctrl-W after the first word deletes the whole line, the Delete key on an empty line ends the session, and a line found with Ctrl-R is kept in the history as an empty one.
- **`nomi run --watch`** does not see the repair of an imported file whose only declaration had a syntax error, until another file changes.
- **`nomi types`** writes a subtype as `unknown`, where its JSON is its base type's.
- **A test of a doc comment in a type's body** that reaches an app field stops with a machine error, where the same test of a file-level function is refused by the checker with the reason.
- **Nested `subtests`.** The report of a row whose helper runs its own `subtests` counts the inner rows that failed and does not show them.
- **`nomi mcp`.** `type_at`, `definition` and `references` read an old text of a file that changed on disk, until a tool names that file. `search_std` does not find `option_from` of a subtype by its types, and answers a search for a subtype with functions that return its base.

## Gaps in shipped features

Parts of a shipped feature that are not built. Each line is open work.

- **Tasks.** Rule 3 (spec §16 *Static guarantees*) finds a
  `Task` that leaves its block in a value whose type holds one, the
  block's `ConcurrentScope` by the names and literals that hold it, and a function
  that captures either. A scope a call returns inside another value is
  not found, and what is started on it after the block never runs. A lazy
  `Iter` or stream built from such a function may leave it, and a task it
  starts afterward is canceled.
  Rule 2 holds a handle a caller binds alone, in
  a list or through a tuple pattern. One a call returns inside a struct,
  or in a tuple bound to one name, it does not hold.
- **Subtypes and validated types.** A validated struct's literal is checked when the
  program is compiled only when it writes every field as a literal; one
  that leaves a field to its default is an error naming `option_from`. `option_from` of a subtype
  whose parents share an ancestor runs that ancestor's rule once for each
  parent, since a rule is reached only through its type's `option_from`.
  An element's range reaches only a lambda passed straight to
  a std `Iter` function over a range literal, `Range.from`, `Iter.from`,
  a collection literal or an adapter chain of them (spec §4 *Value
  ranges*): a source bound to a name first, a `once` table, the items
  of `Iter.chunks` and `Iter.windows`, and `Iter.iterate` give none, and
  `1..n` stays a `Range<Int>`, since `Range<T>` is invariant.
  A `once` reaches other code with the range its type states, not its
  exact value, and a Duration's typed literal has no range.
  A generic type other than std::json's containers reads no subtype as
  FromJson, since its impl is one for every instance of one kind (spec
  §4 *Subtypes*): `Box<Port>` and std::presence's `Presence<Port>` are
  no `FromJson`.

- **Checked literals.** `Url`, `Toml`, `Cron` and std::http's `Route` are the std types that implement `CheckedLiteral`; `Regex`, `Uuid` and the calendar types keep `Literal`, since their slots splice text or can fail. `LiteralError`'s fields have no defaults, so a `check` names all three. A checked literal with no slots is built each time it is reached, not once per site as a backtick literal is. A `Url` path slot of `.` or `..` is written `%2E` or `%2E%2E`, which a WHATWG URL parser, as browsers use, still reads as a dot segment. A `Toml` literal checks its static text with a stand-in for each slot, so two key slots that hold the same value at run time, or a key slot whose value matches a static key, write a key twice, which a TOML reader refuses; an `Int` slot outside 64 bits is written whole, which a reader may refuse too. A typed literal in a generic function that nothing calls is not checked: `Date"2026-02-34"` passes there.

- **JSON options.** A `ToJson.Options` or `FromJson.Options` literal in a program writes `rename_all`: one that leaves it to its default is not supported yet.
- **Streams.** Deadlines on pollable reads: a file read runs to completion, and only a read of standard input can be canceled.
- **Terminal.** A Windows console's resize events reach no program: std::signals' `Signal.WindowChange` is `SIGWINCH`, which only Unix sends, so a program on Windows asks `terminal.size()` each time it draws. A key with a modifier other than Ctrl or Alt on a letter (Ctrl-Up, Shift-Tab, Alt-Backspace), a mouse event and a bracketed paste read as `Key.Unknown` with their bytes. Ctrl-Z with `keep_signals` stops the program with the terminal still raw, since nothing handles `SIGTSTP` and `SIGCONT`; `SIGHUP` and `SIGQUIT` end it with no drain, so they leave raw mode too. On Windows `terminal.size_of(.Stdin)` is `None`, since a console's size belongs to its output. `dbg` and the test report color any character device (`/dev/null` too), where `terminal.supports_color?` asks whether the stream is a terminal.
- **Files.** `Metadata.created` is `None` on Linux, where only `statx` reads it. Windows answers no `owner` or `changed`, and `fs.set_owner` there is `Unsupported`; a wasip1 module has no owners and no `fs.disk_usage`. On Linux a release's `nomi`, which is static, names only the users and groups in `/etc/passwd` and `/etc/group` (`fs.user_name`).
- **File watching.** `fs.watch` polls: each poll lists every watched directory and reads every entry's metadata, about 6 ms for 1,000 files, and a change waits up to `WatchOptions.interval` to be reported. A write that keeps a file's size within the file system's timestamp granularity is missed. A watcher the operating system notifies (inotify, kqueue, `ReadDirectoryChangesW`) is the upgrade if a need appears; the API already promises only what such a watcher can deliver, `Rescan` included.
- **Effect classes.** No real target lacks `files` yet; `--web` prints a note when a program uses files. `nomi check --target` and a `[build] targets` list for the language server are not built. A refusal names a call's opening parenthesis as its column.
- **Effects lists.** The walk is conservative: an impl counts whether or not its type is ever constructed, and every `Display` body counts once any value is rendered. A module or package is charged only for calls written in its own files. A default-argument accessor is reported as a plain call. A `std::` name is checked against the modules a program can import, not against the modules whose functions have effects. A public generic function whose body the compiler cannot read with its type parameters held as their bounds is an `effects-not-determined` error under `[effects.self]`. A call of an interface's function that has type parameters of its own counts no implementation, so a public function that makes one is said to have no effects. Two calls at the same line and column of dependencies' files with one name count as one. An effect of a `noun` is reported at the start of its file.
- **Recursion check.** A cycle of calls that passes through another file is not checked for calling itself forever.
- **Generic interface functions through an interface value.** A call of an interface function with type parameters of its own on a value held as the interface does not lower when it leaves a defaulted parameter out, or when its type arguments nest more than 16 deep, as they do in a function that calls itself through the interface at a larger type argument each time. `nomi check` reports each as not supported yet. The checker rejects the same recursion through a generic function (spec §4 *Generics*) but not through a dispatch.
- **`io.replay`.** `Replayed` is not generic, so it does not carry `run`'s value.
- **Numbers and lists.** Compact and scientific notation, and ICU's contextual list words (Spanish `y`/`e`). `String.join_list` takes a `List<String>`, not an `Iter`, because a std function cannot take an `Iter<T>` unless it is generic, and a generic one's defaults cannot be left out.
- **Money.** Accounting patterns (`(€12.50)`), cash rounding (CHF's 0.05), `Currency.name`, and currency spacing beyond CLDR's `alphaNextToNumber` patterns. Names are carried only for currencies some region uses today; a historical currency's name is its code.
- **Dates and times.** Time zone names (a `Full` or `Long` time writes the GMT offset), flexible day periods (`B` is written as AM/PM), quarter and week names and fields, `OffsetDateTime.format`, `DateTime.parse_in`, `parse_in` of a `NaiveDateTime`, CLDR's `appendItems` (a skeleton field no available format has is appended after a space), and calendars other than the Gregorian. A fixed pattern's `y` writes a year before 1 as its era's year with no era (`-000044` is `45`), so `parse_with` reads it back as a year of the common era, and no pattern reads a signed year (`u`). The zone the machine is set to (`DateTime.local_zone`) is an `Err` where it has no IANA name to read: on Windows without `TZ`, and where `/etc/localtime` is a copied zone file rather than a link. `DateTime.to_string` leaves out the seconds of an offset (New York before 1883 is -4:56:02), and a field that is parsed may hold a sign (`2024-+1-01`).
- **Collation and case.** The `search`, `searchjl`, `unihan`, `zhuyin`, `eor` and `emoji` collation types and `alt` variants, `en-US-POSIX`'s rules, `maxVariable`, `-u-kr-` and `-u-kv-`, and Greek upper-casing without accents. Grapheme clusters follow Unicode 15.0, which splits an Indic conjunct such as `क्ष` in two.
- **HTTP.** A program's functions that a connection calls (TLS `certificate_for` and `verify`, a server's connection-state, error-log and shutdown hooks, HTTP/2's error counter, the proxy-connect hook) run on the task that waits in the call that set them off: the server's `serve`, the client's send, a handshake or a TLS accept. So a TLS listener runs each handshake on the accepting task, one at a time. Request tracing records events as data (`Tracer`) rather than calling back. `Request.read` and `Response.read` read the body whole, and a multipart form read whole (`multipart_form`, `read_multipart_form`) is held in memory; `multipart_parts` streams. `Url` has no `ToJson`. A request to a host outside ASCII is refused. In a browser a request goes through `fetch`, and a program cannot serve, dial or bind a socket. `http.compress` writes gzip only.
- **TLS.** TLS 1.2 and 1.3 only: a configuration that allows nothing newer than 1.1 stops the program as not supported yet. So do a cipher suite with CBC, 3DES, RC4 or the key exchange of RSA when it is the only one, a curve other than X25519, P-256 and P-384, a certificate's own key of P-521, one of RSA under 2,048 bits, a certificate authority with name constraints or policies, and a client's certificate checked against the roots of macOS or iOS. A key exchange with ML-KEM is not offered, and renegotiation never happens, whatever `renegotiation` says.
- **Sockets.** There are no raw IP sockets, and no Multipath TCP. A Unix socket carries no ancillary data, so file descriptors cannot be passed over one, and that is not planned: it would need a descriptor type, which std does not have on purpose. Windows has no Unix datagram sockets, no `SO_REUSEPORT` and no socket activation: `std::udp` and `std::net` answer `Error.Unsupported` for the first two, and `net.inherited_listeners` and `udp.inherited_sockets` an empty list.
- **WebSockets.** permessage-deflate is spoken with no context takeover only: each message is compressed on its own, an offer that asks the server's window under 2^15 bytes is declined, and no other extension is negotiated. A message is sent as one frame, never fragmented, and a received one is joined whole in memory up to `max_message_size`; there is no streamed message. A text message's UTF-8 is checked once it is whole, so a bad byte in an early fragment is reported when the last arrives. WebSockets over HTTP/2 (RFC 8441) are not built: `accept` needs an HTTP/1.1 connection. `close` waits a fixed five seconds for the peer's close frame. A program in a browser cannot connect, since the browser's `WebSocket` API is not used. `std::http::testing.open_websocket` sends a fixed `Sec-WebSocket-Key`.
- **Rate limiting.** std has no rate-limiting middleware, on purpose. A limiter in the process counts the requests one instance sees, so N instances behind a load balancer let N times the limit through, and a restart forgets the counts. Deployments limit at the proxy or CDN in front, or in a store the instances share; a limiter over such a store could be a `lib/` module later.
- **Sessions.** `std::sessions` keeps the whole session in its cookie. There is no server-side store, so `Session.clear` cannot revoke a copy of the cookie taken earlier, and a session over 4 KB sealed gets a 500. Flash messages are strings.
- **Background jobs.** A start rate shared across processes (`Rate` holds one worker process), and a web UI. `Memory` ignores the `Conn` an enqueue gives it, so a rolled-back enqueue still stores its job there. A schedule's handler is not told the tick it runs for, a cron expression has no seconds field, and a unique key is always written by the caller, never derived from the arguments. A unique `period` is counted on the enqueuing process's clock.
- **Mail.** `std::mail` sends through SMTP only; a provider's HTTP API (tags, tracking, stored templates) would be a `lib/` package. Not built: internationalized addresses (SMTPUTF8, IDNA domains), quoted local parts and domain literals, inline images (`multipart/related`), CRAM-MD5 and XOAUTH2, connection reuse and pipelining, partial delivery (a refused recipient fails the whole send), DKIM signing, and setting a message's Message-ID.
- **Object storage.** Objects move whole, as `Bytes`: no multipart uploads, streamed gets and puts, copy, conditional writes, ETags, metadata beyond the content type and `Cache-Control`, tagging or versioning. `lib/storage/s3` takes a static key pair, with no session token, instance role or profile, and manages no buckets. `storage.handler` reads the whole object into memory before it responds. `storage.local` cannot hold keys `a` and `a/b` at once, and two concurrent puts to one key may pair one's bytes with the other's content type. `storage.local` lists by walking its whole directory on each call, and a listing has no ETag or storage class.
- **Logging.** `std::log`'s times are written with a `+00:00` offset, not `Z`.
- **Signals.** A program receives `SIGHUP`, `SIGUSR1`, `SIGUSR2` and `SIGWINCH` through `std::signals`, and no other signal: `SIGINT` and `SIGTERM` are the runtime's shutdown, on purpose. Windows, a browser and WASI deliver none, and `signals.stream` answers `Error.Unsupported` there. A burst of one signal while a value waits unreceived is one value, as the system coalesces it.
- **Processes.** A started program's standard input from `Stdin.Inherit` or `Stdin.From` is copied through the running program, so the child sees a pipe rather than the terminal, and so do its output and error under `process.run`. Windows sends only `Signal.Kill`, so `Child.stop` kills at once there, and sends no signal to a process group. A program is looked up on the running program's `PATH`, not on one the command's `env` sets; and `process.spawn` does not use the command's `stdin`.
- **System information.** `std::system` has no total of the machine's memory (`Memory` has the process's resident memory). A user's id is a String: the numeric uid on Unix, the security identifier on Windows.
- **Encodings.** base32.
- **Encryption and key exchange.** `std::cipher` seals and opens whole `Bytes`, with no streaming form for data too large to hold in memory, and has no unauthenticated mode but AES-CTR: CBC comes only with its HMAC, as JWE's `A128CBC-HS256` and its kin. RSA-OAEP, in `std::signatures` beside the RSA keys, has no SHA-1 form, so JWE's plain `RSA-OAEP` cannot be read. `std::key_exchange` has no X448, and reads and writes keys only as raw bytes, not PEM or DER.
- **Compression.** `std::compress` has gzip, zlib and raw deflate only: no zstd, brotli, snappy, lz4, bzip2 or xz, and no zip or tar archives. A gzip header's extra field is neither written nor read, and data after the last gzip member is refused as a header that is not valid. `gzip_members` reads members of whole `Bytes`; a `reader` reads a multi-member file as one stream, with no way to stop at a member's end.
- **CSV.** `std::csv` reads UTF-8 only, and reads a `\r\n` inside a quoted field as `\n`. A failure ends the reading. A syntax error's column is where the reader stopped: an unclosed quote is reported at the end of the input, not at the quote. There is no typed row (a struct read from a header), and `csv.rows` takes its header from the first record its first run reads, so a second run of the iterator takes the next record as the header.
- **XML.** `std::xml` reads UTF-8 only, and refuses a declaration of another encoding. It reads no DTD: a DOCTYPE is refused, or skipped with `allow_doctype`, and no entity it declares is defined, so default attribute values and entity text are not applied. No struct mapping, no XPath, no canonicalization or signatures, and no streaming writer: `xml.write` builds the text first. A syntax error's column is where the decoder stopped. Comments and instructions outside the root are not kept in the tree, and a redundant namespace declaration (one already in scope) is dropped when a tree is written.
- **Passwords, signatures and tokens.** `std::passwords` hashes a password's UTF-8 bytes as typed, with no Unicode normalization, and has no pepper. `std::signatures` has no Ed448, no encrypted PEM and no key from an X.509 certificate, and pairs each ECDSA curve with one hash (P-256 with SHA-256, P-384 with SHA-384, P-521 with SHA-512), as JWS does. `std::jwt` has no HS384 or HS512, no JWE, no JWKS fetching or key set chosen by `kid`, and no way to read a token's header before verifying it. Hashing a password and signing draw a salt or a nonce, and verifying a password costs what its stored hash's parameters say, so a typed literal's handler can do none of them.
- **Phrases and nouns.** Nouns built from data at run time. A noun declared in a source locale whose language has genders is refused. No quick fix adds a missing noun translation from its declaration, and none accepts every locale's stale entry at once. A phrase parameter whose type is an alias of `Int`, `Float`, `Decimal` or `String` must be written as that type. A stale entry rejected by `Catalog.load` shows the declaration's text in canonical MF2, not as written. `useGrouping=always` groups only where `auto` does, so 1234 in Spanish is `1234`, and an infinite Float is written `+,Inf`.
- **The Postgres driver.** `copy_from` (`COPY ... FROM STDIN`): it needs the driver's own connection, and a transaction's `Conn` reaches a program as the std interface, with no way back to it. Arrays of more than one dimension and composite values, which are refused. `postgres.scratch()` on Windows, which has no POSIX shell to stop its server. `sslmode=verify-ca` checks the server's host name as `verify-full` does, since std::tls checks the name whenever it checks a certificate; a URL naming several hosts; the `PG*` environment variables and `.pgpass`; SASLprep of a password. A task stopped while its statement runs cannot open the connection a cancel request goes on, so the next statement on any connection of the process sends it.
- **The SQLite driver.** `localtime` and `utc` fail with `local time unavailable` where the machine's zone has no IANA name (`DateTime.local_zone`). Its file layer has no shared memory, so WAL works only under `PRAGMA locking_mode = EXCLUSIVE`. Each read transaction crosses out of the engine five times (lock, which answers the size too, two existence checks, a read, unlock), and each statement is a call to the connection's actor. A commit syncs its files and the new journal's directory with `fsync`, as SQLite does. In a `--web` build the engine runs on the browser's own, and `wasip1/wasm` has no std::wasm to run it.
- **sqlkit on Postgres.** A query's parameters bind through `ToSql` and are not checked against the type Postgres infers for them, so a mismatch is Postgres's error when the query runs. A type sqlkit has no family for (`interval`, `inet`, a composite) reads as text. A query whose generic plan cannot be read (`EXPLAIN EXECUTE` refuses it) has every table column nullable, with no note saying why.
- **Images.** `lib/image` does not read EXIF orientation, so a photo a phone stored rotated decodes rotated. It encodes no WebP (its engine has no WebP encoder) and reads no GIF. It holds pixels at 8 bits a channel, so a 16-bit PNG loses its low bits, and its encoders write pixels only, with no metadata or color profile. A `wasip1/wasm` build of a program that uses it is refused, since that target has no std::wasm.
- **Unchanged tests.** `nomi test` skips a test with no effects whose code matches its last pass, but it still reads each test file's kept program and walks every case to decide, so a run where nothing changed costs that much. A typed literal's value is cached under a name that holds its line and column, so a test that reaches a literal moved by an edit above it runs again though its code did not change. A standard library module's tests always run every test.
- **Embedded files.** The language server rechecks an `embed` when its declaring file changes, not when a file it embeds is added, removed or edited, and `nomi run --watch` and `nomi test --watch` do not watch embedded files. A pattern has no `**` (a directory's name embeds its tree), so "every `.css` file under `static`" cannot be named alone. The bytes are stored as written, uncompressed. `http.file_server_embedded` sends no `Last-Modified` and lists no directory, and compresses nothing itself: it sends a `.br` or `.gz` sibling a build tool wrote, and a file with none goes uncompressed unless the handler is wrapped in `http.compress`.
- **Migrations (`lib/sql/migrate`).** On SQLite a second process that migrates at the same time waits only the driver's 5-second busy timeout for the first. No down migrations, by design.
- **HTML templates.** A slot cannot stand for a whole attribute list (`<input ${attributes}>`), and `<script type="application/json">` takes no slot; pass data to a script in a `data-` attribute. Attribute names are not checked. `Html` is written by that name: a type alias of it is an ordinary prefix. Markdown is in `lib/markdown`; std renders none. The language server does not complete element or attribute names inside a literal.
- **Generated code.** `nomi check` and the language server do not check a generated file's header digest; only the generated test catches a stale file.
- **Packages.** A rule that keeps a version of a package out of the build (an `exclude`). `nomi update` moves only the dependencies a project names; a package reached only through them moves as they ask. `nomi fetch` does not notice that a file in the package cache was changed, since it holds only the cache's list of sums to `nomi.lock`. A value where `nomi.toml` takes a table of free keys (`dependencies = "x"`) is read as an empty table, with no error. `nomi outdated` lists the compiler's own repository, whose libraries a release keeps at its version. An import of a missing file of the package itself (`app::missing`) is told to `nomi add` a dependency.

## Type checker

- [ ] The compile-time `once` cycle check (spec §6 *`once` Bindings*) does not follow a call through a function value, an interface value or a type parameter, an operator's implementation or a default argument; a cycle closed through one traps at run time. It follows every branch, so a read on a branch initialization never takes still counts.
- [ ] The release rules (spec §9 *Releasing resources*) do not cover `fs.make_temp_dir`, whose directory is a `String`, nor a `Reader` or `Writer` that a program's own function returns outside a `Result` (`fn log() -> Reader` whose body is `must fs.open(path)`), which a caller is not held to release.
- [ ] Unused file-private declarations are not reported.
- [ ] A discarded call (`_ = f(x)`) is not diagnosed. Deciding that it is dead needs effect tracking, and purity is not enough: Nomi traps, so `_ = must Vector.get(v, i)` can fail on an index past the end and is observable.
- [ ] An `impl` for `List<String>` is taken for a `List<Display>` too, and the call stops with a machine error when it reads an element as a `String`.
- [ ] A file may import a name that another file only imports, without a `pub import` there.
- [ ] `.True(value)` and `.False(value)` are accepted as patterns of a `Bool`, which hold nothing.
- [ ] A repeated key of a map literal is not reported when the keys are a `Byte` or a subtype.
- [ ] Some mistakes get a second error that only follows from the first: a field whose type lacks `FromJson` in a `derive FromJson`, an impl function whose return type is unknown, an unknown name in a subtype's `where`, and an `impl` for a std type that is not imported.
- [ ] Some errors stand at the wrong place. A few where the file ends too soon (`struct` alone) name no line, one about a `fn main` in a file that is no entry point names the entry file, and one after a slot that holds a string, as in `Html"<p>${"x"}</b>"`, is two columns early. A character outside ASCII that no token starts with is shown as its first byte (`é` as `Ã`).
- [ ] Some help is wrong: an import of a name that a module lacks may suggest one that the module lacks too, and `-` on two Lists or Maps suggests an `impl` that only std can write.

## Language server

`nomi lsp` provides:

- Diagnostics with spans, hints and related locations, published 50 ms after the last edit; `dbg` and `todo` as warnings.
- Code the compiler cannot lower yet, reported in the background as `nomi check` reports it.
- Hover on a typed literal without slots shows its value, evaluated.
- `embed`: hover on the name and on each pattern says what it matched, go to definition on a pattern opens the file or folder, and a bad pattern is a diagnostic at it.
- Hover: signature, doc and up to five `//!` examples; on literal and pattern punctuation, both characters of `|>`, `try` and `must`, and a lambda's `fn` and `->`.
- Completion by position: keyword snippets, members, import paths, typed parameter names, constructors and fields that fit the expected type, missing struct fields and `case` arms, missing impl functions, named arguments, derivable interfaces, pipe stages, typed-literal bodies, and auto-import.
- Signature help and inlay hints (parameter names, binding types, pipe stage types), each hint kind with an `inlayHints.*` setting.
- Go to definition, go to type definition, references, rename with prepare rename, document highlight, document symbols and the editor folder's symbols, document links on imports, and call hierarchy.
- Code lenses to run and debug each test, group, attached test and `fn main`.
- Quick fixes: imports, `source.fixAll`, implement missing functions, add missing fields or arms, generate function, call a bare pipe stage, insert `then`, and fixes the parser attaches to its errors.
- Refactors: convert to and from a pipe, between `case` and `if`/`else`, pattern match on a value, and extract and inline variable.
- Formatting.
- Renaming or moving a `.nomi` file or folder updates every import of it.
- Phrase catalogs: diagnostics in catalog files, hover per locale, completion of keys, and quick fixes for missing or stale translations, plural, enum and gender arms.
- An index of the editor folder's closed files, and background diagnostics for them.
- Inline values while debugging.

Not yet implemented:

- [ ] A typed literal without slots whose value's Debug rendering the engine refuses (a host handle) shows no value on hover. A buffer that does not load, or whose project declares `host fn`s of its own, gets no literal value on hover.
- [ ] Completion inside a statement that does not parse yet solves a generic call's type parameters from its arguments' types alone. A lambda argument or explicit type arguments (`f<Int>(xs)`) leave the result unknown, so `.` after such a call offers nothing.
- [ ] Sibling files read from disk parse with error recovery but not the editor's resilient parse, so a syntax error inside one of their functions drops that whole function from an open file's project analysis.
- [ ] Call hierarchy does not trace an interface-qualified call (`Display.to_string(x)`) to the implementation it dispatches to, and a stdlib function has no outgoing calls.
- [ ] The fill quick fix is not offered for an `else` binding's non-exhaustive arms.
- [ ] The outline shows a parameter that is taken apart as `__destr_6_8`, and the result of a phrase as `phrase$.Phrase`.
- [ ] Completion writes a module below another in std with a slash (`http/testing`), which is no path in Nomi, and the link on such an import opens the wrong file (`std/testing.nomi` for `std::http::testing`).
- [ ] "Pattern match on" a `Bool` writes `.False(value)` and `.True(value)`.
- [ ] Completion of a catalog's plural keys names no number above 1,000, so French `many` says `fractions`.

## Debugger

`nomi dap` runs a program or a file's tests in process and provides:

- Launch `mode: "run"` (`main` of a file, or of a project with one entry point) and `mode: "test"` (a file's tests, or one by `line`).
- Line breakpoints, conditions, hit counts and logpoints; function breakpoints by the name the call stack shows.
- Step over, in and out at statement granularity; step into target; pause; `stopOnEntry`; just my code.
- Step back and reverse continue, by replaying the program from its start.
- Restart frame.
- Exception stops for traps, failed assertions and an `Err` from `main` (on by default), and a failed task reaching its `Task.await` (off by default).
- A thread per task, named by its spawn site.
- Evaluation in watches, hovers and the debug console; an expression with an effect needs `// allow effects`.
- Locals as a lazy tree, a Pipeline scope with each stage's value, and a scope for each enclosing `io.capture` or `io.replay`.
- Go to a variable's binding.
- Program input and output in the editor's terminal, and a test's own output in the console as it runs.

Editor support:

- **VS Code:** the `nomi` debug type, launch snippets, F5 on the active file, Debug lenses, inline values, step back and reverse continue, function breakpoints and Step Into Target. It offers no command that opens a variable's binding.
- **Neovim:** an nvim-dap adapter, Debug lenses, `:NomiDebug` (with `back`, `reverse`, `target` and `break <function>`), go to binding through nvim-dap's tag jump, and neotest's `dap` strategy.
- **Zed:** the `Nomi` debug adapter and a debug entry for each `nomi run` and `nomi test` task, with step back. Zed has no reverse continue and sends no step-into-target, function-breakpoint or `locations` request.
- **Helix:** a debugger block with run and test templates; no step back, step into target, function breakpoints or go to binding.

Not yet implemented:

- Step back in a program that starts a task (an actor and a stream start one), or uses `concurrent` or a `ConcurrentScope`: it turns off at the first one, saying why. A replay cannot reproduce how tasks interleave.
- A step back's replay runs to its target without stopping; pause does not interrupt it.
- An expression evaluated with `// allow effects` runs outside the recording: what it reads or writes is not replayed.
- A type the frame cannot name that no program file, or two, declare `pub` (a private type of another file) does not compile in an expression.
- A test launch names one file; a directory of test files is not supported.
- Attaching to a running process or a `nomi build` executable.
- The Helix debugger block is checked as TOML but has not been run in Helix; the Zed adapter is built and unit tested but has not been run in Zed.
- A launch whose `cwd` and `program` are both relative looks for the program below `cwd` twice.

## Formatter

- `nomi fmt` has no configuration: 100 display columns (a wide character counts two), 4-space indent.
- It is idempotent and does not change what a program means; tests hold it to both over every tracked file.
  - [ ] These break it: a name in parentheses bound with an `else` below a pipe (the `else` no longer parses), a comment that ends the `begin` block of a `case` arm (it moves to the next arm), a comment in a group's `boot case` (each format writes it once more), and redundant parentheses that push a line past the width (a second format joins it).
- `-w` writes, `-l` lists changed files, and with no path it reads stdin.
- [ ] Imports inside a function of a type's body, an `impl` or a `once` are not gathered or sorted, as those of a file-level function are.
- [ ] `-d` prints each changed file's formatted text under a `--- path` line; it is not a unified diff.

## Builds and targets

- `nomi build` writes a native executable, cross-compiled with `--target <os>/<arch>`. It refuses a program with a `todo` or a `dbg`.
- `--target wasip1/wasm` writes a WebAssembly module, and refuses a program that starts a process (`--allow-unsupported processes` builds it, and the start returns `Unsupported`).
  - [ ] `--target js/wasm` is not offered: a page runs what `--web` writes, and Node a `wasip1/wasm` module.
- A wasip1 program with an `export fn` builds as a WASI reactor, with `nomi-wasi.js` beside it to call its exports from browsers and Node.
- A program that uses std::wasm builds for every target but `wasip1/wasm`, which refuses it. A `--web` build runs modules on the browser's own engine, where a trap after a module asked its memory to grow past its limit is the trap it is, not `MemoryLimit`, and an import's function must not wait for anything that needs JavaScript's event loop.
- `--web` writes a folder a static host serves, with typed `call`s for exported functions; `nomi run --web` serves it on localhost and reloads on each change.
  - [ ] `nomi run --web` answers no range requests.
  - [ ] No WebAssembly build runs a program that uses `std::compiler`.
- [ ] Built programs for Linux and Windows are not exercised: no test runs one that was built for another platform.
- [ ] `nomi-vm` reads no `.nomic` from standard input.
- [ ] The engine is slower on compute-heavy programs than planned ([`benchmarks/RESULTS.md`](../benchmarks/RESULTS.md)).
- [ ] The generators of the Unicode, time zone and language-name tables are not in the tree, so those tables cannot be written again from newer data.
- A program that draws through std::canvas (its `show`, `run` and `animate`, and the `play` package's `game`) builds only with `--web`, and draws on the page's canvas there; `nomi run` serves it to a browser. A tour block that draws gets a picture above its output, which runs it on Run.
  - [ ] A browser without `OffscreenCanvas` (Safari before 16.4) cannot show it: a `--web` page says so and the program stops at its first frame, and a tour block that draws runs only its tests.
  - [ ] A tour block that draws is one file with no `tool:` word: a block of several files gets no picture.
  - [ ] The tour stops a program that draws no frame for two seconds as one whose step never ends, so one that waits that long between frames (a `time.sleep`) is stopped too.
- Every build carries the files the program's `embed` declarations name, in its image.
- `--no-vm` writes a `.nomic` compiled program. `nomi build-vm` (`--compiler`, `--reactor`) writes a runner for `.nomic` files.
- A file starting with `#!` runs as a script, with or without the `.nomi` extension.
- Releases ship archives for five platforms (macOS and Linux, each on arm64 and amd64, and Windows on amd64), archives of the engines alone for each and for `wasip1/wasm`, and a checksum manifest ([install.md](install.md)).
- `nomi upgrade` replaces `nomi` and the engines beside it, on Windows too, where the file of a `nomi` that still runs stays as `nomi.exe.old` until the next upgrade.

## Embedding

- [ ] A `host fn` in a type's body or an `impl` block of a program's own file has no key and is not lowered: a call to it is reported as not supported yet.
- [ ] Runtime-typed dispatch (`import_impls`) for values whose impls the checker cannot record.
- [ ] `host type` field access and Nomi-side construction.
- [ ] A `host type` with the name of one of std's own (`Handle`, `List`) is refused, as a duplicate or an orphan `impl` of `Debug`.
- A Rust program loads and calls a Nomi program through the crate `nomi-embed`, which compiles source or takes a `.nomic` file, and a program in another language through the wasip1 reactor.
  - [ ] `nomi-embed` passes values as the text of JSON only.
  - [ ] `nomi-embed` builds for iOS (`aarch64-apple-ios`), without its features and with `compiler` and `net`. No CI job builds it there, and it was never linked into an app or run on a device. So no HTTPS request has been made there, where iOS is to say whether it trusts a server.
- [ ] A host that answers a program's `host fn`s receives JSON values only: it cannot call back a Nomi function value or hold an opaque `host type` or a stream. Such a `host fn` is answered by nothing, and the load refuses the program.
- [ ] `nomi check`, `nomi run` and `nomi test` refuse a program that declares a `host fn` of its own, which only a program that embeds it answers; `nomi build --no-vm` and a reactor build admit one.
- [ ] The reactor loads compiled programs (`.nomic`) only; it cannot compile source text.

## Platforms

- [x] macOS and Linux: built, tested in CI on Linux (`.github/workflows/test.yml`) and day to day on macOS.
- [ ] Windows (amd64): a release has a build for it, `scripts/install.ps1` installs it, and the `windows` job of `.github/workflows/test.yml` runs the tests of every crate there. What is missing:
  - The tests that need what this list says is missing are left out there, and no test runs `scripts/install.ps1` or a whole release there.
  - `nomi editor install helix` has `hx` build every grammar that it knows, and not Nomi's alone.
  - `fs.lock` takes no lock on a part of a file, which the package `sql/sqlite` needs for a database on the disk, and `fs.disk_usage` is `Unsupported`.
  - No test stops a program from the console there: to send Ctrl-Break to another process needs `GenerateConsoleCtrlEvent`.
  - A kill reaches the program alone and not those that it started, since Windows sends no signal to a process group.
  - The engine reads no key at a time from a console and does not know its size, and answers no `system.memory`. A program that reaches one stops as not supported yet.
  - `std::net` looks up a host's addresses and a service's port there, and no other DNS record.
  - The editor extensions, the grammar and the site are not checked there.
