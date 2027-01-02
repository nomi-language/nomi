# Architecture

This file holds each subsystem with the crates it is in, what is in the
repository beside the compiler, the third-party crates and the caches;
`AGENTS.md` points here and keeps the pipeline and one line per crate.

A crate's doc, at the top of its `src/lib.rs`, holds its design. This file says
which crate to read.

## From source to image

[`nomi-compile`](../../crates/nomi-compile/src/lib.rs) takes a program's files
to an image: it loads and parses them beside std, has them checked, lowers what
the program reaches, and refuses it or hands the image on. Every command goes
through it.

- **Syntax.** [`nomi-syntax`](../../crates/nomi-syntax/src/lib.rs) holds the
  lexer, the tokens, the tree and the parser. The tree's types are declared in
  `crates/nomi-syntax/src/ast.rs`, and the walk over them is made from those
  declarations. The parser reads a broken text too, for an editor.
- **The checker.** [`nomi-check`](../../crates/nomi-check/src/lib.rs) says what
  each name means, what each type is and what a program does wrong, and records
  for the builder what each call, conversion and operator resolved to. Imports
  may be cyclic. Nomi has no macros; a library that generates code ships a
  `nomi tool`.
- **The builder.** [`nomi-build`](../../crates/nomi-build/src/lib.rs) lowers a
  checked program to the IR. It asks the checker's side through the trait
  `nomi_build::input::Checker`, which `crates/nomi-compile/src/world.rs`
  answers. It lowers what a program reaches, one function at a time. What it
  cannot lower is a gap with a reason.
- **The image.** [`nomi-image`](../../crates/nomi-image/src/lib.rs) is what the
  builder makes and the engine runs, as data and as bytes. It holds graphs of
  instructions and no machine code.
- **Projects.** [`nomi-project`](../../crates/nomi-project/src/lib.rs) finds the
  package a file is in, reads `nomi.toml`, `nomi-workspace.toml` and `nomi.lock`,
  and answers the file that each import names. A load fetches nothing. `nomi
  add` and its like are its module `packages`, which fetches each repository's
  tag from its host, or through git, into the package cache.
- **Effects.** [`nomi-effects`](../../crates/nomi-effects/src/lib.rs) walks an
  image for what the program can do and holds it to the lists of `nomi.toml`, in
  `run`, `test`, `check` and `build` alike.
- **Formatting.** [`nomi-format`](../../crates/nomi-format/src/lib.rs) lays out
  a tree of `nomi-syntax`, and checks nothing.

## Running

- **The engine.** [`nomi-vm`](../../crates/nomi-vm/src/lib.rs) interprets an
  image. It holds the machine, the scheduler of tasks and actors, the tests'
  runner, the debugger and the profiler. Its binary `nomi-engine` runs an image,
  and has no compiler. `nomi-engine-compiler`, a binary of `nomi-compile`, is the
  engine with the compiler in it, for a program that uses `std::compiler`.
- **Embedding.** [`nomi-embed`](../../crates/nomi-embed/src/lib.rs) loads a
  program for a Rust program, which calls what it exports with JSON and answers
  its `host fn`s. [`nomi-reactor`](../../crates/nomi-reactor/src/lib.rs) gives
  that to the host of a WASI module.
- **Values.** [`nomi-rt`](../../crates/nomi-rt/src/lib.rs) says what a value is,
  with the one definition each of equality, ordering, hashing and rendering.
  [`nomi-num`](../../crates/nomi-num/src/lib.rs) has the rules about numbers and
  [`nomi-text`](../../crates/nomi-text/src/lib.rs) those about text.
- **Host functions.** What std cannot say in Nomi is a `host fn`, and
  [`nomi-host`](../../crates/nomi-host/src/lib.rs) answers it: files, programs,
  sockets, TLS, HTTP, terminals, dates and more. [stdlib.md](stdlib.md) has how to
  add one. It stands on crates of their own for
  [regular expressions](../../crates/nomi-regex/src/lib.rs),
  [locales](../../crates/nomi-locale/src/lib.rs),
  [time zones](../../crates/nomi-zones/src/lib.rs),
  [phrases](../../crates/nomi-phrase/src/lib.rs),
  [cryptography and compression](../../crates/nomi-crypto/src/lib.rs) and
  [WebAssembly modules](../../crates/nomi-wasm/src/lib.rs).
- **Waiting.** A task that waits for a socket, a program, a timer or another task
  is parked, and no thread is held for it.
  The doc of [`nomi-vm`](../../crates/nomi-vm/src/lib.rs), "What a parked task
  costs", has the design and what it measures.
- **Locale data.** [`nomi-cldr`](../../crates/nomi-cldr/src/lib.rs) writes
  `crates/nomi-locale/data` from a release of CLDR. A built program carries
  what it reads of that, for the locales its `nomi.toml` lists.

## The command

[`nomi-cli`](../../crates/nomi-cli/src/main.rs) is the binary `nomi`. Its
`main.rs` has the one table of commands. Those that load a program are in
`nomi_compile::command`, the package commands in `nomi_project::packages`, and
the servers in their own crates.

- `nomi run` and the REPL run a program on the engine that is linked into the
  command. The REPL's session is `nomi_compile::repl`, and its line editor is in
  `crates/nomi-cli/src/repl`.
- `nomi test` prints with [`nomi-report`](../../crates/nomi-report/src/lib.rs).
  It keeps the passes of each test file and leaves out a test that would pass
  again.
- `nomi build` cuts the image down to the functions that `main` reaches
  (`crates/nomi-image/src/prune.rs`) and attaches it to the engine's binary for
  the target, which `crates/nomi-compile/src/command/engine.rs` finds: beside
  `nomi`, or in the archives of the release that `nomi` is of. `--web` and
  `--target wasip1/wasm` put it into one of the engine's WebAssembly modules,
  [`nomi-page`](../../crates/nomi-page/src/lib.rs), `nomi-vm`'s own, or
  [`nomi-reactor`](../../crates/nomi-reactor/src/lib.rs) for a program with an
  `export fn`.
- `nomi editor install` writes each editor's files, which
  `crates/nomi-cli/build.rs` puts in the binary from `editors/` and
  `tree-sitter-nomi/`.

## Editors, the debugger and agents

[`nomi-query`](../../crates/nomi-query/src/lib.rs) answers what is at a place
in a checked program. [`nomi-hover`](../../crates/nomi-hover/src/lib.rs) and
[`nomi-complete`](../../crates/nomi-complete/src/lib.rs) write what an editor
shows there. None of them knows a protocol, and these use them:

- [`nomi-lsp`](../../crates/nomi-lsp/src/lib.rs), the language server. An edit
  is checked in its own file first and then in its program. The lowered program
  adds what a run would refuse.
- [`nomi-mcp`](../../crates/nomi-mcp/src/lib.rs), the same for a coding agent.
- [`nomi-web`](../../crates/nomi-web/src/lib.rs), the site's editors.
- `std::compiler`, for a program (`crates/nomi-compile/src/compiler.rs`).

[`nomi-dap`](../../crates/nomi-dap/src/lib.rs) is the debug adapter. It
compiles the program and runs it in its own process under the debugger of
`nomi-vm`.

## The site

`tour/` is an Astro Starlight site.
[`nomi-docgen`](../../crates/nomi-docgen/src/lib.rs) writes its generated
pages. [`nomi-web`](../../crates/nomi-web/src/lib.rs) is the compiler and the
engine as one WebAssembly module, which its pages run. [tour.md](tour.md) has
the rest.

## Beside the compiler

- **`std/`** is the standard library. A module that helps test another is nested
  in that module's directory: `std/fs/testing.nomi` is `std::fs::testing`.
- **`lib/`** holds first-party packages outside std, each a directory with its own
  `nomi.toml`, all of them members of one workspace (`lib/nomi-workspace.toml`, so
  `nomi check`, `nomi test` and `nomi fmt -l` in `lib/` cover every one). They are
  versioned with the compiler by the repository's one release tag, and each names
  its neighbors by `dir`.
  - `lib/sql/sqlite`: the SQLite driver. SQLite is compiled to WebAssembly in the
    package and run by std::wasm, with its file layer in Nomi over std::fs.
    `sqlite::jobs` is std/jobs's queue in a SQLite database.
  - `lib/sql/postgres`: the Postgres driver, in Nomi over std::net and std::tls.
    `postgres::jobs` is std/jobs's queue in a Postgres table.
  - `lib/sql/migrate`: migrations. `lib/sql/sqlkit`: checked SQL.
    `lib/sql/examples/shop`: an example of both.
  - `lib/markdown`: Markdown to std/html's `Html`, in Nomi.
  - `lib/play`: the book's companion library for animations and small games, over
    std::picture and std::canvas.
  - `lib/image`: decoding, resizing and encoding JPEG, PNG and WebP. C codecs are
    compiled to WebAssembly in the package and run by std::wasm.
  - `lib/jobs/examples/notify`, and `lib/jobs/examples/sqlite_worker`, whose tests
    run a worker over `sqlite::jobs`.
  - `lib/storage/s3`: std/storage's backend for S3-protocol servers, and
    `lib/storage/minio`: its tests against a MinIO server.
- **`tree-sitter-nomi/`** is the grammar that editors parse with. The generated
  `src/` and `tree-sitter-nomi.wasm` are committed. `scripts/publish-grammar.sh`
  publishes it read-only to github.com/nomi-language/tree-sitter-nomi.
- **`editors/`**
  - `editors/zed/`: the Zed extension, with highlighting, the LSP launch, the
    `nomi dap` debug adapter and a locator for the run and test tasks (`cargo test
    --manifest-path editors/zed/Cargo.toml` tests the locator).
  - `editors/helix/`: Helix's language config and runtime queries.
  - `editors/nvim/`: the plugin for Neovim 0.11 and later, with filetype, LSP
    config, generated queries, a test runner, and adapters for neotest and nvim-dap.
  - `editors/vscode/`: the VS Code extension (TypeScript), with a TextMate grammar
    derived from the bat syntax.
  - `editors/bat/`: the syntax definition of `bat` and syntect.
- **`packaging/`** has `packaging/homebrew/nomi.rb`, the template of the formula
  that `scripts/homebrew-formula.sh` renders for the tap repository
  `nomi-language/homebrew-nomi`.
- **`scripts/`** has the build of the site's module, a release and its tags, the
  install scripts that `curl` pipes to `sh` and PowerShell's `irm` to `iex`
  (`scripts/install.sh` and `scripts/install.ps1`, which the site's build copies to
  its root), the full check, the records' refresh, the publish to `main` and that of
  the grammar, the tree-sitter wrapper, the git hooks and the editors' sync scripts.

## Third-party crates

A new dependency needs a reason that the standard library or a crate already
here does not cover.

- `regex` matches regular expressions, below a parser of our own.
- `num-bigint` holds an Int past 64 bits.
- `tokio` says when a socket is ready, `socket2` makes a socket and sets its
  options, and `h2` speaks HTTP/2.
- `rustls`, with `ring`'s ciphers, speaks TLS. What a machine trusts comes from
  `security-framework` on macOS and iOS, and `rustls-native-certs` elsewhere.
- `idna` writes a host outside ASCII in Punycode, with the `icu` crates' tables.
- A build that is to reach no network turns off the feature `net`, which the
  crates of the three points above are for. `nomi-host` and each crate between it and
  `nomi-embed` has it on by default.
- `wasmtime`, which compiles with Cranelift, runs the modules of `std::wasm`. Its
  cache keeps their machine code on the disk, compressed by `zstd`, which is C
  code. A build for a system that lets no program make machine code turns off
  the feature `wasmtime`, which `nomi-wasm` and each crate between it and
  `nomi-embed` has on by default.
- `getrandom` has the system's random bytes, and `signal-hook` hears signals.
  On Windows `tokio` hears the console's events, and says when a program that was
  started ends. There `winapi-util` sets a console's modes and reads its size,
  and `crossterm_winapi` reads the keys that are typed at it.
- On a Unix system, `rustix` and `nix` have what the standard library has no call
  for (the machine's name, a terminal's modes, a file's times, users and groups,
  network interfaces, the lock on a part of a file), and `listenfd` takes the
  sockets that a service manager opened.
- On Windows, `winapi-util` and `winsafe` have what the standard library has no
  call for (the machine's name, the number of a file, how full a disk is, the
  user, the memory of the process), and `file-guard` the lock on a part of a file.
- `tree-sitter` parses with the grammar, and `cc` compiles it, in the tests of
  `nomi-repo` alone.

The crates have two lines of `unsafe` code, each a call on macOS that no crate
has: the lock on a part of a file (`crates/nomi-host/src/files/ofd.rs`) and the
memory of the process (`crates/nomi-host/src/system/task.rs`). The tests of
`nomi-repo` have one more, the call to the grammar's compiled parser
(`crates/nomi-repo/tests/repo/grammar/language.rs`).

Few of these are built for WebAssembly. After a change to a dependency, build the
engine for a WASI host too:

```sh
cargo build --release --target wasm32-wasip1 -p nomi-vm
```

## Caches

[`nomi-cache`](../../crates/nomi-cache/src/lib.rs) says where the caches are,
what is in one and when an entry goes.

- The artifact cache keeps what a command need not do again: a program that `nomi
  check` passed, the passes of a test file, and the machine code of WebAssembly
  modules. `NOMI_ARTIFACT_CACHE` names its directory, and `off` keeps nothing.
  `NOMI_DEBUG_ARTIFACT_CACHE=1` says why a command read or kept nothing.
- The package cache has the packages that were fetched (`NOMI_PACKAGE_CACHE`).
- The runner cache has the engines that were downloaded from a release
  (`NOMI_RUNNER_CACHE_ROOT`).
- The std cache has the copy of std that an editor opens (`NOMI_STD_CACHE_ROOT`,
  [stdlib.md](stdlib.md)).

A test that starts `nomi` gives it directories of its own for these, and never
reads or writes the user's.
