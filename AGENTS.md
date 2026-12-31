# Nomi: guide for contributors and coding agents

Nomi is a fully immutable, functional-first, statically typed language
implemented in Go. This file is the working guide to the repository: how to
build and test, and the conventions changes are held to. The detail for
particular kinds of work is in the guides under `docs/contributing/` (see
"Read before you work on"). Human contributors should also read
[`CONTRIBUTING.md`](CONTRIBUTING.md).

The canonical references:

| Document | What it owns |
|---|---|
| [`docs/spec.md`](docs/spec.md) | The spec: what the language does. A feature there without a `Status: not yet implemented` callout works. |
| [`docs/style.md`](docs/style.md) | How to write Nomi well (idiom, not semantics). |
| [`docs/cheatsheet.md`](docs/cheatsheet.md) | The rules most often written wrong, with checked examples: the short form for a reader or a model. |
| [`docs/tooling.md`](docs/tooling.md) | The `nomi` command and its flags, `nomi.toml`, packages and dependencies, the test runner, `nomi fmt`'s layout, builds, environment variables, editors and the debugger. |
| Package docs (`doc.go`) | How the implementation is built and why: each package's doc comment holds its design, the invariants it shares with other packages, and pointers to the harnesses that hold it. Read it (`go doc ./internal/<pkg>`, or the file) before working in a package. |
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

- A change that crosses packages, or a question of where something lives:
  [`docs/contributing/architecture.md`](docs/contributing/architecture.md)
  (the full layout and each subsystem, and the caches under `go test`).
- A test harness, a fuzzer, a `...Rotating` failure, CI or Windows:
  [`docs/contributing/harnesses.md`](docs/contributing/harnesses.md).
- A tour page, a runnable block, a std doc comment's example, a fence, or
  the generated spec, style, tooling and examples pages:
  [`docs/contributing/tour.md`](docs/contributing/tour.md).
- The tree-sitter grammar, a highlight query or an editor extension:
  [`docs/contributing/grammar.md`](docs/contributing/grammar.md).
- A `host fn`, a Go-backed std module, or the std caches and bundle:
  [`docs/contributing/stdlib.md`](docs/contributing/stdlib.md).

## Repository layout

The repository root is the compiler's Go module,
`github.com/nomi-language/nomi`. Each path in full:
[architecture](docs/contributing/architecture.md#repository-layout).

| Path | What it is |
|---|---|
| `cmd/` | Binaries: `nomi` (with `nomi lsp`, `nomi dap`, `nomi mcp`), `nomi-vm`, `nomi-vm-reactor`, `nomi-wasm`, `nomi-draw`, `nomi-docgen`. |
| `vmhost/` | The public embedding API. |
| `vmrunner/` | What `nomi-vm` and a built executable run. |
| `hostadapt/` | Support for host tables. |
| `internal/` | Everything else: syntax, `analysis`, `frontend`, `irbuild`, `ir`, `vm`, `lsp`, `format`, the `std*` adapters, tooling. |
| `std/` | The standard library's `.nomi` sources, embedded into the binaries. |
| `lib/` | First-party Nomi packages outside std, one workspace. |
| `rt/` | The runtime library the VM and built executables run over. |
| `rust/` | The Rust engine, built beside the Go one: a Cargo workspace that runs the images the Go compiler writes. Its `nomi-web` is the module the site's pages run, and `nomi-page` the one `nomi build --web` writes. `nomi run`, `nomi test` and `nomi dap` use it under `NOMI_ENGINE=rust` ([harnesses](docs/contributing/harnesses.md#from-the-command)). |
| `docs/` | The spec, style guide, cheat sheet, tooling reference, status, roadmap, install guide, contributor guides. |
| `tour/` | The site at nomi-lang.org: the tour and the generated reference. |
| `tests/` | The test corpus. |
| `testdata/expectations/` | Golden files. |
| `benchmarks/` | Engine benchmark programs. |
| `packaging/` | Package manager files. |
| `tree-sitter-nomi/` | The tree-sitter grammar, source of truth for editor parsing. |
| `editors/` | Zed, Helix, Neovim, VS Code and bat support. |
| `scripts/` | Builds, release, install scripts, full check, publish, hooks. |

## Architecture in brief

Every way of running Nomi uses the same pipeline:

```text
source → front end (parse, analyze, type-check) → internal/irbuild → IR
       → internal/vm (compiles each ir.Func to bytecode on first call) over rt values
```

`nomi run`, `nomi test`, the REPL, the tour and `nomi build`'s executables all
run on the VM. There is no interpreter and no Go backend. `nomi fmt` executes
nothing. `nomi check` lowers the program as `nomi run` does and reports each
body the run would refuse as an error at its source; the language server does
the same in the background. Details:
[engine](vmhost/doc.go).

Read a subsystem's package doc (`go doc ./internal/<pkg>`, or the file)
before working in it; each subsystem in full is in
[architecture](docs/contributing/architecture.md#architecture-in-brief).

- Front end: `internal/frontend`, `internal/analysis` (with the language
  server's analysis).
- IR builder: `internal/irbuild` (linkage names, the std bundle).
- VM and runtime: `internal/vm`, `rt`, and `internal/dap` for debugging.
- Stdlib: `std` (`std/doc.go`, `std/shared.go`), `internal/stdlibbindings`,
  and the `internal/std*` packages.
- Locale data and collation: `rust/nomi-locale/data`, which `rust/nomi-cldr`
  writes, `internal/cldrgen` and `internal/collation`.
- Embedding and packages: `vmhost`, `internal/pkgcache`.
- `nomi build` and the REPL: `vmrunner`, `internal/runners`, `cmd/nomi`.

## Build

From the repository root:

```sh
make build-cli                # the Rust command as ./nomi and as `nomi` on PATH (with its engines), the Go command as `nomi-go`
make build-cli-go             # the Go command as ./nomi and `nomi` on PATH again
go build -o nomi-go ./cmd/nomi   # the Go CLI alone
make build                    # build-cli plus the tour's module (needs Rust's wasm32-wasip1) and editor queries
```

`nomi` on PATH is what editors launch as `nomi lsp` and `nomi dap`. The Rust
command is built from `rust/` (`cargo build --release -p nomi-cli`); the
comparisons under `rust/` build their own Go binary.

The stdlib is embedded with `//go:embed`, so after editing `std/`
rebuild `nomi`, and restart the running language server
(reinstalling the Zed dev extension restarts it). The std caches and the
std bundle are in [stdlib](docs/contributing/stdlib.md).

## Test

```sh
go test ./... -count=1         # everything, rt included
go test ./rt/... -count=1      # the runtime library on its own
make test                      # stdlib tests, corpus, then go test
make test-tour                 # tour doctests, wasm bundle, grammar
make check-full                # the full check before publishing to main
```

`nomi test <dir or file>` runs `test "…"` blocks. `TestTestCommand_VMCorpus`
and `TestTestCommand_VMStdlib` run `nomi test tests` and `nomi test std` and
require no failed or blocked case, and as many passing cases as
`corpus.expect` and `stdlib.expect` declare. A case is a test, or each row of
the `subtests` tables a test runs (`rt.CountCases`), so a test of nine rows
counts nine. The packages under `lib/` hold no Go, so `go test ./...`
runs none of their tests; `TestLibModules` (`cmd/nomi`) and
`rust/nomi-cli/tests/lib_packages.rs` run their Nomi tests.

The harnesses, rotating sets and CI are in
[harnesses](docs/contributing/harnesses.md).

**Verification cadence.** Full runs happen once, right before a batch is
squashed to `main`, not per change. The whole `go test ./internal/irbuild
-count=1 -timeout 30m` run takes about 150 seconds and `go test ./...` about
five minutes, so neither is a per-change check:

- **Per change, including an agent's change in its own worktree:** `go build`,
  `go vet ./...`, your new tests, and the existing tests that exercise the
  change, always with a narrow `-run` filter (for example
  `go test ./internal/irbuild -run 'AppField|Scoped'`), plus any golden-file
  regeneration the change needs and `go test ./rt/...` if `rt` changed. Never
  run a whole package without `-run` per change: `internal/analysis` and
  `internal/lsp` take about 3 minutes each with their corpus walks
  sampled, `internal/irbuild` 2 to 3. Never
  run `go test ./...`, the fuzzers or their seed corpora, or editor suites you
  did not touch, even for a change to what the front end accepts, and even
  if a brief lists them: the wider checks run after the merge. Say in your
  report which wider checks you skipped.
- **Before squashing a batch to `main`:** `make check-full`, once
  (`scripts/check-full.sh`: gofmt, the tour wasm, build and vet, every package with
  vmhost, rt and the whole irbuild package each on its own, cmd/nomi in its
  parts (`TestLibModules` one of them), the tree-sitter tests, the Rust workspace with the records the Go compiler exports run on the Rust engine, every recorded program linked through objects, the
  expectation suites with every file checked again against interfaces, the
  corpus walks whole (a `walk-*` step each, where a plain run of
  `internal/analysis` and `internal/lsp` takes their samples), and
  the race detector; the fuzz targets' saved inputs replay as ordinary tests;
  `STEPS="pkgs race"` runs only the steps named). It prints each step's exit
  status and fails when any failed. A failure there is attributed to the
  batch's changes by rerunning narrow tests on each. Then `make publish-main`
  (see "Docs discipline").
- **After a push:** `make fuzz`, each fuzz target at the same time for
  `FUZZTIME`, 5m by default (`FUZZ=1 make check-full` runs them with the rest).
  A fuzzer finds inputs no program the batch changed relies on, so it does not
  hold a push; what it finds is fixed on `next`, with the failing input kept
  under `rust/nomi-syntax/tests/fuzz/saved`, for the following batch.
- When running several suites, capture each exit status separately; a chain
  reports only the last one.
- Never pass `-timeout 0`. A test that does not end then holds the run
  until someone looks. `scripts/check-full.sh` gives each test binary
  `TEST_TIMEOUT` (30m), and a whole package run by hand takes `-timeout
  30m`: past it `go test` kills the binary, names the test that was running
  and prints every goroutine's stack.
- A change to a walk over statements or expressions in `internal/analysis`
  runs the cost tests with its narrow checks: `go test ./internal/analysis
  -run 'TestSelfRecursion_VisitsEachNodeOnce|TestLeaves_Cost' -count=1`.
- For concurrency changes, also run
  `go test -race ./internal/vm ./vmhost ./rt/...`.
- `rt`'s program scope and timer tests and `vmhost/synctest_test.go` carry
  wall-clock assertions. Re-run a failure in isolation before attributing it.
- For language server changes, run `TestLSPSurvivesTyping`
  (`internal/lsp/typing_test.go`).

**Golden files.** `testdata/expectations/*.expect` hold what the VM must
print, byte for byte; what each holds, and the other golden files, are in
[harnesses](docs/contributing/harnesses.md#golden-files). Regenerate with:

```sh
NOMI_REGENERATE_EXPECTATIONS=1 go test ./internal/expectation -run 'TestExpectation_(Corpus|Stdlib|Tour|Failure)$' -count=1
NOMI_REGENERATE_EXPECTATIONS=1 go test ./cmd/nomi-docgen -run TestReferenceInteractiveTestsOnTheVM -count=1
NOMI_REGENERATE_EXPECTATIONS=1 go test ./internal/irbuild -count=1 -timeout 30m
NOMI_REGENERATE_EXPECTATIONS=1 go test ./internal/vm -run TestIRImage_DecodedProgramsMatchTheCommittedRecords -count=1
```

The Rust compiler and engine check the files of the first two commands too, and
write them with `NOMI_REGENERATE_EXPECTATIONS=1`. `NOMI_EXPECT` says which
records: `all`, or parts such as `corpus:02-testing/ stdlib:lists tour:40`
([harnesses](docs/contributing/harnesses.md#golden-files)):

```sh
NOMI_EXPECT=all cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect -- --nocapture
```

`scripts/refresh-records.sh` runs the four in that order, with the Rust
write after the first two, keeps each run's
whole output in a log and prints a failed run's failing tests and its
log's path. Run the last after the `internal/expectation` command, since it reads
`corpus.expect`.

- A changed golden file needs a named reason in the commit message, per moved
  record or per cause. Regenerating to turn a red test green defeats the
  check.
- `irbuild.expect` records are keyed by a hash of the program's files, with
  each `.nomi` file hashed as its tokens. Comments are tokens too, with their
  text, and so are line breaks: a reformat that joins or splits lines changes
  the key, and only one that changes spacing within lines keeps it. Any edit
  to a fixture's code or comments needs regeneration, and so does a layout
  change that moves a source line its output prints. Do not delete
  `irbuild.expect` to prune it.
- A transcript of a program the VM cannot run (a "not supported yet" error
  from `nomi run`, a `BLOCKED` case from `nomi test`; `expectation.VMGap`) is
  never recorded.
- Corpus assertions embed source line numbers (`line 74: check failed`), so
  adding or removing a line above one in a `tests` file breaks it.

**Test-writing rules enforced by review:**

- A fixture asserting "the front end accepts this, and irbuild declines it"
  must fail if the front end starts rejecting the source
  (`if err != nil { t.Fatalf("the front end rejects this, ...") }`, as in
  `internal/irbuild/fieldaccess_test.go`). The mirror holds for a test that
  asserts rejection: it must fail if the source starts being admitted, and it
  checks the message.
- Assert costs by counting, not timing (`rt`'s `TestMeasureMapCosts` counts
  node visits under `-tags rtmapcount`), and give the counter a bound it
  panics past, so that work that grows without limit fails the test at once
  and never hangs (`TestLeaves_CostGrowsWithTheSquareOfTheDepth`,
  `internal/analysis/workcount_on.go`).

## Format

`nomi fmt -w <paths>` after editing any `.nomi` file (`make fmt` formats
`std` and `tests`). The formatter owns layout; the style
guide owns idiom. Unused imports are analyzer errors, and so is re-importing a
prelude name; `fmt` does not remove either (it runs without analysis), but the
LSP's `source.fixAll` does.
`go test ./internal/format -run TestTrackedNomiFilesAreFormatted` fails for
every tracked `.nomi` file that `nomi fmt` would change, except the few in its
`unformattedAllowed` list, whose layout a test depends on.

## Language conventions

The rules most often gotten wrong are in
[`docs/cheatsheet.md`](docs/cheatsheet.md), each with an example the doctests
run. Read it before writing Nomi; the spec is canonical where the two differ.
The site publishes it as the cheat sheet page, whose examples a reader can
run, and `cheatsheet.md`, and `llms-full.txt` holds it beside the spec, the
style guide and the stdlib's API (`nomi-docgen -llms`). The page is committed,
since tour.expect records its blocks: after editing `docs/cheatsheet.md`, run
`go run ./cmd/nomi-docgen -llms . tour` (`TestCheatSheetPageIsCurrent` fails
until you do).

## Compiler conventions

- A Go package goes under `internal/` unless code outside this module must
  import it. The public ones are `vmhost`, `vmrunner`, `hostadapt` and `std`:
  embedders import them.
- Type references in the AST are `TypeExpr` nodes, never a string plus
  position.
- Syntax gets an AST node. Do not synthesize data in the analysis builder for
  something the parser should emit.
- `ast.Children` and `ast.Inspect` run a type switch generated from the
  node types (`internal/ast/children_gen.go`, by `internal/ast/walkgen`)
  that follows the reflective `ast.ReflectChildren`'s rules. After adding,
  removing or reordering a node type or field, run
  `go generate ./internal/ast` and `go generate ./internal/ast/astcodec` (the
  interface codec; its package doc, "File interfaces");
  `TestGeneratedChildrenAreCurrent` and `TestGeneratedCodecIsCurrent` fail
  until you do. A new field that can hold a child node also gets a class in
  `operandFields` (`internal/ast/operands.go`), which says whether the
  node always evaluates it; `TestEveryChildFieldHasAnOperandClass` fails
  until it has one. A new node type gets its forms in `nodeForms`
  (`internal/irbuild/nodeforms.go`), and an arm in `lowerNode` when it is a
  value or in `irScalarBlock` when it is a statement;
  `TestEveryNodeTypeHasAForm` fails until it does. After changing a field
  of any type the stdlib's built analysis holds (a `FileAnalysis`, a symbol, a type, a node), run
  `go generate ./internal/analysis` (the stdlib's state codec; the
  analysis package doc, "The stdlib's state");
  `TestGeneratedStateCodecIsCurrent` (`internal/analysis/stategen`) fails
  until you do.
- The reserved and contextual words are the lexer's lists
  (`lexer.ReservedWords`, `lexer.ContextualWords`, `lexer.IsKeyword`). Go
  code reads them. After adding or removing a word, update the lists that
  `TestKeywordListsMatchTheLexer` (`internal/docscheck`) and
  `rust/nomi-syntax/tests/outside.rs` name: the spec, `grammar.js`, the
  highlight query and the bat and VS Code grammars. After adding, removing or renaming a token type, run
  `go generate ./internal/token` (`TestTokenNamesAreCurrent` fails until
  you do).
- Operator precedence and associativity are one table,
  `internal/token/precedence.go`. The parser parses with it and the
  formatter decides parentheses with `token.OperandNeedsParens`, which
  `TestOperandNeedsParensIsTheParsersAnswer` (`internal/parser`) holds to
  the parser. After changing a level, update `grammar.js` and the spec's
  table, which `TestPrecedenceTablesMatch` (`internal/docscheck`) and
  `rust/nomi-syntax/tests/outside.rs` hold to it.
- No fake symbols: a new concept gets its own representation at every layer.
- Nothing recognizes a diagnostic by its message. Code that acts on one
  kind of error reads its `Code`, and what it names from `Args` or `Fix`
  (internal/analysis package doc, "Diagnostic codes"); a new code is an
  exported `<Kind>Code` constant in the file that builds the error, with
  an explanation in `internal/mcp`. `TestNoCodeRecognizesADiagnosticByItsMessage`
  (`internal/docscheck`) fails on a strings test, a regexp or `==` over
  message text outside its listed exceptions.
- No workarounds for type information the checker should provide; fix the
  checker.
- Nominal type identity is (declaring file, name). Two files may each declare
  a `Point`.
- Prefer one implementation in `rt` that two components call over two
  implementations kept in agreement by a test.
- Keep it simple: a layer whose only payoff is one reader is ceremony.
- One piece of code does each job. Before adding a case, find the code that
  already handles the nearest one and extend it. Do not add a parallel path,
  a second scanner or table, a special case per syntactic position, or a
  hand-written switch over a closed set that a shared or generated one could
  cover. If a change seems to need a second mechanism, stop and raise it.
- The checker decides and the builder lowers. `internal/irbuild` reads what
  `internal/analysis` recorded (a call's placement and callee, a type, a
  conversion) and works out none of it again from names or syntax. A
  decision the builder needs and the checker does not record is recorded in
  the checker, held by `TestElaborationGate`, and then read.
- What the checker records describes what the program means, with nothing
  about how the VM represents it.
- A closed set (node types, type kinds, child fields) is enumerated once,
  with a test that fails for a member a consumer does not handle, as
  `TestEveryChildFieldHasAnOperandClass` and `TestTypeChildrenNamesEveryKind`
  do.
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
  are ```` ```nomi-run ```` blocks that `TestTourDoctests` runs.
- A change to how a subsystem works updates that package's doc comment
  (its `doc.go`) in the same change, and a change to a test harness updates
  the harness's own doc comment. Revise the text so it says how the
  package works now, folding the change into it; do not append a paragraph
  per fix. A package has one package comment, in `doc.go`; a long one uses
  `# Heading` sections after an overview. Cite a section from elsewhere as
  `(internal/irbuild package doc, "Linkage names")`.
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
- Code examples in the spec are parsed by `internal/parser/spec_examples_test.go`
  and `rust/nomi-repo`, and every complete program (a `fn main` at column 0, no
  `...`) is loaded and run by `vmhost.TestSpecPrograms` and
  `the_programs_of_the_specification_run` (`rust/nomi-cli/tests/expect`).
- When a change affects a workflow described here, update this file in the
  same change.

## Tooling notes

Rules enforced by something in the repository. The tests of `rust/nomi-repo`
([harnesses](docs/contributing/harnesses.md#the-repositorys-own-checks)) hold
all of them but those about Go:

- `internal/docscheck` rejects merge-conflict markers in tracked Markdown and
  Go files, and any tracked go.mod whose `go` line differs from the root
  go.mod's (it shells out to `git`, so it needs a git checkout). Bump every
  go.mod together.
  It also fails on a spec citation outside the spec that names no chapter,
  or a heading its chapter lacks.
- `TestScriptsNameGoPackagesThatExist` and `TestScriptsAreExecutable` hold
  `scripts/` to the tree, and `TestAgentsNamesWhatExists`
  (`internal/docscheck`) holds this file and the guides under
  `docs/contributing/` to it: every test, repository path and `NOMI_`
  variable they name must exist.
- Test output embeds absolute paths, so when comparing output from two
  checkouts byte for byte, use paths of equal length or normalize them.
