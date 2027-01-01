# Nomi: guide for contributors and coding agents

Nomi is a fully immutable, functional-first, statically typed language. Its
compiler, engine, language server and tools are the Rust workspace under
`rust/`. This file is the working guide to the repository: how to build and
test, and the conventions changes are held to. The detail for particular kinds
of work is in the guides under `docs/contributing/` (see "Read before you work
on"). Human contributors should also read [`CONTRIBUTING.md`](CONTRIBUTING.md).

The canonical references:

| Document | What it owns |
|---|---|
| [`docs/spec.md`](docs/spec.md) | The spec: what the language does. A feature there without a `Status: not yet implemented` callout works. |
| [`docs/style.md`](docs/style.md) | How to write Nomi well (idiom, not semantics). |
| [`docs/cheatsheet.md`](docs/cheatsheet.md) | The rules most often written wrong, with checked examples: the short form for a reader or a model. |
| [`docs/tooling.md`](docs/tooling.md) | The `nomi` command and its flags, `nomi.toml`, packages and dependencies, the test runner, `nomi fmt`'s layout, builds, environment variables, editors and the debugger. |
| Crate docs | How the implementation is built and why. The doc comment of a crate, at the top of its `src/lib.rs`, holds its design, the invariants it shares with other crates, and pointers to the tests that hold it. Read it before working in a crate. |
| [`docs/feature-status.md`](docs/feature-status.md) | What is not built yet: aspirational spec sections, gaps in shipped features, tooling capabilities, known defects. |
| [`docs/roadmap.md`](docs/roadmap.md) | Open big-ticket work and its order. Done items leave it. |
| [`docs/install.md`](docs/install.md) | Installing from a release or from source; published as the Tooling section's first page. |
| [`docs/releasing.md`](docs/releasing.md) | The maintainer's checklist for cutting a release. |
| [`docs/contributing/`](docs/contributing/) | Guides for particular kinds of work: see "Read before you work on". |

## Pre-release: no compatibility

Nomi is unreleased and nobody depends on it yet. A change needs no deprecation
path, migration note or compatibility shim. If the current design is wrong,
change it. Living docs (the spec, the tour, feature-status, this file) and code
comments describe current reality only: never "formerly X" or "renamed from Y".
History belongs in git.

## Read before you work on

- A change that crosses crates, or a question of where something lives:
  [`docs/contributing/architecture.md`](docs/contributing/architecture.md)
  (each subsystem and the crates it is in, and the third-party crates).
- A test harness, a fuzz target, a golden file, CI or Windows:
  [`docs/contributing/harnesses.md`](docs/contributing/harnesses.md).
- A tour page, a runnable block, a std doc comment's example, a fence, or
  the generated spec, style, tooling and examples pages:
  [`docs/contributing/tour.md`](docs/contributing/tour.md).
- The tree-sitter grammar, a highlight query or an editor extension:
  [`docs/contributing/grammar.md`](docs/contributing/grammar.md).
- A `host fn`, a std module, or how std gets into the binaries:
  [`docs/contributing/stdlib.md`](docs/contributing/stdlib.md).

## Repository layout

| Path | What it is |
|---|---|
| `rust/` | The Cargo workspace of the crates below. |
| `std/` | The standard library's `.nomi` sources, which the binaries carry. |
| `lib/` | First-party Nomi packages outside std, one workspace. |
| `docs/` | The spec, style guide, cheat sheet, tooling reference, status, roadmap, install guide, contributor guides. |
| `tour/` | The site at nomi-lang.org: the tour and the generated reference. |
| `tests/` | The test corpus. |
| `testdata/expectations/` | Golden files. |
| `benchmarks/` | Engine benchmark programs. |
| `packaging/` | Package manager files. |
| `tree-sitter-nomi/` | The tree-sitter grammar, source of truth for editor parsing. |
| `editors/` | Zed, Helix, Neovim, VS Code and bat support. |
| `scripts/` | Builds, release, install scripts, full check, publish, hooks. |

The crates of `rust/`:

| Crate | What it is |
|---|---|
| `nomi-syntax` | The lexer, the tokens, the tree and the parser. |
| `nomi-format` | `nomi fmt`: one layout for every source text. |
| `nomi-check` | The checker: what each name means, what each type is, and what a program does wrong. |
| `nomi-build` | The IR builder: a checked program lowered to an image. |
| `nomi-image` | The IR image: a compiled program as data, with its decoder and encoder. |
| `nomi-compile` | From a program's sources to its image. It carries std, and has the commands that load a program, the REPL's session and the binary `nomi-engine-compiler`. |
| `nomi-vm` | The interpreter, the scheduler, the debugger and the profiler, and the binary `nomi-engine`. |
| `nomi-rt` | Run-time values, with the one definition each of equality, ordering and rendering. |
| `nomi-host` | The host functions of std. |
| `nomi-num` | Int, Decimal and Float: their arithmetic and their text. |
| `nomi-text` | Grapheme clusters, codepoints, normal forms, string literals, the line diff, the string hash. |
| `nomi-regex` | Regular expressions. |
| `nomi-locale` | What a locale writes, reads and orders, and the locale data. |
| `nomi-cldr` | Writes that data from a release of CLDR. |
| `nomi-zones` | The time zone database, and `DateTime` over it. |
| `nomi-phrase` | Phrases, nouns and their catalogs of translations. |
| `nomi-crypto` | Cryptography, compression and certificates. |
| `nomi-wasm` | The WebAssembly modules of `std::wasm`. |
| `nomi-report` | The text that `nomi test` prints. |
| `nomi-effects` | What effects a program can have, and whether `nomi.toml` allows them. |
| `nomi-project` | Packages: `nomi.toml`, workspaces, the lock file, and the commands that change them. |
| `nomi-cache` | What every cache of `nomi` has in common, and the artifact cache. |
| `nomi-query` | What an editor asks of a checked program. |
| `nomi-hover` | The text of a hover, and the signature of a call. |
| `nomi-complete` | What can stand at a place in a text. |
| `nomi-lsp` | The language server, `nomi lsp`. |
| `nomi-dap` | The debug adapter, `nomi dap`. |
| `nomi-mcp` | The server for coding agents, `nomi mcp`. |
| `nomi-cli` | The `nomi` command. |
| `nomi-docgen` | Writes the site's generated pages. |
| `nomi-page` | A program on a page, and the engine as the module that `nomi build --web` writes. |
| `nomi-embed` | Loads a program in a Rust program, which calls what it exports. |
| `nomi-reactor` | `nomi-embed` as a WASI reactor, for a host in any language. |
| `nomi-web` | The compiler and the engine as the module that the site's pages run. |
| `nomi-repo` | Tests that hold the repository's documents, scripts and queries to what it is. |

## Architecture in brief

Every way of running Nomi uses the same pipeline:

```text
source → nomi-syntax (parse) → nomi-check (names, types, errors)
       → nomi-build (lower) → IR image → nomi-vm (run) over nomi-rt values
```

`nomi-compile` drives it. `nomi run`, `nomi test`, the REPL, the site's pages
and the executables that `nomi build` writes all run an image on `nomi-vm`.
There is no other backend. `nomi fmt` runs nothing. `nomi check` lowers the
program as `nomi run` does and reports each body that cannot be lowered as an
error at its source, and the language server does the same in the background.
An executable that `nomi build` writes is the binary `nomi-engine` with the
program's image after it.

Read a crate's doc before working in it. Each subsystem is in
[architecture](docs/contributing/architecture.md).

## Build

From the repository root:

```sh
make build-cli                                                       # nomi and its engines, as ./nomi and on PATH
make build                                                           # build-cli, the site's module, the grammar and the editors' files
cargo build --release --manifest-path rust/Cargo.toml -p nomi-cli    # the command alone, as rust/target/release/nomi-rs
```

`make build-cli` installs in `~/.cargo/bin`, or in the directory that `BIN_DIR`
names. With the target `wasm32-wasip1` it builds the engine's three WebAssembly
modules too, which `nomi build --web` and `--target wasip1/wasm` write. `make
build` needs that target, `wasm32-wasip2` for the Zed extension, and Node 22 or
later.

`nomi` on PATH is what editors launch as `nomi lsp` and `nomi dap`.

The binaries carry std (`rust/nomi-compile/build.rs`), so after editing `std/`
rebuild `nomi`, and restart the running language server (reinstalling the Zed
dev extension restarts it). [stdlib](docs/contributing/stdlib.md) has the rest.

A release build is linked with whole-program optimization, which takes minutes.
`CARGO_PROFILE_RELEASE_LTO=off` before a cargo command leaves it out, and is
what a test run wants.

## Test

```sh
make test          # nomi test std, nomi test tests, then the workspace's tests
make test-tour     # the site: its blocks, its module, its grammar and its scripts
make check-full    # the full check before publishing to main
make fuzz          # the fuzz targets, after a push
```

`nomi test <dir or file>` runs `test "…"` blocks. A case is a test, or each row
of the `subtests` tables a test runs, so a test of nine rows counts nine.

What holds the implementation, each in
[harnesses](docs/contributing/harnesses.md):

- **Recorded programs.** `rust/nomi-cli/tests/expect` compiles and runs each
  program that has a record and compares every byte. `NOMI_EXPECT` says which:
  `all`, or parts such as `corpus:02-testing/ stdlib:lists tour:40`. Its sources
  are `corpus` (`tests/`), `stdlib`, `failure` (programs that fail on purpose),
  `tour`, `reference` (the editors of the stdlib's reference), `pages` (what
  each block of the tour shows) and `harvest` (small programs, each for one rule
  of the checker, the builder or the engine). Without the variable it runs the
  spec's programs, and the checks of the site's module when one is built.
- **Committed cases.** `tests/cases` of a crate holds inputs with their
  answers. `NOMI_CASES_WRITE=1` with the crate's tests writes the answers again.
  The cases of `nomi-syntax` and `nomi-format` have most `.nomi` files and the
  blocks of the spec and the tour by their digests, and fail after one is edited
  until they are written again.
- **Fuzz targets.** Each is a rule, the inputs that once broke it, and new ones.
- **The packages below `lib`**, in `rust/nomi-cli/tests/lib_packages.rs`.
- **The repository itself**, in `rust/nomi-repo`.

**Verification cadence.** Full runs happen once, right before a batch is
squashed to `main`, not per change:

- **Per change, including an agent's change in its own worktree:** build and
  clippy for the crates that changed, your new tests, and the existing tests
  that exercise the change, always narrow: one crate (`-p`), one test binary
  (`--test`) and a filter by test name, or `NOMI_EXPECT` with the parts that the
  change can move. For example:

  ```sh
  export CARGO_PROFILE_RELEASE_LTO=off
  cargo clippy --manifest-path rust/Cargo.toml -p nomi-check --all-targets -- -D warnings
  cargo test --release --manifest-path rust/Cargo.toml -p nomi-check --test std errors::
  NOMI_EXPECT='corpus:02-testing/ stdlib:lists' cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect -- --nocapture
  ```

  Never run the workspace's tests, `NOMI_EXPECT=all`, a fuzz target with more
  than its default inputs, or editor suites you did not touch, even if a brief
  lists them: the wider checks run after the merge. Say in your report which
  wider checks you skipped.
- **Before squashing a batch to `main`:** `make check-full`, once
  (`scripts/check-full.sh`). Its steps, one after another: `format` (cargo fmt,
  and `nomi fmt` over every tracked `.nomi` file), `clippy`, `tourwasm` (builds
  the site's module), `rust` (the workspace's tests but for those of the steps
  below, each fuzz target replaying its saved inputs and making a few), `expect`
  (the site's module against the site's blocks, then every record), `lib`,
  `treesitter` (the grammar's own tests), `repo` and `release` (builds a whole
  release and installs it). `STEPS="rust expect"` runs only the steps named. It
  prints each step's exit status and time, and fails when any failed. A failure
  there is attributed to the batch's changes by rerunning narrow tests on each.
  Then `make publish-main` (see "Docs discipline").
- **After a push:** `make fuzz`, each fuzz target for `FUZZTIME`, 5m by default
  (`FUZZ=1 make check-full` runs them with the rest). A fuzz target finds inputs
  no program the batch changed relies on, so it does not hold a push; what it
  finds is fixed on `next`, with the failing input kept under
  `rust/nomi-syntax/tests/fuzz/saved`, for the following batch.
- Keep the whole output of a test run in a file, and read that. A run cut by
  `tail` or `grep` loses the line that says why.
- When running several suites, capture each exit status separately; a chain
  reports only the last one.
- A test that does not end holds a run until someone looks.
  `scripts/check-full.sh` stops each test binary after `TEST_TIMEOUT` (30m), and
  a long run by hand gets a limit too.
- For a change to tasks, actors, the scheduler or sockets, run the test binaries
  `sockets` and `live` of `nomi-cli`.
- For a change to the language server, run its test binaries `session` and
  `fuzz`.

**Golden files.** `testdata/expectations/*.expect` and
`rust/nomi-cli/tests/harvest` hold what a program must print, byte for byte;
what each holds is in
[harnesses](docs/contributing/harnesses.md#golden-files). Write the records
that a change moves with:

```sh
NOMI_REGENERATE_EXPECTATIONS=1 NOMI_EXPECT='corpus:02-testing/' cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect -- --nocapture programs_print_what_is_recorded
```

`scripts/refresh-records.sh` does so for the parts in `NOMI_EXPECT`, or for every
source but the harvest without it. Each line of the harvest's `differ.txt` is a
record whose answer the command does not give yet, with the reason, so writing
that record would lose the right answer. The script keeps the whole output in a
log and prints the failing tests and the log's path.

- A changed golden file needs a named reason in the commit message, per moved
  record or per cause. Regenerating to turn a red test green defeats the check.
- A program that the compiler or the engine cannot run is never recorded.
- Corpus assertions embed source line numbers (`line 74: check failed`), so
  adding or removing a line above one in a `tests` file breaks it. A record of
  `tour.expect` is named by the line its block starts on, so a page whose lines
  move needs its records written again.

**Test-writing rules enforced by review:**

- A test that a program is rejected fails if the program starts being accepted,
  and it checks the message. The mirror holds for a test that the checker
  accepts what the builder has a gap for: it fails if the checker starts
  rejecting the source.
- Assert costs by counting, not timing (`rust/nomi-compile/tests/kept.rs`
  counts the programs that a command checks), and give a count a bound, so that
  work that grows without limit fails the test at once and never hangs.

## Format

`nomi fmt -w <paths>` after editing any `.nomi` file (`make fmt` formats
`std` and `tests`), and `cargo fmt --manifest-path rust/Cargo.toml` after
editing Rust. The formatter owns layout; the style guide owns idiom. Unused
imports are errors of the checker, and so is re-importing a prelude name; `fmt`
does not remove either (it runs without the checker), but the LSP's
`source.fixAll` does. `a_tracked_file_is_formatted`
(`rust/nomi-format/tests/differential.rs`) fails for every tracked `.nomi` file
that `nomi fmt` would change, except the few in its `UNFORMATTED` list, whose
layout a test depends on.

## Language conventions

The rules most often gotten wrong are in
[`docs/cheatsheet.md`](docs/cheatsheet.md), each with an example that the tests
run. Read it before writing Nomi; the spec is canonical where the two differ.
The site publishes it as the cheat sheet page, whose examples a reader can
run, and `cheatsheet.md`, and `llms-full.txt` holds it beside the spec, the
style guide and the stdlib's API (`nomi-docgen -llms`). The page is committed,
since tour.expect records its blocks. After editing `docs/cheatsheet.md`, write
it again, or `the_cheat_sheet_is_the_one_in_the_repository` fails:

```sh
cargo run --release --manifest-path rust/Cargo.toml -p nomi-docgen -- -llms . tour
```

## Compiler conventions

- Type references in the tree are nodes, never a string plus position.
- Syntax gets a node of the tree. Do not make up in the checker what the parser
  should produce.
- The declarations of `rust/nomi-syntax/src/ast.rs` are the one list of nodes and
  their fields, and the walk over a node's children is made from them
  (`nomi_syntax::shape`). A new node or field is in every walk at once.
- The reserved and contextual words are the lists of
  `rust/nomi-syntax/src/keyword.rs`, and the code reads them. After adding or
  removing a word, update the lists that `rust/nomi-syntax/tests/outside.rs`
  names: the spec, `grammar.js`, the highlight query and the bat and VS Code
  grammars.
- Operator precedence and associativity are one table,
  `rust/nomi-syntax/src/precedence.rs`. The parser parses with it and the
  formatter decides parentheses with it. After changing a level, update
  `grammar.js` and the spec's table, which
  `rust/nomi-syntax/tests/outside.rs` holds to it.
- No fake symbols: a new concept gets its own representation at every layer.
- Nothing recognizes a diagnostic by its message. Code that acts on one kind of
  error reads its code, its arguments or its fix (nomi-check crate doc,
  "Diagnostic codes"). A new kind is a variant of
  `nomi_check::diagnostic::Problem`, and its code gets an explanation in
  `rust/nomi-mcp/src/explanations.txt`, or `every_code_is_explained` fails.
- No workarounds for type information the checker should provide; fix the
  checker.
- Nominal type identity is (declaring file, name). Two files may each declare
  a `Point`.
- Prefer one implementation that two components call over two implementations
  kept in agreement by a test. A rule about a number is in `nomi-num`, one about
  text in `nomi-text`, and one about a value in `nomi-rt`.
- Keep it simple: a layer whose only payoff is one reader is ceremony.
- One piece of code does each job. Before adding a case, find the code that
  already handles the nearest one and extend it. Do not add a parallel path,
  a second scanner or table, a special case per syntactic position, or a
  hand-written `match` over a closed set that a shared one could cover. If a
  change seems to need a second mechanism, stop and raise it.
- The checker decides and the builder lowers. `nomi-build` asks what
  `nomi-check` recorded (a call's placement and callee, a type, a conversion)
  through `nomi_build::input::Checker`, which `nomi_compile::world` answers, and
  works out none of it again from names or syntax. A decision the builder needs
  and the checker does not record is recorded in the checker, and then read.
- What the checker records describes what the program means, with nothing
  about how the engine represents it.
- A program that the checker accepts lowers whole. What the builder cannot
  lower is a named gap (`nomi_build::input::Gap`), and the fuzz target of
  `nomi-compile` fails on one.
- A closed set is enumerated once, as an `enum`, and a consumer that has to
  decide about each member names every one in its `match`, so that a new member
  does not compile until it does.
- What an image holds is declared once, in `nomi-image`. A change to it changes
  the format's version in the same commit (nomi-image crate doc, "Versions").
- A refactor that is meant to preserve behavior leaves every golden file
  byte-identical. One that moves has changed behavior.

## Docs discipline

- When you ship, change or remove a language feature, update the spec in the
  same change. Aspirational spec text carries a `> **Status: not yet
  implemented**` callout, and each such callout is listed in
  feature-status.md's "Aspirational language features".
- New authoring conventions go in `style.md`.
- A change to the language or `std/` updates the cheat sheet
  (`docs/cheatsheet.md`) and the guides for other languages
  (`tour/src/content/docs/from-rust.md`, `from-go.md`, `from-elixir.md`) in
  the same change, when it touches a rule or an example there. Their examples
  are ```` ```nomi-run ```` blocks, which `NOMI_EXPECT=pages` runs.
- A change to how a subsystem works updates that crate's doc in the same
  change, and a change to a test harness updates the harness's own doc comment.
  Revise the text so it says how the crate works now, folding the change into
  it; do not append a paragraph per fix. A crate's doc is at the top of its
  `src/lib.rs`; a long one uses `# Heading` sections after an overview. Cite a
  section from elsewhere as `(nomi-build crate doc, "Names")`.
- A change that affects users (the language, `std/`, the CLI, the editor
  extensions) ends its commit message with a paragraph that starts
  `User-facing:` and says what changed for someone writing or running Nomi,
  in one or two plain sentences, with no internal file paths or commit
  hashes. When the tour or the stdlib reference covers it, add the section's
  URL (`https://nomi-lang.org/pipes/#the-then-stage`). Internal refactors and
  test-only changes have none. As branches merge into `next`, the maintainer
  gathers these into `next-notes.txt` in the clone's common git directory:
  the header lines `Added`, `Changed`, `Fixed` and `Removed`, then one line
  per change (`Added: ...`, `Changed: ...`, `Fixed: ...`, `Removed: ...`),
  one to five `Highlight: ...` lines and one `Title: ...`, the commit's
  subject. `make publish-main` (`scripts/publish-main.sh`, on `next`, clean,
  after `make check-full`; `--dry-run` prints the message) builds the squash
  commit's message from it (the title, then `Highlights`, `Added`, `Changed`,
  `Fixed` and `Removed` as lists), commits `next`'s tree on `origin/main`,
  pushes it, and moves the file to `next-notes-<date>-pushed.txt`. It
  refuses to run without `RELEASE`: `RELEASE=<version> make publish-main`
  refuses unless `tour/release.txt` holds that version, and after the push
  tags the commit, pushes the tag and moves the `release` branch to the
  commit (`docs/releasing.md`); `RELEASE=none` publishes without a tag. The
  site is built from `release`, so it changes only at a release and
  documents what that release installs.
- Code examples in the spec are parsed by `rust/nomi-repo`, and every complete
  program (a `fn main` at column 0, no `...`) is run by
  `the_programs_of_the_specification_run` (`rust/nomi-cli/tests/expect`).
- When a change affects a workflow described here, update this file in the
  same change.

## Tooling notes

Rules that the tests of `rust/nomi-repo` enforce
([harnesses](docs/contributing/harnesses.md#the-repositorys-own-checks)):

- No tracked text has the marks of an unfinished merge.
- A reference to the spec from outside it names a chapter, and a heading that
  the chapter has.
- Every test, repository path, `NOMI_` variable and `cargo` command that this
  file, `CONTRIBUTING.md` and the guides under `docs/contributing/` name exists.
- Every script can be run.

Test output embeds absolute paths, so when comparing output from two checkouts
byte for byte, use paths of equal length or normalize them.
