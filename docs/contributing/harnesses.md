# Test harnesses

This file holds the harnesses that hold the implementation to its
properties, the rotating input sets, how CI and Windows run the tests, and
what each golden file holds; `AGENTS.md` points here and keeps the per-change
verification rules.

**Harnesses.** Fuzzers and tests hold the implementation to properties.
Each harness's doc comment, in the file named here, gives its inputs, its
known-gaps list, its commands and its environment variables. A fuzz target
runs as `go test ./<pkg> -run '^$' -fuzz '^<Name>$' -fuzztime 5m`. Lowering,
running and formatting have Rust targets too, over the same saved inputs
("Fuzz targets" below). A
harness named with `NOMI_CORPUS_WALKS=full` walks a fixed sample of the
corpus by default and every input under the variable
(`internal/rotation`'s `CorpusWalk`).

- A program the front end accepts lowers: `FuzzFrontEndAcceptsSoItLowers`,
  `knownLoweringGaps` (`vmhost/lowering_fuzz_test.go`).
- A program that lowers runs, the same twice (the second with every update
  copying) and as its built image:
  `FuzzLoweredProgramsRun`, `knownRunGaps` (`vmhost/run_fuzz_test.go`).
  A generated function of many parameters, literals and locals, looping by
  tail calls, prints what its generator computed, on those machines and a
  debug one: `TestLargeFunctionsRunAsWritten`
  (`vmhost/large_function_test.go`).
- Every function a run enters is one the reach walk reaches from that run's
  roots, which is what a built image keeps and an effects list reads:
  the corpus's and the tour's programs, and each test case of the corpus,
  the failure fixtures, the tour and std run on its own:
  `TestReach_EveryEnteredFunctionIsReached`
  (`internal/vm/reachsound_test.go`).
- A decoded image encodes back to its bytes and runs to the committed
  records, whole and pruned: the `TestIRImage_...` tests
  (`internal/vm/irimage_test.go`). `TestIRImage_Export`
  (`internal/vm/irexport_test.go`) writes the same runs out as a conformance
  suite for another engine that reads the format: each recorded program's
  image, the output it must print and a manifest, which lists the host
  functions and intrinsics the program can reach and those the run called
  (`vm.Crossings`). It covers the corpus, failure, tour and stdlib records,
  and the irbuild records whose program is a file of the repository. It runs
  only when `NOMI_EXPORT_IMAGES` names an empty directory outside the
  repository, by an absolute path, and the README it writes there describes
  the layout.
- Every feature in every context, a std module's own tests among them, is
  rejected as expected or runs: `TestFeatureContextMatrix`,
  `NOMI_MATRIX=full`, `NOMI_MATRIX_ONLY` (`vmhost/feature_matrix_test.go`).
- Every value type under every operation (a tuple, a field, a collection,
  a pattern, `==`, a task handle, a generic call) is rejected as expected or
  runs: `TestTypeOperationGrid`, `knownTypeOpGaps`, `TestKnownTypeOpGaps`,
  `NOMI_TYPE_OPS=full`, `NOMI_TYPE_OPS_ONLY` (`vmhost/type_ops_test.go`).
- Load order does not change a program: `TestLoadOrderDoesNotChangeAProgram`,
  `NOMI_ORDER_COUNT` (`vmhost/load_order_test.go`).
- Every switch that lowers an operator, or a qualified call of an operator
  interface's function, by the form of its record has an arm or a stated
  reason for every form the checker records (`formArms`):
  `TestEveryOperatorFormHasAnArm` (`internal/irbuild/formarms_test.go`).
  A use with no record its switch reads declines, and each class's
  distinct sites only go down: `noteUnreadOperator`, `noteUnreadCall`,
  `NOMI_SUBST_VERIFY=1`, `maxOperatorFormSites`, checked by
  `TestIRGolden_RecordsMatchTheVM`
  (`internal/irbuild/operatorform_ratchet_test.go`).
- Every comparator a sort, a Range or a tuple orders by is chosen from
  the checker's record of `Comparable.compare`, and every tuple slot's
  and distinct's inner equality from the record of `Equatable.equal?` at
  the part's type; the distinct sites of an element with no checker type
  or an unresolved per-instance record, chosen by kind, only go down:
  `noteElemImpl`, `NOMI_SUBST_VERIFY=1`, `maxElemImplSites`, checked
  by `TestIRGolden_RecordsMatchTheVM`
  (`internal/irbuild/comparatorform_ratchet_test.go`).
- Every Debug body a rendering names for a nested part is chosen from the
  checker's record of `Debug.inspect` at the part's type, and the
  distinct sites of a part with no checker type, of a type declared in a
  body, held as an interface value or under an Iter, chosen by kind, only
  go down:
  `noteDebugImpl`,
  `NOMI_SUBST_VERIFY=1`, `maxDebugImplSites`, checked by
  `TestIRGolden_RecordsMatchTheVM`
  (`internal/irbuild/debugimplform_ratchet_test.go`).
- Every std operator impl only the machine computes has a row in
  `machineImpls`, and each row's operators, and each Debug row's
  rendering, answer as a call of its body: `TestMachineImplsAreComplete`,
  `TestMachineImplsComputeTheirBodies`
  (`internal/irbuild/machineimpl_test.go`).
- Whether a pattern can fail is the checker's record, which irbuild reads,
  and each pattern it answers for with no record is a listed class whose
  distinct sites only go down: `patternAlwaysMatches`,
  `irrefutableClasses`, `maxIrrefutableSites`, checked by
  `TestIRGolden_RecordsMatchTheVM`
  (`internal/irbuild/irrefutableform_ratchet_test.go`).
- Every place irbuild can decline is listed with a class, and an undecided
  one with its cause. The total, the dead sites and the undecided sites
  only go down: `TestDeclineSitesAreListed`,
  `testdata/lowering-declines.txt`, `maxSites`, `maxDeadSites`,
  `maxUndecidedSites` (`internal/declinesites/sites_test.go`). A gap an
  unreached site turns out to hold is pinned in `inventoryLoweringGaps`
  (`vmhost/lowering_gaps_inventory_test.go`).
- Every expression has a type after checking: `TestSeedExprsAreTyped`,
  `knownCheckerGaps` (`vmhost/checker_gaps_test.go`).
- Every std signature position and `once` has a type the checker
  recorded, and the positions whose type has no shared kind and names no
  type parameter fall in named classes whose counts only go down:
  `TestStdSignaturePositionsProject`, `maxSigPositionRefusals`
  (`internal/irbuild/stdsigkinds_test.go`).
- A local irbuild reads is the declaration the checker resolved the read
  to: the builder keeps its locals only by that declaration's key
  (`readKey`, `localAt`), so the checker's References are the one source
  of what a read names, and a read with no key fails the lowering
  (`readWithoutKey`). The places that resolve a name by its spelling only
  go down: `TestSpellingResolutionsOnlyGoDown`
  (`internal/irbuild/localread_ratchet_test.go`).
- The kind irbuild lowers each expression at is the type the checker
  recorded for it, or the type a Conversion, Coercion or settled
  Infallible gives it there, in every test binary: `verifyExprKind`,
  `knownExprKindClasses`, and each class's distinct sites only go down:
  `maxExprKindSites` (`internal/irbuild/exprkind_ratchet_test.go`).
- Each call route that chooses a function by an owner's spelling or an
  operand's kind (qualImplPlan's routes after the record's, typeQualCall's
  helpers, call's intrinsic owner arms, stdPick) is a listed route whose
  distinct sites, written, derived and made, only go down:
  `noteCallRoute`, `callRoutes`, `maxCallRouteSites`, checked by
  `TestIRGolden_RecordsMatchTheVM`
  (`internal/irbuild/callroute_ratchet_test.go`).
- The AST nodes irbuild constructs, per node type, and the `ast.Call`
  literals that carry no record only go down:
  `TestASTConstructionSitesOnlyGoDown`, `maxASTConstructionSites`,
  `maxUncarriedCallLiterals`
  (`internal/irbuild/astconstruction_ratchet_test.go`).
- Modules encoded apart link to the same program, and each file lowered on
  its own matches the whole lowering: `TestObjectsLinkToTheSameProgram`,
  `TestFilesLowerOnTheirOwnAsInTheProgram`, `NOMI_OBJECTS_LINK=full`,
  `NOMI_LINK_OBJECTS` (`internal/expectation/objects_test.go`).
- Every program irbuild.expect records links through objects to its whole
  lowering's functions: `TestStdObjects_ProgramsLinkAsTheirWholeLowering`
  (`internal/irbuild/stdobjects_test.go`). What keeps each std module
  lowered once for the process instead of with each program (a host
  function, a host type, a process-wide type, an import by such a module) is
  pinned per module: `TestStdObjects_WhatHoldsEachModuleShared`,
  `sharedModuleHolds` (same file).
- A debug machine runs every program as a plain one does:
  `TestExpectation_ADebugMachineRunsEveryProgramAsAPlainOneDoes`,
  `NOMI_DEBUG_IDENTICAL=full` (`internal/expectation/debugmachine_test.go`).
- Kept and relinked programs run as fresh ones: `FuzzCachedBuildMatchesFresh`
  (`cmd/nomi/artifact_cache_test.go`), `TestCachedRunsMatchTheRecords`,
  `NOMI_CACHED_RUNS=full` (`internal/expectation/cached_test.go`).
- A test `nomi test` answers as unchanged from a stored pass is one that
  passes when every test runs, after each edit of a seeded set, whether
  its file was loaded or answered from its passes record (which a test
  binary also loads and decides, panicking on a difference), and an edit
  that only moves lines runs no test with no effects again:
  `TestSkippedCasesWouldPass`, `NOMI_CORPUS_WALKS=full`, `NOMI_GEN_SEED`
  (`cmd/nomi/skipped_cases_test.go`). A function's sum without positions
  stays when its code moves and changes when its code does:
  `TestBodySum_*` (`vmhost/bodysum_test.go`).
- The std bundle decodes to this process's lowering:
  `TestStdBundle_DecodesToTheLowering` (`internal/irbuild/stdbundle_test.go`).
  A shared module decoded when the process needs it decodes what it names,
  and every recorded program lowers over modules decoded that way as over
  every module decoded, and a program links its own closure of shared
  modules, so its image is the same bytes whatever the process decoded
  before: `TestStdObjects_AModuleDecodesWithWhatItNames`,
  `TestStdObjects_DecodedWhenNeededLowersAsAllDecoded`,
  `TestStdObjects_AProgramBuildsTheSameImageInEveryProcess`
  (`internal/irbuild/stdobjects_decode_test.go`).
- The stdlib from its interfaces, and built a module at a time, is the
  whole one: `TestShared_ModulesAreLoadsModules`,
  `TestShared_LazyModulesAreEagerModules` (`std/shared_test.go`),
  `TestStdLazyRunsAsWholeSample`, `NOMI_STD_WHOLE=1`
  (`cmd/nomi/std_lazy_test.go`).
- The stdlib's state reads back as the build it was written from, field by
  field: `TestStdState_ReadsBackAsTheBuild`, `TestStdState_AProcessReadsIt`
  (`std/state_test.go`), `NOMI_STD_STATE=off`. An embedded state is read,
  and every other module built over it, in a process that finds no stdlib
  directory, as the browser and a release find none (a copy of the test
  built with `-trimpath`): `TestStdState_TheEmbeddedStateIsRead`.
- The checker hands irbuild every callee, type argument and expression
  type closed: `TestElaborationGate` fails on a call or expression outside
  derived bodies without one; `TestElaborationCensus`,
  `NOMI_ELAB_CENSUS=1`, `NOMI_ELAB_DIR` count the rest (derived bodies,
  implicit operations) (`vmhost/elaboration_census_test.go`).
- `nomi fmt` keeps meaning: `FuzzFormatKeepsMeaning`, `knownFormatGaps`
  (`vmhost/format_meaning_test.go`).
- An incremental check matches a full one: `FuzzIncrementalMatchesFull`
  (`internal/analysis/incremental_fuzz_test.go`),
  `TestIncrementalMatchesFull`, `NOMI_CORPUS_WALKS=full`
  (`internal/analysis/incremental_test.go`).
- A file checked against its imports' interfaces matches a full check:
  `FuzzCheckFromInterfacesMatchesFull`, `TestCheckFromInterfacesMatchesFull`,
  `NOMI_CORPUS_WALKS=full`, `NOMI_CHECK_FROM_INTERFACES=1`
  (`internal/analysis/interface_fuzz_test.go`).
- A program opened from its record answers as one checked whole:
  `FuzzOpenFromRecordMatchesFull` (`internal/analysis/stored_program_test.go`),
  and so does every language server request:
  `TestOpenFromRecordMatchesAFullCheck`,
  `TestOpenFromRecordEditsMatchAFullCheck`, `NOMI_CORPUS_WALKS=full`
  (`internal/lsp/stored_open_test.go`, `stored_edit_test.go`).
- Stored facts reduce as the program does:
  `FuzzStoredReductionsMatchTheProgram`,
  `TestStoredReductionsMatchTheProgram`, `NOMI_CORPUS_WALKS=full`
  (`internal/analysis/stored_facts_test.go`).
- A document answered through its kept program matches its own build:
  `TestClosedFilesFromProgramsMatchTheirOwnBuilds`,
  `TestOpenDocumentEditsMatchFreshBuilds`, `NOMI_CORPUS_WALKS=full`
  (`internal/analysis/closed_kept_test.go`, `document_programs_test.go`).
- A build over the stdlib's base matches one that folds every file:
  `TestStdBase_ABuildOverTheBaseMatchesOneThatFoldsEveryFile`,
  `NOMI_CORPUS_WALKS=full` (`internal/analysis/std_base_test.go`).
- A file checked on its own (a std document, a std module's source,
  std/compiler's `hover`) is built, typed and checked by
  `analysis.CheckStandaloneFile`, and no shipped code calls the
  single-file builder any other way:
  `TestOnlyCheckStandaloneFileBuildsAFileOnItsOwn`
  (`internal/analysis/standalone_check_test.go`).
- The language server survives typing: `TestLSPSurvivesTyping`,
  `FuzzLSPSurvivesEdits`, `knownTypingGaps`, `NOMI_LSP_TYPING=full`
  (`internal/lsp/typing_test.go`).
- Scale: generated projects check, run and pass
  (`internal/projectgen/projectgen_test.go`); edit work stays flat as a
  project grows (`internal/analysis/scaling_test.go`); the timing table is
  `NOMI_SCALE_TABLE=1` (`internal/scalebench/scale_test.go`) and the
  language server's is `NOMI_SCALE_LSP=1` (`internal/lsp/scale_open_test.go`,
  `scale_edit_test.go`).

A test about how a blocked program is reported blocks on a planted decline (a
call to `planted_decline`, which `irbuild.PlantDeclineForTest` makes the
builder decline), never on a real gap, which a fix would close. A known gap
is pinned in its harness's `known...Gaps` list by a reproducer, and a fix
removes the entry in the same change.

**Rotating sets.** The `...Rotating` tests check, beside their fixed
inputs, a set of inputs from a start seed that changes every UTC day. The
log names the seed; `NOMI_GEN_SEED=<n>` pins it and `NOMI_GEN_COUNT=<n>`
changes how many seeds the set holds. A failure there says it came from the
rotating set and prints a command that checks exactly that input
(`NOMI_GEN_INPUT=<name>` for a named variant). It
may be a bug that was already there and that day's inputs found, not one the
change under test made: check it on `next` before blaming the change, then fix
it or pin it as a known gap.

**CI and Windows.** CI (`.github/workflows/test.yml`) runs vet and the Go
tests, including on Windows with `core.autocrlf` off. The packages run in
the groups `scripts/test-go-packages.sh` defines, a job each on each
system, whose last group, `rest`, is every package no other job tests.
`internal/irbuild` is
a job of its own, and `cmd/nomi` is a job per part on each system: the
parts `scripts/test-cmd-nomi.sh` defines by test name, whose last part is
every test the others leave, so each test runs in exactly one part.
`scripts/check-full.sh` runs the same parts, a step each. A test that builds an
executable and runs it names it with `exe()` (`cmd/nomi/main_test.go`), since
Windows runs only a `.exe`, and a test that cannot hold on Windows skips there
with its reason. A file URI goes through `internal/fileuri`, never
`"file://" + path`.

## The Rust engine

`rust/` is the Cargo workspace of an engine built beside the Go one. Its
crate `nomi-image` holds the data model of an image and a decoder and an
encoder for it, written from `internal/ir/encode.go` and
`internal/ir/decode.go`. A change to what those write, with its new
`FormatVersion`, is made in the crate too. The crate's own tests build an
image that holds every record, and check that truncated and corrupt bytes
are errors.

Its round-trip test (`rust/nomi-image/tests/roundtrip.rs`) decodes images and
requires the encoder to give back the same bytes. It reads the committed cases
("Committed cases" below), or every image in the directory `NOMI_IMAGES` names,
which `TestIRImage_Export` wrote. Both paths are absolute:

```sh
NOMI_EXPORT_IMAGES=<empty dir> go test ./internal/vm -run '^TestIRImage_Export$' -count=1
NOMI_IMAGES=<that dir> cargo test --manifest-path rust/Cargo.toml -p nomi-image -- --nocapture
```

`cargo run --manifest-path rust/Cargo.toml -p nomi-image --bin
nomi-image-dump -- <image>` prints an image's modules and how many of each
instruction and terminator it holds.

Where the Go engine or a Go library is wrong, the Rust code copies it so the
outputs still match. `rust/go-defects.md` lists each such place with the right
behavior; a port that copies a defect adds an entry.

### The interpreter

`rust/nomi-vm` runs an image's functions over the values of `rust/nomi-rt`.
Its test `rust/nomi-vm/tests/records.rs` runs every record in the tree that
`NOMI_IMAGES` names, the one `TestIRImage_Export` wrote, and compares the
transcript and the exit status with the Go engine's. A program record runs
`main`. A report record runs its images' tests and prints the report
`nomi test` prints. Without the variable the test checks nothing and says so.

```sh
NOMI_IMAGES=<that dir> cargo test --manifest-path rust/Cargo.toml -p nomi-vm --test records -- --nocapture
```

The records run by a virtual clock, which passes only when every task waits,
so a recorded sleep takes no time. One task runs at a time, and tasks take
turns in the order they started and were woken. The Go engine gives them no
order, so a record must not depend on one. Two variables look for one that
does, or for a race in the engine:

- `NOMI_RECORDS_CLOCK=real` runs them by the machine's clock, with a worker
  thread for each core, as `nomi-engine` does.
- `NOMI_RECORDS_SHUFFLE=<seed>` picks the next task at random and cuts its turn
  to at most 50 steps. By the virtual clock the same seed gives the same run.

Both drive a program with the same loop, `Drive::pump` in
`rust/nomi-vm/src/drive.rs`. It runs what can run and never sleeps, and its
caller rests until there is more. `Session` gives that loop to a caller that
may not block, such as a page: `src/drive/tests.rs` takes a program through it
with a few steps at a time and a clock the test moves.

An image holds no locale data when its program is in every locale. The test
then reads the full data in `rust/nomi-locale/data`. `TestIRImage_Export` puts
into an image the data of the locales its program's manifest lists.

The records come from a Go test binary, whose hash seed is fixed, so the test
sets `NOMI_HASH_SEED` to the same seed when it is unset.

A record passes, is unsupported (the run met something the engine does not
implement), or is wrong. A report is unsupported when any of its tests is,
since part of a report would read as a whole one. The test prints the three
counts for each kind of record and population, the unsupported reasons by how
many records stop at each, and the first differing line of each wrong record.

`rust/nomi-vm/passing.txt` lists the records that pass. The test fails when
one of them does not, and when any record is wrong. It prints the records that
pass and are not listed. After a change that makes more pass, run it again
with `NOMI_PASSING_UPDATE=1`, which rewrites the list, and commit the list.

`cargo run --manifest-path rust/Cargo.toml -p nomi-vm --bin nomi-engine --
<record directory>` runs one record of either kind, with a worker for each
core or as many as `--workers <n>` says. It prints the transcript and exits
with the run's status. For a record the engine does not run it prints the
reason to stderr and exits 3.

The crates have two lines of `unsafe` code, each a call on macOS that no crate
has: the lock on a part of a file (`rust/nomi-host/src/files/ofd.rs`) and the
memory of the process (`rust/nomi-host/src/system/task.rs`). What else the
standard library has no call for comes from others. `signal-hook` hears signals.
`rustix` reads the machine's name, the size of a page of memory and a file
system's size, sets a file's times, sends a program a signal, and has a terminal's size and mode. `nix` has the names
of users and the network interfaces, and locks a part of a file on Linux. These
three are built on Unix systems alone. `socket2` makes a socket and has its
options. `getrandom` has the system's random bytes. `rustls`, with `ring`'s ciphers, speaks TLS. What a machine
trusts comes from `security-framework` on macOS and `rustls-native-certs`
elsewhere. `listenfd` takes the sockets that a service manager opened, on Unix
systems. `h2` speaks HTTP/2, over the messages of `http`, the octets of `bytes`
and the traits of `tokio`, whose `net`, `rt` and `time` say when a socket is
ready and a WebSocket is to ping (`rust/PARKING.md`). `wasmtime`, which
compiles with Cranelift, runs the modules of `std::wasm`. Its `cache` feature
keeps their machine code on the disk, compressed by `zstd`, which is C code.
Only `getrandom` and `h2` with its three are built for WebAssembly. After a
change to any of them, build the engine for a WASI host too:

```sh
cargo build --manifest-path rust/Cargo.toml --target wasm32-wasip1 -p nomi-vm
```

### What it does not run

Each of these is unsupported when a program reaches it:

- `std::wasm` where the engine is itself WebAssembly.
- `system.memory` on Windows, whose call for it needs `unsafe` code.
- Multipath TCP.
- On a system that is no Unix: files, the programs it starts, the mode and the
  size of a terminal, the facts about the machine and its user, and the DNS
  lookups of `std::net` but those of a host's addresses and a service's port.
  A program there has no listener or socket that a service manager opened.
- Text that is not UTF-8 in a path, a variable or a header, and a host outside
  ASCII in a request.
- What "TLS" below lists.

`rust/nomi-wasm` runs the modules of `std::wasm`. It reads a module as wazero,
the Go engine's runtime, does, and refuses a bad one in wazero's words. A few
answers still differ from Go's:

- Where only a check of a function's body, a constant expression or a segment
  finds the mistake, the text is `wasmtime`'s.
- A module that needs more than WebAssembly 2.0 is refused. wazero accepts a
  few of those, and a segment of a table that lies outside it.
- A recursion of millions of small calls that overflows wazero's stack can
  end well here, since its frames are smaller.
- The size of an instance without a memory is 0. The Go engine crashes.

`cargo test --manifest-path rust/Cargo.toml -p nomi-wasm` holds the reading,
the traps and the calls that wait for an import. The modules it runs are in
`rust/nomi-wasm/testdata`, each beside its text.

A terminal is asked about only under `nomi-engine run`, whose standard streams
are the process's own, so no record has one. The rest of `std::terminal` is
held by the unit test of `terminal.rs`.

### Debugging

`rust/nomi-vm/src/debug.rs` runs a program under a debugger. `nomi-engine debug
<image> [args]` gives it to another process, which sends requests to descriptor
3 and reads events from descriptor 4. The crate documentation of `nomi-vm` has
the protocol ("The debugger's protocol"). `nomi dap` uses it under
`NOMI_ENGINE=rust` (`internal/dap/onengine.go`).

`TestDebug_Export` (`internal/vm/debugexport_test.go`) runs a list of scripts
on the VM. A script is a program and what a user does to it: sets breakpoints,
steps, starts a call again, goes back. The test writes each program's image,
its script, and the stops, stacks and variables the VM showed.
`rust/nomi-vm/tests/debugging.rs` runs the same scripts on the Rust engine and
requires the same text. `listed` in that file holds the lines that differ,
each with what the VM shows and what the engine shows. The test reads the
committed cases, which are every script with its program's text, or the
directory its variable names. A committed script has the engine's lines at the
listed places. Both paths are absolute:

```sh
NOMI_EXPORT_DEBUG=<empty dir> go test ./internal/vm -run '^TestDebug_Export$' -count=1
NOMI_DEBUG_SCRIPTS=<that dir> cargo test --manifest-path rust/Cargo.toml -p nomi-vm --test debugging -- --nocapture
```

The test drives each script through `nomi-engine debug`.

`TestTheRustEngineHoldsTheSameConversations` runs the debug adapter's own tests
on the engine. Each is a conversation with an editor, held to the transcript the
VM is held to. `onlyOnTheVM` (`internal/dap/engine_test.go`) lists the ones that
differ, with the reason, and fails when one of them passes. Without
`NOMI_ENGINE_BIN` the test is skipped:

```sh
NOMI_ENGINE_BIN=<checkout>/rust/target/release/nomi-engine go test ./internal/dap -run '^TestTheRustEngineHoldsTheSameConversations$' -count=1 -v
```

### From the command

`NOMI_ENGINE=rust` has `nomi run` and `nomi test` run on the engine, `nomi dap`
debug on it, and `nomi build` write an executable with the engine in it. Without the variable nothing
changes. `nomi run` checks and lowers the program as it does
without it, writes the image to a file and runs `nomi-engine run <image>
[args]` with its own standard streams, environment and working directory
(`internal/rustengine`). On a Unix system the engine takes the place of the
`nomi` process, so a Ctrl-C is one signal to the program. Elsewhere it is a
child process, and `nomi` exits with its status. The engine writes what the program prints as it prints it. Where it meets
something it does not implement, it stops with `nomi-engine: unsupported: ...`
on stderr and status 3.

The binary is the one `NOMI_ENGINE_BIN` names, else the `nomi-engine` beside
`nomi`, else the one on `PATH`:

```sh
cargo build --release --manifest-path rust/Cargo.toml -p nomi-vm --bin nomi-engine
NOMI_ENGINE=rust NOMI_ENGINE_BIN=rust/target/release/nomi-engine nomi run <file>
```

`nomi-engine` has no compiler, so a program that calls `std::compiler` stops
there with `unsupported: host compiler.check`. `nomi-engine-compiler` is the
same engine with the Rust compiler in it, and `NOMI_ENGINE_BIN` can name it. It
is a binary of `nomi-compile`, since `nomi-vm` does not depend on the compiler:
the binary registers one (`nomi_host::compile_with`), and `nomi-rs` and
`nomi-dap` do the same (`rust/nomi-compile/src/compiler.rs`). `compiler.hover`
is what `nomi-hover` writes, so what a hover of the Rust language server lacks
it lacks too.

```sh
cargo build --release --manifest-path rust/Cargo.toml -p nomi-compile --bin nomi-engine-compiler
```

`nomi dap` reads the variable when an editor starts it, so it is set in the
editor's environment and not in a launch configuration. On the engine a watch,
a condition or a log message reads a variable or a field of one, and any other
expression is refused. So are a test launch with `"format": "json"`, and
debugging on a system that is not Unix.

`nomi run` refuses what the engine has no part in, in one line that names it:
`--watch`, `--web` and the flags of a page, `--profile`, and a compiled
program (`.nomic`). A program that draws is refused too. The engine prints no
colors.

On a Unix system SIGINT and SIGTERM stop a program as they do on the VM: its
scope shuts down, what its boot deferred runs, and it exits with 130 or 143. A
second one ends it at once. `std::signals` has the other signals
(`rust/nomi-vm/src/signals.rs`). `signals::tests` in `nomi-vm` sends signals to
child processes, and the VM's own tests run on the engine too:

```sh
NOMI_ENGINE=rust NOMI_ENGINE_BIN=<checkout>/rust/target/release/nomi-engine go test ./cmd/nomi -run '^TestSignals_' -count=1
```

One of them runs a built executable, which then has the engine in it. On
Windows a Ctrl-C ends the engine without a cleanup.

`nomi test` writes one image for each test file, with a manifest that names
the file and its working directory, and starts `nomi-engine test <directory>`,
which prints the report. For a file that does not load, the directory holds
the `FAIL` lines `nomi test` prints, and the report has them in the file's
place. The engine runs every case, as `--all` does, and nothing reads or
writes a stored pass. A case that meets something the engine does not
implement is reported `BLOCKED` with what it met, such as
`unsupported: host compiler.hover`, and so is one that runs past `--timeout`.
The other cases run, and the command exits with 1.

`nomi test` refuses `--line`, `--run`, `--reaching`, `--changed`, `--watch` and
`--format json`, and a run with a case the compiler could not lower, which an
image cannot hold.

`nomi build` copies the engine's binary and appends the image and the trailer
that it appends to `nomi-vm`. At its start the engine looks for that trailer at
the end of its own file (`rust/nomi-vm/src/attached.rs`). When there is one, it
runs the program as `nomi-engine run` does and every argument is the program's.
The file needs neither `nomi` nor `nomi-engine` where it runs. The image, with
the files the program embeds, is read into memory at the start.

A program that uses `std::compiler` is appended to the `nomi-engine-compiler`
beside the engine, and without one there `nomi build` says that it needs one.

`nomi build` refuses `--web`, `--no-vm` and a `--target` other than the
machine's own. `nomi build-vm` is refused whole.

On macOS the linker signs the engine's binary ad hoc, as Go's does `nomi-vm`.
The appended bytes are not under the signature. The system runs the file all the
same, and `codesign --verify` rejects it, with either engine.

`TestRustEngine_` (`cmd/nomi/engine_test.go`) holds what the command hands the
engine to what the program does in process, with the test binary standing in
for the engine. For `nomi build` a `nomi-vm` stands in, which reads the same
trailer, and the executable must be the one `nomi build` writes without the
variable.

### Numbers

`rust/nomi-num` gives Int, Decimal and Float the arithmetic and text `rt`
gives them. `TestNumExport` (`rt/numexport_test.go`) writes `rt`'s answers,
one case a line from a fixed seed. `rust/nomi-num/tests/cases.rs` requires
each to agree and prints how many did. It reads the crate's committed cases
("Committed cases" below), or the file its variable names. After changing a
number rule in `rt` or in the crate, run both:

```sh
NOMI_NUM_EXPORT=/tmp/numcases.jsonl go test ./rt -run '^TestNumExport$' -count=1
NOMI_NUM_CASES=/tmp/numcases.jsonl cargo test --manifest-path rust/Cargo.toml -p nomi-num --test cases -- --nocapture
```

A new operation needs a case in the Go test and an arm in `cases.rs`, which
fails on an operation it does not know.

### Fuzz targets

A fuzz target is a rule and the inputs that it holds the rule to. It has the
name of the Go one, and both read the saved inputs of
`rust/nomi-syntax/tests/fuzz/saved/<Target>/`, to which the package of a Go
target has a link. In each, a panic breaks the rule too.

Three take a program:

- `FuzzFormatKeepsMeaning` (`rust/nomi-format/tests/fuzz.rs`): the formatted
  text parses to the same tree, has the same comments, formats to itself, and
  gets the same errors from the checker. `GAPS` lists the known breaks, and a
  test fails for an entry that breaks nothing.
- `FuzzFrontEndAcceptsSoItLowers` (`rust/nomi-compile/tests/fuzz.rs`): a
  program that is refused has an error with a place. One that is taken has a
  type for each value and no function that is left out.
- `FuzzLoweredProgramsRun` (`rust/nomi-vm/tests/fuzz.rs`): the engine runs what
  is lowered to an end of the program's own, and a program that has to end does
  so within a number of steps. It does the same when each update makes a new
  value (`Program::copying`), and from the image that `nomi build` writes.

Four are of the language server, in `rust/nomi-lsp/tests/fuzz.rs`. An edit is a
new text of a file, then that text without a stretch of it, with a character
typed there, and with a block of its lines pasted:

- `FuzzLSPSurvivesEdits`: after each edit of a program there is an answer to
  each request, and none is of an error inside the server.
- `FuzzIncrementalMatchesFull`: after each edit of a file of a project, the
  server says of every file, and answers, what a server that starts then does.
- `FuzzOpenFromRecordMatchesFull`: so it does when a file changes, in the editor
  or on the disk, after the project's program is checked and before its other
  files are open.
- `FuzzCheckFromInterfacesMatchesFull`: the check of an edited file with the
  bodies of no other, which the server publishes first, says nothing that the
  check of the whole program does not. The Go target checks a file against the
  stored interfaces of the others. The Rust checker stores none.

Three are of other parts:

- `FuzzCachedBuildMatchesFresh` (`rust/nomi-cli/tests/fuzz.rs`): after each edit
  of a file of a project, `nomi check` and `nomi test` say the same with the
  records of earlier runs as with none, where every test runs. A record that a
  command writes, the next one reads.
- `FuzzTemplateEscaping` (`rust/nomi-vm/tests/fuzz_templates.rs`): an `Html`
  literal has the same tags and attributes whatever text is in its slots.
- `FuzzTokens` (`rust/nomi-phrase/tests/fuzz.rs`): the pieces that an editor
  colors in a message are in order, share nothing, and are whole characters.

Go's `FuzzStoredReductionsMatchTheProgram` has no Rust one. It is of the facts
that Go's language server stores for each file, and the Rust server stores none.

A target is an ordinary test. It replays the saved inputs, and then makes new
ones, each from its number: programs that a generator writes by their types,
the programs of the repository, laid out another way or with a mistake, and
edits of the projects below `tests/`. `NOMI_FUZZ` says how many it makes, 60
without it, or which, as `5000..9000`:

```sh
NOMI_FUZZ=5000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-format --test fuzz -- --nocapture
NOMI_FUZZ=5000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-compile --test fuzz -- --nocapture
NOMI_FUZZ=5000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-vm --test fuzz -- --nocapture
NOMI_FUZZ=1000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-lsp --test fuzz -- --nocapture
NOMI_FUZZ=1000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test fuzz -- --nocapture
NOMI_FUZZ=5000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-vm --test fuzz_templates -- --nocapture
NOMI_FUZZ=1000000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-phrase --test fuzz -- --nocapture
```

The release profile links slowly. `CARGO_PROFILE_RELEASE_LTO=off` and
`CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` make a build of a target quick, and
want a `CARGO_TARGET_DIR` of their own.

Each prints how many inputs came to each class. One that breaks the rule is
written to `rust/target/tmp/fuzz/<Target>/` in the form of a saved input. Made
small and moved to the saved inputs, it is replayed from then on, by the Go
target too. What the targets share is `rust/nomi-syntax/tests/fuzz/`: the
reader of saved inputs, the loop, the generators, the seeds and the projects.

A saved input names a project and a file of it by their places in a list, which
moves as `tests/` grows. So each has the name after it, as in
`uint(30) // 11-interfaces-and-impls/container_impls`. Go reads the number, and
Rust the name.

### Committed cases

The directory `cases` in a crate's `tests` holds a sample of what a Go test
exports, so that `cargo test -p <crate>` checks the crate's answers with no Go
and no variable set. The sections below name the export, and the variable that
hands a test a whole fresh one instead of the sample. The crates are `nomi-num`,
`nomi-text`, `nomi-regex`, `nomi-locale`, `nomi-phrase`, `nomi-zones`,
`nomi-crypto`, `nomi-report`, `nomi-syntax`, `nomi-format`, `nomi-host`,
`nomi-project`, `nomi-effects`, `nomi-dap`, `nomi-image`, `nomi-vm`,
`nomi-docgen`, `nomi-lsp` and `nomi-cli`.

A sample has cases of every function and kind of answer. When it was taken it
reached every region of its crate's own code that the whole export reaches, by
LLVM's coverage. "The Rust language server" below says what its own reached. Two
other parts are outside it: what reads the files an image embeds, which
`nomi-image`'s unit tests hold, and a few lines of `nomi-effects`' walk that
only an image of std's own tests or of a program of several files reaches. The
cases that show a defect [`rust/go-defects.md`](../../rust/go-defects.md) lists
were left out, as far as their text tells: the test of such an answer is written
with its fix.

A case is a line of JSON as the export has it, but a text is written as it is
where the export has base64 or hexadecimal: `'zażółć\n'`, in single quotes, with
the escapes `\n`, `\r`, `\t`, `\'`, `\\`, `\u{41}`, and `\xff` for a byte that is
no part of UTF-8 (`rust/nomi-text/tests/json/mod.rs` reads it). To add a case,
write its line. A test that fails prints the case, what the crate answered and
what the file has. The answers over locale data come from CLDR and those over
time zones from their database, so a new version of either changes some.

Where a change to the standard library or to its data is meant to change
answers, write the crate's cases again and read the diff:

```sh
NOMI_CASES_WRITE=1 cargo test --release --manifest-path rust/Cargo.toml -p <crate>
```

It rewrites each answer that differs with the crate's own and leaves every
other line as it is. It does not run while a variable names other cases. For
`nomi-image` it compiles each program again, and the images are what
`nomi-effects`' walks are of, so that crate comes after it.
`nomi-docgen` takes the modules of std that were edited since as they are now.
What `nomi-lsp`'s `not_yet.txt` has, and a `defect` of `nomi-cli`'s
`commands.txt`, are what the crate does not answer, and are written by hand.

The lexer's, the parser's and the formatter's cases are texts with their
answers, in `texts.txt` (`rust/nomi-syntax/tests/sources/mod.rs` describes it).
Beside it, `files.txt` holds digests of a text and of its answers, for the
repository's own files and Markdown blocks, with no copy of the text. A text
that was edited since has another digest, and is counted and left out. The
write mode changes the answers of the texts it finds and adds no line, so what
holds a crate for good is `texts.txt`.

The cases of commands, sessions, requests, pages and the language server have
the form of `texts.txt` too. An answer there is what the Rust command says. Go
gave each of them, but for the ones where the list of differences beside the
test, or `rust/go-defects.md`, says that Go is wrong.

### Text

The crate `nomi-text` holds the text operations of `rt`: grapheme clusters,
codepoints, normal forms, string literals, the string diff and the string
hash. Its Unicode tables (`rust/nomi-text/src/tables.rs`) are written by
`TestTextTables` from Go's `unicode` package, uniseg and
`golang.org/x/text/unicode/norm`. Write them again after a new Go toolchain or
a new version of either module. `TestHostExport` ("Host functions" below) holds
the normal forms to Go's. Its differential test
(`rust/nomi-text/tests/differential.rs`) requires the answers `TestTextExport`
recorded from the Go functions, and prints how many cases it checked. A change
to one of those functions is made in the crate too. It reads the committed
cases, or those its variable names. Every path is absolute:

```sh
NOMI_TEXT_TABLES=<checkout>/rust/nomi-text/src/tables.rs go test ./rt -run '^TestTextTables$' -count=1
NOMI_TEXT_EXPORT=<file> go test ./rt -run '^TestTextExport$' -count=1 -v
NOMI_TEXT_CASES=<that file> cargo test --manifest-path rust/Cargo.toml -p nomi-text -- --nocapture
```

### Host functions

The crate `nomi-host` answers std's host functions. `TestHostExport`
(`internal/stdlibadapters/hostexport_test.go`) calls each pure one through the
adapter the Go engine calls, over edge cases and arguments from a fixed seed, and
writes one case a line. It takes the functions from the binding table by the
names in `hostPrefixes`, which is the list of modules the crate covers, and
logs each one it leaves out with the reason: a type no case can hold, an
effect, or what `hostLeftOut` says. The recorded programs of "The interpreter"
hold those with an effect. The functions of "Cryptography and compression"
below are called with its cases, short ones, that have one answer. No recorded
program starts one of the operating
system's or asks for a directory of the user's, so the unit tests of
`processes.rs` and `system.rs` hold those functions. An argument no text can hold, such as a Regex, is
written as the call that makes it, and an answer that is one as what a
function of its type says of it (`hosthandle_test.go`). The file's first line
is the locale data the functions read. The cases of the functions over a
locale are a sample (`hostlocale_test.go`), since "Locales" below holds what
they do.
`rust/nomi-host/tests/cases.rs` requires every answer and every fault's text
to agree, and prints how many cases it checked. It fails on a function the
crate does not have. A Go String can hold bytes that are not UTF-8, as the
path of the URL `/%ff` does, and a String of the Rust engine cannot. Where the
Go function answers one, the test requires the crate's to refuse the call as
unsupported, and it prints how many cases that is. Each of these tests reads
the committed cases, or the file its variable names.

The functions that read a time zone's rules are called at the changes of
zones, around readings a zone skips or shows twice, and with malformed names
and texts (`zoneCases`, `internal/stdlibadapters/zoneexport_test.go`). Go
looks for a zone in the machine's database before the one it embeds, and the
crate has only the embedded one, so the export sets `ZONEINFO` to the
toolchain's copy, which Go reads first. It leaves out the names only the
machine's database has, and logs how many cases that is. On macOS these are
the names in another case, such as `america/new_york`, since file names there
ignore case.

The crate's tables are generated from Go. `TestHostTables` writes
`rust/nomi-host/src/tables.rs`, with the case mappings and the tables of
segments and widths, from the `unicode` package and uniseg.
`TestHostTextTables` writes
`rust/nomi-host/src/text_tables.rs`, with the case mappings, the letters and
digits, and the names HTML and XML have, from `unicode`, `html`,
`encoding/xml` and `internal/stdstrings`. Write both again after a new Go
toolchain or a new version of one of those modules. Every path is absolute:

```sh
NOMI_HOST_TABLES=<checkout>/rust/nomi-host/src/tables.rs go test ./rt -run '^TestHostTables$' -count=1
NOMI_HOST_TEXT_TABLES=<checkout>/rust/nomi-host/src/text_tables.rs go test ./internal/stdlibadapters -run '^TestHostTextTables$' -count=1
NOMI_HOST_EXPORT=<file> go test ./internal/stdlibadapters -run '^TestHostExport$' -count=1 -v
NOMI_HOST_CASES=<that file> cargo test --manifest-path rust/Cargo.toml -p nomi-host -- --nocapture
NOMI_FS_EXPORT=<file> go test ./internal/stdlibadapters -run '^TestFsExport$' -count=1 -v
NOMI_FS_CASES=<that file> cargo test --manifest-path rust/Cargo.toml -p nomi-host -- --nocapture
```

`TestFsExport` (`internal/stdlibadapters/fsexport_test.go`) writes scripts of
about 250 file operations each, with what each operation answered. A third run
on the disk, a third on a sandbox of `std::fs::testing`, and a third on a
directory of the disk that `fs.within` confines them to, with paths and links
that lead out of it. The unit tests of `rust/nomi-host/src/files/beneath.rs`
and `disk.rs` hold what no script can, such as a link that takes a name's place
while a path is looked up, or a lock that another thread lets go of. The Rust
test runs them in order, each script in a directory or a sandbox of its own,
and stops a script at its first difference. A script ends with all that its
file system holds. Between them they call every function of `fs/host` and
`io.File` but `disk_usage`, lock one file through several handles, read on in a
file that grew after its reader met the end, and see every kind of `io.Error`. The Go test's doc comment says how a script is written and
what is left out of it because it differs from run to run.

Write the cases on an arm64 machine. Go's `math` package rounds some results
differently on amd64, and `math.rs` and `trig.rs` in `rust/nomi-num/src` give
the arm64 results on every machine.

### TLS

`rust/nomi-crypto/tests/certificates.rs` holds the reading and checking of
certificates to Go's `crypto/x509`, whose answers
`rust/nomi-crypto/tests/certificates/generate.go` writes. The unit tests of
`rust/nomi-host/src/tls` run both ends of a handshake over a pipe, and the
recorded programs of std::http and std::tls run on the engine like the others.

These differ from Go, whose engine uses `crypto/tls`:

- TLS 1.0 and 1.1 are unsupported when nothing newer is allowed, and are left
  out otherwise. So are the cipher suites with CBC, 3DES, RC4 or the key
  exchange of RSA, and the curves but X25519, P-256 and P-384. The key
  exchanges with ML-KEM are not offered, so the curve two sides agree on is
  `X25519` where Go's is `X25519MlKem768`.
- A certificate's own key of P-521 is unsupported, and so is one of RSA that
  `ring` finds too short. The peer's certificate has to be one of version 3
  whose key and signature `ring` checks.
- A server chooses among the suites in one order. Go puts ChaCha20 first for a
  client that does. A client of TLS 1.2 also sends the number `0xff`, which
  its server's `ClientHello.cipher_suites` shows.
- Renegotiation never happens. Go allows it to a client that asks for it.
- When a `verify` of either side refuses a connection of TLS 1.3, the peer
  finds it closed. With Go it reads the alert `bad certificate`.
- A server over a pipe does not wait for the client to read its session
  tickets. With Go it does, and a client that writes first waits for ever.
- What a program reads comes in other pieces. Go's first records are short.
- A few texts of a failed handshake are rustls's: a message out of order, and
  a field that breaks a rule of the protocol. They follow `tls: `, as Go's do.
- A name constraint or a policy of a certificate authority is unsupported, and
  so is a client's certificate checked against the roots of macOS. On Windows
  the roots are read from the system's list, where Go asks Windows itself.

### Test reports

The crate `nomi-report` prints what `nomi test` prints: a line for each test,
the block under a failed one, and the `test result:` line. It takes each
value as text already rendered, and holds no Nomi value. `TestReportExport`
(`rt/reportexport_test.go`) hands the Go reporter hand-picked runs and runs
from a fixed seed, and writes each run with what the reporter printed, with
color off and on. `rust/nomi-report/tests/differential.rs` requires the same
bytes, and prints how many cases it checked. A change to the text report, or
to the rules in `rt/assertion.go` and `rt/assertable.go`, is made in the crate
too. The test reads the committed cases, or those its variable names. Both
paths are absolute:

```sh
NOMI_REPORT_EXPORT=<file> go test ./rt -run '^TestReportExport$' -count=1 -v
NOMI_REPORT_CASES=<that file> cargo test --manifest-path rust/Cargo.toml -p nomi-report -- --nocapture
```

The crate does not write the JSON report. It highlights source in a colored
report with the function that its caller gives it, and the cases have none.

### Time zones

The crate `nomi-zones` holds the time zones' rules, and the dates and times
that `nomi-host` answers std's calendar functions with. Its database
(`rust/nomi-zones/src/zones.bin`) is the one Go's `time/tzdata` embeds, which
`TestZoneTables` (`internal/stdlibadapters/zoneexport_test.go`) writes from the
toolchain's copy of it. Write it again after a new Go toolchain.
The cases of "Host functions" above hold the functions of `DateTime` to Go's.
`TestZoneExport` writes what no host function answers: every name of the
database, and a zone's abbreviation, offset and daylight saving flag on both
sides of each of its changes. `rust/nomi-zones/tests/cases.rs` requires every
answer to agree, and prints how many cases it checked. It reads the committed
cases, which name every zone, or those its variable names. Every path is
absolute:

```sh
NOMI_ZONE_TABLES=<checkout>/rust/nomi-zones/src/zones.bin go test ./internal/stdlibadapters -run '^TestZoneTables$' -count=1
NOMI_ZONE_EXPORT=<file> go test ./internal/stdlibadapters -run '^TestZoneExport$' -count=1 -v
NOMI_ZONE_CASES=<that file> cargo test --manifest-path rust/Cargo.toml -p nomi-zones -- --nocapture
```

### Locales

The crate `nomi-locale` answers the host functions of `std::locale`, those
of `std::currency` that read ISO 4217, and every one that reads the program's
locale data except `std::phrase`'s: numbers, money, plural categories, lists,
dates, lengths of time and collation. For tags it is a port of the parts of
`golang.org/x/text/language` that `internal/stdlocale` calls. The tables of
tags (`rust/nomi-locale/src/tables.rs`) are written by `TestLocaleTables` (`internal/stdlocale/localetables_test.go`) from
the version of `golang.org/x/text` that `go.mod` requires. Write them again
after a new version. The program's locales and all that is written or compared
as one of them are in no table: the crate reads them from the CLDR bundle of
the program's image, so a change to the bundle's format (`internal/cldrdata`)
is made in `rust/nomi-locale/src/data.rs` too, and one to a collation table's
(`internal/collation/encode.go`) in `collation.rs` beside it.

`TestLocaleExport` (`internal/stdlocale/localeexport_test.go`) writes what the
Go host functions answer for every subtag, CLDR's locales, hand-picked tags and
tags from a fixed seed, and what those over locale data answer in every locale
of the full data and in programs that carry less (`formatexport_test.go`). It
fails when one of the functions has no case. `rust/nomi-locale/tests/cases.rs`
requires every answer to agree, and prints how many cases of each function it
checked. A change to `internal/stdlocale`, `internal/stdformat`,
`internal/stdplural` or `internal/collation` is made in the crate too. The test
reads the committed cases, or those its variable names. A committed case names
its program's locales, and the test takes their data from
`rust/nomi-locale/data` (`rust/nomi-locale/tests/programs/mod.rs`). Every path
is absolute:

```sh
NOMI_LOCALE_TABLES=<checkout>/rust/nomi-locale/src/tables.rs go test ./internal/stdlocale -run '^TestLocaleTables$' -count=1
NOMI_LOCALE_EXPORT=<file> go test ./internal/stdlocale -run '^TestLocaleExport$' -count=1 -v
NOMI_LOCALE_CASES=<that file> cargo test --release --manifest-path rust/Cargo.toml -p nomi-locale -- --nocapture
```

The crate `nomi-cldr` writes that data from CLDR's files, which are in
`rust/nomi-cldr/data`. Its crate doc has the command that writes the data and
the steps for a new release. `the_data_is_what_the_sources_give`
(`rust/nomi-cldr/tests/data.rs`) fails while the data is not what the files
give. The other tests there hold the data to them through what reads it: each
of CLDR's sample numbers selects its plural category, and each locale resolves
to its own records. `rust/nomi-cldr/tests/collation.rs` runs CLDR's conformance
tests over the root collation. `rust/nomi-cldr/tests/icu.rs` compares every
collation type with ICU on macOS in about four minutes, which a new release of
CLDR needs once:

```sh
cc -O1 -o <file> rust/nomi-cldr/tests/icuoracle.c -licucore
NOMI_ICU_ORACLE=<that file> cargo test --release --manifest-path rust/Cargo.toml -p nomi-cldr --test icu -- --nocapture
```

### Regex

The crate `nomi-regex` compiles and matches std's regular expressions. It
parses a pattern as Go's `regexp/syntax` does, hands what it read to the
`regex` crate, and steps from match to match as Go does. `TestRegexExport`
(`internal/stdstrings/regexexport_test.go`) writes what the functions behind
`Regex` and `String.captures` answer: for each form of the syntax and each
kind of error, for every pattern written in the repository's Nomi sources and
documents, at each limit on a pattern's size and depth, for every Unicode
class and pair of cases, and for patterns made at random from a fixed seed.
`rust/nomi-regex/tests/differential.rs` requires every answer and every
error's text to agree, but for the differences its `KNOWN` lists, and prints how
many cases of each function it checked. It fails when a listed difference no
longer occurs. A difference goes on the list only when closing it would mean
matching without the `regex` crate, or copying a crash. The test reads the
committed cases, which have none of the listed differences, or those its
variable names. A text that is not UTF-8 has no case, since no String of the
Rust engine holds one.

The classes and the case orbits (`rust/nomi-regex/src/tables.rs`) are written
by `TestRegexTables` from Go's `unicode` package. Write them again after a new
Go toolchain, and compare Go's `regexp/syntax/parse.go` with the parser in
`rust/nomi-regex/src/parse.rs`. Every path is absolute:

```sh
NOMI_REGEX_TABLES=<checkout>/rust/nomi-regex/src/tables.rs go test ./internal/stdstrings -run '^TestRegexTables$' -count=1
NOMI_REGEX_EXPORT=<file> go test ./internal/stdstrings -run '^TestRegexExport$' -count=1 -v
NOMI_REGEX_CASES=<that file> cargo test --release --manifest-path rust/Cargo.toml -p nomi-regex -- --nocapture
```

Each of the last two takes a minute or so.

### Phrases

The crate `nomi-phrase` answers the host functions of `std::phrase::format`:
it writes a phrase and a noun in a locale, and checks a catalog loaded while a
program runs. It does the work of `internal/mf2`, `internal/catalog`,
`internal/catalogcheck` and `internal/stdphraseformat`, without what only the
compiler and the editors use: the position of a problem, its hint, and any
problem of an entry after the first. `nomi-locale` writes the numbers, amounts
and dates and picks the plural categories. A change to one of those packages
that a running program can see is made in the crate too.

`TestPhraseExport` (`internal/stdphraseformat/phraseexport_test.go`) writes what
the Go functions answer: for each form of the message syntax and of a catalog,
and texts a change or two away from each; for each function with each kind of
value and each option; for the messages and catalogs written in the
repository's sources, tests and documents; and for numbers, dates, nouns and
plural variants over a spread of locales, with the plural rules, genders and
cases of every locale. `rust/nomi-phrase/tests/cases.rs` requires every answer
and every reason's text to agree, and prints how many cases of each function it
checked. It reads the committed cases, or those its variable names.

The languages' English names (`rust/nomi-phrase/src/names.rs`) are written by
`TestLanguageNamesTable` from `internal/catalogcheck/langnames.go`. Write them
again when that file changes. Every path is absolute:

```sh
NOMI_PHRASE_TABLES=<checkout>/rust/nomi-phrase/src/names.rs go test ./internal/catalogcheck -run '^TestLanguageNamesTable$' -count=1
NOMI_PHRASE_EXPORT=<file> go test ./internal/stdphraseformat -run '^TestPhraseExport$' -count=1 -v
NOMI_PHRASE_CASES=<that file> cargo test --release --manifest-path rust/Cargo.toml -p nomi-phrase -- --nocapture
```

### The compiler's exports

`TestCheckExport` (`vmhost/checkexport_test.go`) writes what the Go checker and
IR builder answer for every program the repository holds: std's modules, the
tracked `.nomi` files, the spec's and the tour's blocks, and the programs Go
tests hold as strings, about half of which are rejected. A checker or a builder
in Rust is compared with it a part at a time, since each part of a program is a
file of its own: the diagnostics in order, the declarations, what each name
means and each expression's type, the checker's records for the builder, the
checked syntax tree, and the lowered functions, one by one, with their
temporaries and blocks renumbered. Rows name a node by its file, bytes and
type. The `README.md` it writes gives every format, and `index.json` the counts.
A std module an image links and no file holds fails the test, as does a type or
an instruction part it cannot spell.

```sh
NOMI_CHECK_EXPORT=<empty dir> go test ./vmhost -run '^TestCheckExport$' -count=1 -v -timeout 30m
```

It takes about a minute and writes 1.4 GB. Two runs give the same tree.

### Syntax

The crate `nomi-syntax` holds the lexer, the tree and the parser.
`TestSyntaxExport` (`internal/parser/syntax_export_test.go`) writes, for each
input, the tokens, the trees and the errors the Go front end answers, from
`ParseFile`, `ParseAll` and `ParseResilient`. The inputs are every tracked
`.nomi` file, the code blocks of the spec and the tour's pages, the saved
inputs of the fuzz targets, and the string literals in the lexer's and the
parser's tests, which are most of the malformed ones. It writes the trees by
reflection, so a new node type or field is in them at once.

`rust/nomi-syntax/tests/differential.rs` requires the same tokens, trees and
errors, with hints and fixes. It also holds the crate's node types to the
structs `internal/ast` declares, field by field. A field only a later stage
fills in is listed there in `LEFT_OUT`, and such a type in `NOT_HERE`. It
prints how many inputs it compared, and the first difference of each of the
first ten that differ. It reads the committed cases, or the directory its
variable names. Only that directory holds the structs of `internal/ast`, so
without it the node types are compared with nothing. A change to the lexer, the
parser or a node type is made in the crate too. Both paths are absolute:

```sh
NOMI_SYNTAX_EXPORT=<empty dir> go test ./internal/parser -run '^TestSyntaxExport$' -count=1 -v
NOMI_SYNTAX_CASES=<that dir> cargo test --release --manifest-path rust/Cargo.toml -p nomi-syntax --test differential -- --nocapture
```

### Formatter

The crate `nomi-format` is `nomi fmt` over the tree of `nomi-syntax`.
`TestFormatExport` (`internal/format/format_export_test.go`) writes what the
Go formatter answers for each input: the formatted text, or the error of a text
that does not parse. The inputs are every tracked `.nomi` file, the code blocks
of the spec and the tour's pages, the string literals in the formatter's tests,
and each file again after each of five disturbances: without its indentation,
with more blank lines, on as few lines as it parses on, with line breaks
between tokens, and with comments between tokens. Where a second format in Go
changes the text again, that text is written too.

`rust/nomi-format/tests/differential.rs` requires the same bytes from the first
and the second format. It prints how many inputs of each kind it compared, and
the first line that differs for each of the first forty that do. It reads the
committed cases, or the directory its variable names. A formatted file has no
case: `a_tracked_file_is_formatted` requires every tracked `.nomi` file to stay
as it is, but for those the test's `UNFORMATTED` lists. A change to the
formatter is made in the crate too. Both paths are absolute:

```sh
NOMI_FORMAT_EXPORT=<empty dir> go test ./internal/format -run '^TestFormatExport$' -count=1 -v
NOMI_FORMAT_CASES=<that dir> cargo test --release --manifest-path rust/Cargo.toml -p nomi-format --test differential -- --nocapture
```

### The checker

The crate `nomi-check` holds the checker: names, imports, declarations, bodies,
the records a builder reads, and most of the errors, warnings and hints, with
what each looks like when `nomi check` prints it. Its design is in its crate doc.
`rust/nomi-check/tests/std` compares it with the tree `TestCheckExport` writes
(`vmhost/checkexport_test.go`), whose `README.md` describes each file.

`std_agrees_with_go` requires every name, type, function, `once` and impl row
of std's modules and of the prelude to be the same. `NOMI_CHECK_SHOW=<file>`
writes the differing rows of both sides to that file. The `program` and
`ImportedPaths` rows are not compared.

`std_bodies_agree_with_go` does the same for what is inside std's bodies: each
name a body defines, what each use of a name stands for, and the type of each
expression. The rows that differ are listed in
`rust/nomi-check/tests/std/bodies.txt`, most of them in impls that the Go
checker writes as syntax and the crate does not. `NOMI_CHECK_SHOW_BODIES=<file>`
writes the differing rows.

`std_elaboration_agrees_with_go` compares the records for the builder, one table
at a time, with the Go checker's: each call's callee, instance and arguments,
each operator's impl, each conversion, and so on. A row is keyed by its table
and its node. `rust/nomi-check/tests/std/elaboration.txt` says of each table how
many rows disagree in each file, and `program_elaboration.txt` beside it the
same for the other programs both sides accept. The crate writes no syntax for a
derived impl, an `option_from`, a phrase, a noun or an `embed`, so what Go
records inside the syntax it writes for one is left out by rule: a row whose
node is under something the checker made. So is a row the crate has beyond Go's
that only repeats what another row says (`Recorded::implied`). The tables
compared are those
in the test's `TABLES`, which the Go builder reads. `NOMI_CHECK_SHOW_ELABORATION=<file>`
writes the differing rows.

`programs_agree_with_go` checks every other program of the export and
requires Go's errors, warnings and hints with the same text and position, in
the same order. A catalog's errors are compared with the others. The kinds the
crate never reports are listed in
`rust/nomi-check/tests/std/unported.txt`, and are left out. Each other error
that one side alone reports is listed in `rust/nomi-check/tests/std/programs.txt`.
`details.txt` counts, for the errors that do agree, where one side ends, codes,
grades, gives arguments, hints, a fix or a related place otherwise, or prints
something else (`shown`), and
`NOMI_CHECK_SHOW_DETAILS=<file>` writes both sides of each. `given.txt` lists
what differs in what a `phrase`, a `noun`, an `embed` and a `host fn` stand
for, which the export has in `given.jsonl`.
The test skips a program that Go's parser refuses, and one whose files find
each other through a package. `NOMI_CHECK_SHOW_PROGRAMS=<file>` writes every
difference, those of the unported kinds too.

`places_agree_with_go` (`editor.rs`) asks `nomi-query` what an editor asks: the
names in scope at a sample of each file's tokens, what the name there stands for,
the type of a local as the file writes it, and what a punned label names beside
its value. It covers the programs the parser refuses too, with the errors the
language server reports in them. The rows that differ are in
`rust/nomi-check/tests/std/editor.txt`, where those with one of the known causes
are counted.

The lists are held exactly: a test fails when a listed row starts to
agree and when another stops. Both fixes are a run with `NOMI_CHECK_WRITE=1`,
which writes the lists again.

The export takes from the Go tests only the programs whose whole source is one
string. `vmhost/testdata/checkexport_programs.txt` holds programs for the forms
none of those has, and is where to add one. A program of several files has a
`// FILE:` line before each, which may be its `nomi.toml` or a catalog.
`NOMI_CHECK_EXPORT_ONLY=<regexp>`
exports the programs whose name it matches.

`no_cut_text_panics` (`hunt.rs`) needs no export. It cuts one tracked Nomi file
in five at up to 40 of its tokens, checks each text and asks `nomi-query` about its
end, and fails on a panic. A text that overflows the stack ends the test
process, and the thread it names is `<file>:<bytes>`, the text to cut again. The
sample is the same in every run. Beside it, `broken.rs` holds what is said of a
file with syntax errors, and texts that nest 20,000 deep.

A change to scopes, imports, derives, impls, or the types of declarations and
expressions, what the checker records for a builder, or an error's text or place
is made in the crate too. Without the variable these tests check nothing and
say so. Both paths are absolute:

```sh
NOMI_CHECK_EXPORT=<empty dir> go test ./vmhost -run '^TestCheckExport$' -count=1 -timeout 30m
NOMI_CHECK_CASES=<that dir> cargo test --release --manifest-path rust/Cargo.toml -p nomi-check --test std -- --nocapture
```

### The language server

`TestLSPExport` (`internal/lsp/lspexport_test.go`) writes what the Go language
server answers, so that the Rust one can be compared with it answer by answer. The `README.md` it writes describes every file and field, and
`index.json` counts each program's rows.

The programs are every tracked `.nomi` file and the project each is in, the
states in which the tests of `internal/lsp` and `internal/completion` ask a
question, texts cut off and typed again at fixed places, and one generated
project before, after and without each kind of edit. The questions go to the
handlers once a program is checked and lowered. Two runs over one source tree
write the same bytes.

A test of `internal/lsp` asks a handler through `ask`, opens a text through
`openText` or an `rpcClient`, and lexes one through `lexText`. A test of
`internal/completion` takes the cursor mark out of its source with `splitMark`.
The export runs those tests with `NOMI_LSP_QUESTIONS` naming a directory, where
each of these then writes its question down. A new test that uses them is in
the export with nothing more to do. `exportSkip` names the tests it leaves out.

A whole export is 565 MB. It takes two hours of processor time, 20 to 30
minutes on 12 cores, most of it hovers in the largest std modules.

`NOMI_LSP_EXPORT_ONLY` keeps the programs whose id matches a regular
expression. `quick` keeps the snippets, five directories of `tests/` and three
std modules, for a change's own check: 1,917 programs in about 90 seconds. The
path is absolute:

```sh
NOMI_LSP_EXPORT=<empty dir> go test ./internal/lsp -run '^TestLSPExport$' -count=1 -v -timeout 60m
NOMI_LSP_EXPORT=<empty dir> NOMI_LSP_EXPORT_ONLY=quick go test ./internal/lsp -run '^TestLSPExport$' -count=1 -v
```

### The Rust language server

The crate `nomi-lsp` holds the language server. Its design is in its crate doc.
It publishes diagnostics and answers for outlines, workspace symbols, lenses,
links and formatting. It leads to definitions, types and implementations, finds
references, highlights and calls, and renames names and files. It shows hovers
and the signature of a call, whose text the crate `nomi-hover` writes without
knowing the protocol, and completes a text with the items of the crate
`nomi-complete`, which does not know it either, and which completes a manifest
and a catalog too. It gives each name its semantic token, and an editor the
hints between the code and the names to look up beside it while a program is
paused. It offers the fixes of a diagnostic, changes of the code at a place and
of a file's imports. A manifest and a catalog have diagnostics, hovers and
fixes of their own, a manifest the references of a name in its lists, and a
catalog semantic tokens. It says what it answers when it starts, and an editor
asks for nothing else.

`rust/nomi-lsp/tests/session/` holds the server to what comes between requests:
sequences of edits, opens, closes and files that something else writes. `Session`
in `main.rs` is the editor. Most sessions run the binary over its standard
streams. `Session::here` has the server in the test's process, for what is said
once it has nothing left to do and for a request that does not wait. A test
waits for a message, and never for a time. `edits`, `disk`, `manifests`,
`lowered`, `std_files` and `protocol` each hold one part.

`rust/nomi-lsp/tests/cases/questions.txt` has programs, each with questions and
what the server says to them, and `the_answers_are_those_of_the_cases`
(`rust/nomi-lsp/tests/export/cases.rs`) requires those answers with no Go. The
module's doc has the form. Most of the programs are the small ones that the Go
server's tests ask about, and each of those tests that asks one thing of one text
has some. The others were taken from a whole export by the kind of
question, by the reason for which an answer is another than Go's, and until they
reached all but some thirty of the regions of `nomi-lsp`, `nomi-hover`,
`nomi-complete` and `nomi-query` that the export's `snippets`, `edits`, `broken`
and `projects` reach. A program named `broken` or `projects` is one of the
export's, cut down to what its question needs. `not_yet.txt` beside it has the
questions that the server does not answer as Go's rightly does, and the test
`what_is_not_yet_answered_is_still_not` fails when one gets its answer. An answer
has the documentation, the names and the places of std's declarations, so a change
of std changes some.

`NOMI_LSP_CASES` names a `TestLSPExport` tree to compare with instead.
`rust/nomi-lsp/tests/export/` opens each of its programs in a server and asks every
question the server takes, once the server has lowered the open files and has
nothing left to do. `rust/nomi-lsp/tests/differs.txt` lists the reasons for which
an answer is another than Go's, by the kind of question. The test finds the reason
of each row that differs, and fails when the list has not got it. When the export
is whole, it fails too when a listed reason has no row, and `NOMI_LSP_UPDATE=1`
writes the list. It prints how many rows each reason has.
`NOMI_LSP_SHOW=1` prints both answers of a row whose reason is not
known, and `NOMI_LSP_SHOW=places` those of the requests about a place.
`NOMI_LSP_SHOW=hover` prints those of one kind, a reason in place of a kind
prints the rows that have it, and
`NOMI_LSP_KINDS=hover,signature` asks the rows of those kinds alone. For
`completion` it prints the items that only one server has, and for `resolve`
both documentations. The kind `code_action` compares what each request is
offered, and `applied_edits` applies every action it gets: the text it leaves
must parse, as a manifest or a catalog where it is one, and a fix must leave a
program without the diagnostic of the checker's that it is for. The items of a
list are compared as a set first, and then in their order. Those in a manifest
or a catalog have no order in an export.

The parser's errors are held this way too. What the checker reports is only
counted: "The checker" above holds it. The export must be of the same source
tree, and the test says when it is not. The path is absolute:

```sh
NOMI_LSP_CASES=<that dir> cargo test --release --manifest-path rust/Cargo.toml -p nomi-lsp --test export -- --nocapture
```

`NOMI_LSP_ONLY` names the parts of the export to run, with a comma between
them: a set, or a directory below one, as in `edits,files/lib/sql`. Without it
the test runs everything. It prints how long each set took and which sessions
took the longest. A set holds what a change to these modules can move:

| Set | Time | What it asks | Run it for a change to |
|---|---|---|---|
| `broken` | 9 s | A file at each stage of being typed | `document`, `diagnostics`, `position`, the parser |
| `edits` | 2 s | A project of which three files are open | `checker`, `view`, `reading`, `library` |
| `snippets` | 11 s | What the Go server's tests ask, in small programs | A module that answers a request: `definition`, `references`, `rename`, `calls`, `hover`, `completion` and the like; `nomi-query`, `nomi-hover`, `nomi-complete` |
| `projects` | 33 s | A whole project, its manifest and its catalogs | `index`, `file_rename`, `links`, `uri`, `library` |
| `files/<directory>` | 37 s for `lib` | Every name of the repository's own files there | `symbols`, `lenses`, `references`, `view`; `nomi-query`, `nomi-hover` and the checker |

`rust/nomi-lsp/tests/early.rs` holds what the server says of an edited file
before it has checked the program. It removes a line from files of the
repository and requires that everything said early is also said of the whole
program. A plain run takes about 24 edits. `NOMI_LSP_EARLY=1` takes all 1,100,
in half a minute, and is for a change to `diagnostics::needs_others` or a new
kind of problem. `--nocapture` prints which codes were left for the whole
check.

`what_an_edit_costs` measures the time from an edit to its diagnostics in a
generated project, first those of the edited file and then those of its whole
program, to its semantic tokens, and to what its lowered program says, which
begins 400 ms after the last edit. It prints the times and the server's memory and holds them to nothing:

```sh
NOMI_GENPROJECT_DIR=<empty dir> NOMI_GENPROJECT_LINES=50000 go test ./internal/projectgen -run '^TestWriteGeneratedProject$' -count=1 -v
NOMI_LSP_PROJECT=<that dir> cargo test --release --manifest-path rust/Cargo.toml -p nomi-lsp --test session what_an_edit_costs -- --nocapture
```

### The Rust debug adapter

The crate `nomi-dap` is the debug adapter with no Go. Its design is in its crate
doc. The tests of `internal/dap` write each conversation that they have with the
Go adapter to `NOMI_EXPORT_DAP`, with what is typed in the program's terminal
(`internal/dap/export_test.go` has the form).
`rust/nomi-dap/tests/conversations.rs` holds each one with the `nomi-dap` binary
and requires the same answers and events. `rust/nomi-dap/tests/differs.txt`
lists each step that comes out otherwise, and why, and the test fails when
another step does or a listed one does not. `NOMI_DAP_BOTH=1` prints what both
adapters say at a step that differs.

The committed cases are the Go side of every conversation, and their programs
are in `rust/nomi-dap/tests/testdata/`. In them `$HERE` stands for
`rust/nomi-dap/tests` and `$ROOT` for the checkout. The write mode ("Committed
cases" above) leaves a listed step as it is. A fresh export holds this
checkout's paths. All paths are absolute:

```sh
NOMI_EXPORT_DAP=<empty dir> go test ./internal/dap -run '^Test(Session|Travel|FunctionBreakpoints|StepInTargets|Locations)_' -count=1
NOMI_DAP_CONVERSATIONS=<that dir> cargo test --release --manifest-path rust/Cargo.toml -p nomi-dap -- --nocapture
```

### The Rust server for coding agents

The crate `nomi-mcp` is `nomi mcp` with no Go. Its design is in its crate doc.
`TestMCPExport` (`internal/mcp/export_test.go`) writes a small project, asks Go's
server for the list of tools and calls each tool on it, and keeps each request
with its answer. `rust/nomi-cli/tests/mcp/main.rs` sends such a conversation to
`nomi-rs mcp`. `rust/nomi-cli/tests/cases/mcp.txt` has one, which needs no Go: the
files of a project, the edits between requests, and each request with its answer,
where `<project>` is the project's directory. The answers to the requests for
what a code means are texts of the crate, so few of those are in it. The answers
name std's declarations, so a change of std changes some.

`NOMI_MCP_STEPS` holds the server to Go's whole export instead. `differs.txt`
beside the test lists each request that has another answer than Go's, and why. The
test fails when another request has one or a listed one has not. `NOMI_MCP_BOTH=1`
prints both answers of a request that differs.

The answers of Go's hold the paths of the project, so that comparison writes it at
the same place. Both paths are absolute:

```sh
NOMI_EXPORT_MCP=<empty dir> go test ./internal/mcp -run '^TestMCPExport$' -count=1
NOMI_MCP_STEPS=<that dir> cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test mcp -- --nocapture
```

What a code of a diagnostic means is in `rust/nomi-mcp/src/explanations.txt`,
which has Go's texts (`internal/mcp/explain.go`). The export asks for each, so a
text that only one of the two has is a difference. `every_code_is_explained`
(`rust/nomi-mcp/tests/explanations.rs`) fails when the Rust checker or parser has
a code with none, but for the three of the hints that `nomi check --hints` adds.

### The Rust page generator

The crate `nomi-docgen` writes what `cmd/nomi-docgen` writes, with the same modes.
`rust/nomi-docgen/tests/pages.rs` compares the Examples section and the cheat
sheet's page with those in the repository. The other files are not in it. For them
`rust/nomi-docgen/tests/cases/pages.txt` has a small set of documents, cut from
those of `docs`, with the pages of each, and some modules of std with what the
reference and the text for models say of each. A module has the digest of the text
that its pages were written from, and one that was edited since is left out.

`NOMI_DOCGEN_PAGES` names a directory of the pages Go's tool writes of the whole
repository, and each file is then required to be Go's. A list in the test names
each that is not, and why. The mode `-llms` reads the tour that it writes to, so
that one is a copy:

```sh
go run ./cmd/nomi-docgen <dir>/reference
go run ./cmd/nomi-docgen -spec docs/spec.md <dir>/spec
go run ./cmd/nomi-docgen -style docs/style.md <dir>/writing
go run ./cmd/nomi-docgen -tooling docs/tooling.md <dir>/tooling
mkdir -p <dir>/tour/src/content && cp tour/astro.config.mjs <dir>/tour && cp -R tour/src/content/docs <dir>/tour/src/content
go run ./cmd/nomi-docgen -llms . <dir>/tour
NOMI_DOCGEN_PAGES=<dir> cargo test --release --manifest-path rust/Cargo.toml -p nomi-docgen -- --nocapture
```

### Cryptography and compression

The crate `nomi-crypto` holds the host functions of `std::signatures`,
`std::cipher`, `std::key_exchange`, `std::passwords` and `std::compress`.
`TestCryptoExport`
(`internal/stdlibadapters/cryptoexport_test.go`) writes what each answers for
every scheme, curve, key form and format: well-formed operands, the refusals,
and keys, PEM texts, signatures, sealed data and streams with one change
made at random from a fixed seed. `rust/nomi-crypto/tests/cases.rs` requires
every answer and every error's text to agree, and prints how many cases of each
function it checked. Compressed bytes are the compressor's own, so for `encode`
it requires Go's header and checksum, and that both engines' streams decode to
the data.

A key, a signature, a ciphertext or a stored hash that is made at random has no
answer to compare. The export makes them with Go, and the Rust functions must
read them. The other way, the Rust test writes its own to the file
`NOMI_CRYPTO_ANSWERS` names, with streams written and flushed in pieces, and
`TestCryptoAnswers` requires Go's functions to read each. The crate's docs list
which functions are exact and which are held only so. The first test reads the
committed cases, or those its variable names. The second always requires the
crate to read what it makes itself. Every path is absolute:

```sh
NOMI_CRYPTO_EXPORT=<file> go test ./internal/stdlibadapters -run '^TestCryptoExport$' -count=1 -v
NOMI_CRYPTO_CASES=<that file> NOMI_CRYPTO_ANSWERS=<another file> cargo test --release --manifest-path rust/Cargo.toml -p nomi-crypto -- --nocapture
NOMI_CRYPTO_ANSWERS=<that other file> go test ./internal/stdlibadapters -run '^TestCryptoAnswers$' -count=1 -v
```

### The builder

The crate `nomi-build` lowers a checked program to the IR. Its design, and what
it asks of a checker, are in its crate doc. The tree `TestCheckExport` writes
answers for the checker, and also holds each function the Go builder made, as
text. The Go checker writes the body of a function no text holds, such as a
derive's. The export's answers leave that body out: they say what the function
is (`input::Made`), and the crate makes it from the type's rows.

`records_run_the_same` (`rust/nomi-build/tests/go/runs.rs`) is the check that a
program is right. It takes each record of `TestIRImage_Export`
(`internal/vm`), makes the images of the record's program from the checker's
export, runs them on the Rust engine, and requires the record's transcript and
exit status. `rust/nomi-build/tests/runs.txt` lists the records that pass, and
the test fails when another does or one of them does not. What finds a record's
program, makes its images and runs it is `rust/nomi-build/tests/go/records.rs`,
which "Source to image" uses as well.

`functions_match_go` (`rust/nomi-build/tests/go/compare.rs`) says where a
difference is. It builds each program of the export from its entry, and every
function and dispatch row that reaches in turn. It compares each function with
Go's by linkage name, instruction by instruction, with the positions, statement
marks and variables a debugger reads. The two builders copy values in different
places, so `copies.rs` first reads each use of a copy as a use of what was
copied, in both texts. A copy to another type, or to a temporary that is
written in more than one place, stays. The test prints how many functions and
programs agree, and how many dispatch rows. A function the crate makes and the
image does not hold is not counted. Functions of the image that no other
function or row names are counted apart: most come with std, which Go builds
once for every program.

`rust/nomi-build/tests/not_yet.txt` lists each program that does not agree
whole, with the number of its functions that do, and each program with a
missing row. The test fails when a program's count is another, for better or
worse. The fix for either list is a run with `NOMI_BUILD_UPDATE=1`, which
writes both again. These help to find a difference:

- `NOMI_BUILD_SHOW=<dir>` writes both texts of each function that differs
  (`differ.txt`), why the others were not built (`gaps.txt`), and what no call
  reached (`lost.txt`). `runs.txt` there has what each record did that did not
  pass.
- `NOMI_BUILD_ONLY=<text>` takes the programs and records whose directory in the
  export has that text in its name, and does not read the lists.

The parts of an image that are not functions or their dispatch rows are held by
the runs alone: display rows, layouts, cells and the tables a load checks. What
an image has for the host of a program with `host fn`s is held by
`rust/nomi-build/tests/go/hosts.rs`, on the export's one program that has them
(`exHosts`, `vmhost/checkexport_test.go`).

A change to `internal/irbuild` is made in the crate too. Without its variables
a test checks nothing. All paths are absolute:

```sh
NOMI_CHECK_EXPORT=<empty dir> go test ./vmhost -run '^TestCheckExport$' -count=1 -timeout 30m
NOMI_EXPORT_IMAGES=<another empty dir> go test ./internal/vm -run '^TestIRImage_Export$' -count=1 -timeout 30m
NOMI_CHECK_CASES=<the first dir> NOMI_IMAGES=<the second> cargo test --release --manifest-path rust/Cargo.toml -p nomi-build --test go -- --nocapture
```

### Project loading

The crate `nomi-project` finds the package a file is in, reads `nomi.toml`,
`nomi-workspace.toml` and `nomi.lock`, and answers the packages a program needs
and the file each import names. Its crate doc says how. A load reads the package
cache and fetches nothing.

`TestProjectExport` (`internal/analysis/project_export_test.go`) writes what the
Go loader answers for every package and workspace tracked in the repository, and
for the projects it makes: dependencies on the disk and in a package cache,
workspaces, and manifests with an error in them. `projects_load_the_same`
(`rust/nomi-project/tests/projects.rs`) requires the same answers, and the same
errors but for the words of a TOML parser's. A new check of a manifest gets a
project in `madeProjects`. The test reads the committed cases, which are the
projects the export makes, with every file. The packages of the repository are
in a fresh export alone, since they change with it:

```sh
NOMI_PROJECT_EXPORT=<empty dir> go test ./internal/analysis -run '^TestProjectExport$' -count=1
NOMI_PROJECT_CASES=<that dir> cargo test --release --manifest-path rust/Cargo.toml -p nomi-project
```

### Package commands

`nomi-project`'s module `packages` is `nomi fetch`, `add`, `remove`, `update`
and `outdated`. Its module doc says how a package is fetched and how `nomi.toml`
is edited.

`TestPackagesExport` (`cmd/nomi/packages_export_test.go`) runs those commands on
projects it makes and writes what each printed, its exit status, every file of
the project and of the package cache after it, and each request with its answer.
`commands_do_the_same` (`rust/nomi-project/tests/packages.rs`) runs the same
commands with the recorded answers and requires all of it to be equal, requests
included. `DIFFERS` there lists what differs, each with its reason, and an entry
that has come to be the same fails the test. What `add` and `update` say of a
dependency's effects comes from the checker, so of that text only the names of
the entries are compared.

Nothing asks another machine: the export has a server of its own, and `git` is a
script that both sides run, which allows no protocol but `file`. The script logs
its arguments, and the logs are compared too. A new case is a step in the export,
and a new way to write a manifest is a text in `layoutCases`. The test reads the
committed cases, which are every step, or those its variable names. For the
committed ones it makes the repositories itself, with the same commits. They
have the names of the entries where the export has what is said of effects:

```sh
NOMI_PACKAGES_EXPORT=<empty dir> go test ./cmd/nomi -run '^TestPackagesExport$' -count=1 -timeout 30m
NOMI_PACKAGES_CASES=<that dir> cargo test --release --manifest-path rust/Cargo.toml -p nomi-project
```

The git repository of the export is read where it was made, so the directory
stays until the Rust test has run. The log of `git` is a file there too, so two
runs at one time over one directory fail.

### Source to image

The crate `nomi-compile` makes an image from a program's sources with no Go: it
parses them (`nomi-syntax`), checks them (`nomi-check`) and lowers them
(`nomi-build`). Its crate doc says how. The crate holds the sources of `std/`,
which its `build.rs` lists, and the locale data, so a change to `std/` is a
change to the crate.

It answers the builder from the checker's tables and the syntax, and decides
nothing. What neither says is a named gap, and the function that needs it is
left out of the image.

`records_run_the_same` (`rust/nomi-compile/tests/records/main.rs`) compiles the
program of each record of `TestIRImage_Export` from its sources, runs it on the
Rust engine, and requires the record's transcript and exit status. The sources
are those `TestCheckExport` names. `rust/nomi-compile/tests/runs.txt` lists the
records that pass, and `not_yet.txt` the others, each with its reason. The test
fails when either is another, and prints how many records have each reason.
With the two exports of "The builder", and the same variables:

```sh
NOMI_CHECK_CASES=<the first dir> NOMI_IMAGES=<the second> cargo test --release --manifest-path rust/Cargo.toml -p nomi-compile --test records -- --nocapture
```

`literals_are_refused_as_go_refuses_them`, beside it, needs the first export
alone. It compiles each program that Go refuses for a literal and for nothing
else, and requires the errors of its literals to be Go's, with the same text,
code, hints and places, in the same order. `NOMI_LITERALS_ALL=1` has it compile
the programs that Go accepts too, which is some ten minutes. `nomi_compile`'s
`literals` finds the errors, by a call of what reads each literal or of the rule
that is for it. Go's are the export's rows whose phase is `literal`.
`rust/nomi-compile/tests/literals.txt` lists each error that one side alone
reports, and none does. A new form gets a program in
`vmhost/testdata/checkexport_programs.txt`. What a `nomi.toml` decides, the
custom currencies and the locales, is in the command's comparison.

The image of a program that lists locales carries the data that those reach, and
the test requires the bytes that Go's image carries. Any other image carries
every locale's data. `nomi build` cuts the data to what the program calls, which
`nomi-rs build` does not.

### Effects

The crate `nomi-effects` says what effects a program can have and holds it to
the lists in `nomi.toml`. Its crate doc says how. It reads an image and plain
data, and `nomi_compile::effects` gives it both from a program's sources.

Three tests in `rust/nomi-effects/tests/go/` compare it with Go:

- `tables_are_go_s` requires `src/crossings.txt`, what each host function is to
  the walk, and `src/std_names.txt`, the names a list may hold.
  `NOMI_EFFECTS_UPDATE=1` writes both, which a new host function or std module
  needs.
- `walks_are_go_s` requires the functions that a walk of each recorded image
  reaches, each effect with the way to it, and what stops a function from being
  evaluated.
- `reports_are_go_s` starts from sources. For each project it requires what
  `nomi effects` prints with each flag, what the lists refuse in `check`, `run`,
  `test` and `build`, and what `nomi add` and `nomi update` print of a
  dependency. `differ.txt` lists the rows that differ, each with its reason, and
  the test fails when that list is another.

`TestEffectsExport` (`internal/vm/effects_export_test.go`) writes the first two.
`TestEffectsReportExport` (`cmd/nomi/effects_export_test.go`) writes the last,
for the packages under `lib/` and `tests/`, with lists that allow nothing too,
for one in four of the single files under `tests/`, and for the projects in `rust/nomi-effects/tests/cases/projects.txt`. A new rule for
the lists gets a project there: `=== <name>`, and `--- <path>` before each file.

Where the instances of a generic function hold one call, Go takes the way to it
from any of them (`rust/go-defects.md`). So the export has the ways to each such
call, of each walk that a row is of, and the test takes any of them for the
first. A call that ties with no other is held to its one way. The notes that say
where the project's code leads to a call change with the way, and the export
lacks them, so those of such a call are left out. The type arguments are left out
of both sides' function names, since Go's builder writes `Rows<Order>.fold` where
`nomi-build` writes `Rows.fold`.

Without the variables the last two read the committed cases. Those of the walks
are of the images `nomi-image` has (`rust/nomi-image/tests/cases/images.txt`),
and those of the reports are of the projects in `projects.txt`. The first
compares two tables with Go's and needs an export. All paths are absolute, and
the images are those that `TestIRImage_Export` writes ("The builder"):

```sh
NOMI_EFFECTS_EXPORT=<empty dir> NOMI_IMAGES=<images> go test ./internal/vm -run '^TestEffectsExport$' -count=1 -timeout 30m
NOMI_EFFECTS_EXPORT=<that dir> go test ./cmd/nomi -run '^TestEffectsReportExport$' -count=1 -timeout 30m
NOMI_EFFECTS_EXPORT=<that dir> NOMI_IMAGES=<images> cargo test --release --manifest-path rust/Cargo.toml -p nomi-effects -- --nocapture
```

`NOMI_EFFECTS_ONLY=<text>` compares only the projects whose name has the text,
and `NOMI_EFFECTS_DIFFER=<file>` writes both sides of each row that differs.

### The Rust command

The binary `nomi-rs` does what `nomi` does for `run`, `test`, `check`, `build`,
`effects`, `fmt`, `types`, `new`, `init`, `add`, `remove`, `update`, `fetch`,
`outdated`, `cache`, `lsp`, `dap`, `mcp`, `editor`, `tool`, `phrases`,
`version` and `help`, with no Go. With no word it is the REPL, and so is
`nomi-rs repl`. It is the crate `nomi-cli`, whose `main.rs` has the one table
of commands. Those that load a program to run it are in
`nomi_compile::command`. The package commands are `nomi_project::packages`, the
servers `nomi-lsp`, `nomi-dap` and `nomi-mcp`, and the others are modules of
`nomi-cli`. `nomi-dap` builds on Unix only, and so does `nomi-rs`. It is not a
user's command. It refuses the other commands of `nomi`, and each flag it does
not do, by name, and its `help` leaves those commands out. It exits with 1
where `nomi` does, and with 3 when the program needs something that the Rust
compiler or engine lacks. Its `check` reports each function that `nomi-build`
has a gap for as an error at its source. It lowers every function of the
program, so it may report one that nothing reaches, and it does not see what
only the engine lacks. Its `test` reports a test that has such a gap as
`BLOCKED`, and exits with 1.

`nomi-rs editor` installs Helix's and Neovim's support from the files of
`editors/` and `tree-sitter-nomi/`, which `rust/nomi-cli/build.rs` puts in the
binary. It has no part that is built for a release, so it refuses to install
Zed's and VS Code's as a Go build from source does, and it leaves VS Code's
extension to VS Code to remove. The lines of `cases/commands.txt` run it with a home
of their own and small scripts for `hx`, `cc` and `code`. To run it by hand
elsewhere than in the user's own directories, `XDG_CONFIG_HOME` and
`XDG_DATA_HOME` are cleared too, since they come before `HOME`.

`nomi-rs test` keeps passes as `nomi test` does, and leaves out the same tests.
`nomi_effects::Cases` walks what the code of each test reaches, and
`nomi_compile::command::passes` keeps a record for each test file in the
artifact cache. The records are of a kind of their own there (`passes-rs`),
since Go's sums are of Go's encoding of a function. A record is of one build of
`nomi-rs`, so a new build runs every test.

`nomi-rs check` does not check a program again that passed with no warning and
is the same, and `nomi-rs test` does not compile a file none of whose tests is
to run. Both still read the program. `nomi_compile::command::kept` keeps the
records (`programs-rs`), and its doc comment says what names one. No image is
kept, so a file with one test to run is compiled whole.
`rust/nomi-compile/tests/kept.rs` counts the programs that each command checks.

`NOMI_DEBUG_ARTIFACT_CACHE=1` has `nomi-rs` say what came of each record, in the
lines of `nomi` where it has the same event: `miss:`, `hit`, `stored` and `not
stored:` of a program, and of a test file's passes `none:`, `found`, `loaded:`,
`answered from the record:` and why each test ran. It has no records of a
program's files, so no `(files)` line and nothing of a relink. A record of a
program is named by the files' text, so a changed file is `miss: no record`. A
test that ran has no name of the effect or the function that made it run, since
a pass has one sum of all of a test's code. `nomi-rs run` looks for no record
and says nothing. A line of `rust/nomi-cli/tests/cases/commands.txt` that sets
the variable has what is said, as `told`.

The machine code of a program's WebAssembly modules is in the artifact cache
too, under `wasm`, in a directory for each build of the command
(`nomi_cache::artifacts::modules`). wasmtime's own cache keeps it there and
names it by the module, the settings and the machine. The crate `nomi-cache`
holds the artifact cache, with nothing of the compiler, so `nomi-engine` and an
executable that `build` wrote keep theirs there too.
`a_module_is_compiled_in_one_process` runs `nomi-rs run` and an executable twice
each.

`nomi_compile::command::program` holds each program to the lists of effects in
its `nomi.toml` when it makes the image, for `run`, `test`, `check` and
`build` alike. A program that no list holds is not walked. What `nomi update`
says of effects is compared in "Effects" alone, since no line has a package that
a server can update.

```sh
cargo run --release --manifest-path rust/Cargo.toml -p nomi-cli -- test tests/02-testing
```

`nomi-rs build` attaches the image to the engine binary, `nomi-engine`, which
`rust/nomi-compile/src/command/engine.rs` finds, for this machine or for
another. `NOMI_ENGINE_BIN` names this machine's. A program that uses
`std::compiler` is attached to `nomi-engine-compiler`. `--image` writes the
image alone.

No test asks a real host for a release. The tests of a downloaded engine and of
`nomi upgrade` have a host of releases at a port of this machine
(`rust/nomi-compile/tests/release/mod.rs`), and a command line of the tests has
`NOMI_RELEASE_BASE_URL` at a port where nothing listens. What only a release
carries for Zed and VS Code comes from the files that `NOMI_BUILD_ZED_WASM` and
`NOMI_BUILD_VSIX` name when cargo builds `nomi-cli`, and
`NOMI_BUILD_RELEASE=v0.0.1` builds a `nomi` that takes itself for that release's.
With those set to any two files, and `NOMI_GO` naming a Go `nomi` built with the
tags `nomi_vsix` and `nomi_zedwasm` over an overlay of the same two, the lines
that hold `editor` compare what the two commands install.

`rust/nomi-cli/tests/cases/commands.txt` has command lines, each with what
`nomi-rs` does for it: its standard output, its standard error, its exit status,
and the files it leaves behind or removes. `each_line_does_what_its_case_has`
(`rust/nomi-cli/tests/commands/main.rs`) runs each and needs no Go. A line can hold
steps to take while a command runs, which is how `--watch` is held: text to wait
for, a file to replace, SIGINT. Of what `--profile` prints a case has the shape,
with no times. A command keeps no passes there, but in a line that sets
`NOMI_ARTIFACT_CACHE` to nothing. `programs.rs` holds the small programs that the
lines name. A new flag or message gets a line. No request leaves the machine: a
line that names a package names one of `example.com`, which
`NOMI_TEST_PACKAGE_HOSTS` puts at a port of this machine where nothing listens.
Each line has a package cache and a home directory of its own. A line whose
answer `rust/go-defects.md` calls wrong has the reason, as `defect`, in place of
an answer, and is not run.

The test runs the engine that `NOMI_ENGINE_BIN` names, or else builds it.
`NOMI_BUILD_ONLY=<text>` runs only the lines that hold the text.

What a command does while it runs is in `rust/nomi-cli/tests/live`: a program or
a session at a pseudo-terminal, signals to a run, to a run of tests and to a
built executable, tests past their limit, sockets that a program is started
with, and standard input that comes a piece at a time. Its tests wait for a
line, for a mode of the terminal or for the end of the process, and never for a
guessed time. They run on a Unix system alone. The Rust test binary runs itself
to lead the terminal's session (`pty.rs`):

```sh
cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test live
```

With `NOMI_GO` naming a built Go `nomi`, `a_line_does_the_same_as_in_go` runs each
line with both commands and requires the same of them. `differ.txt` lists the
lines that differ, each with its reason, and the test fails when that list is
another. The Go command may download no module and no toolchain there, so its
`build-vm` for another platform fails.
Both paths are absolute. Both commands have the commit that they were built from
stamped into them, which may not be the same one, so the Go command is built
without it, and a case has `unknown` where the Rust command names its own:

```sh
go build -buildvcs=false -o <go nomi> ./cmd/nomi
cargo build --release --manifest-path rust/Cargo.toml -p nomi-vm -p nomi-compile
NOMI_GO=<go nomi> NOMI_ENGINE_BIN=<the engine> cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test commands -- --nocapture
```

### The Rust REPL

`nomi_compile::repl` is the session behind `nomi-rs` with no word.
`rust/nomi-cli/tests/cases/repl.txt` has scripts, each of the lines that someone
types, with what a session says, and `a_session_says_what_its_case_has`
(`rust/nomi-cli/tests/repl/main.rs`) requires it. A change to what the REPL prints
or takes gets a script.

`TestReplExport` (`cmd/nomi/repl_export_test.go`) runs each script in a session of
Go's REPL with a piped input, and writes what it says, with the stream of each
line, to the empty directory that `NOMI_REPL_EXPORT` names, an absolute path. The
Rust test compares with that directory instead when the variable names it.
`differ.txt` lists the scripts whose transcripts differ, each with its reason,
and the test fails when that list is another.

```sh
NOMI_REPL_EXPORT=<an empty directory> go test ./cmd/nomi -run '^TestReplExport$' -count=1
NOMI_REPL_EXPORT=<the directory> cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test repl -- --nocapture
```

`NOMI_REPL_ONLY=<text>` runs only the scripts whose names hold the text, and
prints both transcripts of each that differs. A script has no terminal, so the
prompts and the editing of a line are not compared. The Rust REPL's own tests
(`rust/nomi-cli/src/repl/editor/tests.rs`) type keys at its editor and check the
line, the history file and what a terminal shows.

### The site's bundle

The crate `nomi-web` is the compiler, the engine and the editors' help as one
WebAssembly module, which the site's pages run. `scripts/build-tour-wasm.sh`
builds it and stages it in `tour/public/nomi`, with the scripts that load it
(`tour/src/lib/engine`). Its crate doc says how a request reaches the module.

`engine/page.mjs` gives a worker the functions of `cmd/nomi-wasm` and
`cmd/nomi-draw`, with their names and answers.
`rust/nomi-cli/tests/expect/bundle.rs` loads the staged module under Node with
it, and holds it to every block of the tour, to the stdlib's reference editors,
to the answers of a hover, a completion and a run that draws, and to the tests
of the sqlite driver. It holds the staged scripts to those of the tree too. With
no `tour/public/nomi` or no `node` these tests run nothing, and
`NOMI_REQUIRE_TOUR_WASM=1` makes that a failure. With `NOMI_TOUR_RUN_BUDGET=1` a
block fails that runs for more than half of the time its page gives it:

```sh
NOMI_REQUIRE_TOUR_WASM=1 cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect bundle:: -- --nocapture
```

The `TestTourWasm...` tests (`vmhost`) do the same from Go.

### Programs in a browser

The crate `nomi-page` is the engine alone as a WebAssembly module, which runs
one image. `nomi-rs build --web` adds the program to it
(`rust/nomi-compile/src/command/web.rs`). It shares the engine's host and its
screen with the site's bundle, and the scripts of `tour/src/lib/engine` load
both. Build it with:

```sh
cargo build --release --manifest-path rust/Cargo.toml --target wasm32-wasip1 -p nomi-page
```

`rust/nomi-cli/tests/web` builds folders and reads them, runs their programs
under Node with `rust/nomi-cli/tests/web/harness.mjs`, and asks
`nomi-rs run --web` for its pages. It builds the module unless
`NOMI_ENGINE_WEB` names one. Without the target `wasm32-wasip1` its tests check
nothing and say so, and without Node the one that needs it does. No browser is
opened, and nothing tests a picture on a real canvas.

### Programs under a WASI host

`nomi-rs build --target wasip1/wasm` writes the engine's own command,
`nomi-vm` built for that target, with the program in its memory
(`rust/nomi-vm/src/attached/module.rs`). A program with an `export fn` gets the
crate `nomi-reactor` in its place, whose host calls it. `rust/link-wasm.rs` is
the build script of every module of the engine. Build the two with:

```sh
cargo build --release --manifest-path rust/Cargo.toml --target wasm32-wasip1 -p nomi-vm -p nomi-reactor
```

`rust/nomi-cli/tests/wasi` builds programs with them and runs the modules under
Node's WASI, and drives a reactor through `rust/nomi-compile/assets/nomi-wasi.js`. What
that prints is `reactor.txt`. `NOMI_ENGINE_WASI` and `NOMI_ENGINE_REACTOR` name
the modules, which it builds otherwise, and it needs what the tests of a
browser's programs need.

### The packages below `lib`

`rust/nomi-cli/tests/lib_packages.rs` runs `nomi-rs test` on each package below
`lib` that has tests, and `nomi-rs effects --check` on every package. Each is a
test of its own, by the package's name. The four that start PostgreSQL or MinIO
print that they were not run when its programs are not on `PATH`. A new package
with tests gets a line in `packages!`; `each_package_with_tests_is_run` fails
until it does. `TestLibModules` (`cmd/nomi`) does the same with the Go command.

```sh
cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test lib_packages -- --nocapture
```

## The repository's own checks

The crate `rust/nomi-repo` has only tests, which hold what the repository says
of itself to what it is. `rust/nomi-repo/tests/repo/main.rs` lists them: the
marks of an unfinished merge, references to the spec, the tests, paths,
variables and commands that `AGENTS.md`, `CONTRIBUTING.md` and these guides
name, links between files, fences, the spec's examples, the layout of every
example, the scripts, the editors' generated queries, the committed module of
the grammar, the names that the queries use, and facts that two files both
state.
`rust/nomi-syntax/tests/outside.rs` holds the lists of words and the precedence
tables outside the compiler to the lexer's and the parser's. They run no Nomi
and take a few seconds:

```sh
cargo test --manifest-path rust/Cargo.toml -p nomi-repo
cargo test --manifest-path rust/Cargo.toml -p nomi-syntax --test outside
```

`rust/nomi-repo/tests/release/main.rs` lists what holds a release:
`scripts/install.sh` run against a server on this machine, in a home and with a
PATH of the test's own, the Homebrew formula, and the names that
`scripts/release.sh`, the release workflow and `nomi build` each have for the
archives. One test installs and uses a whole release, and checks nothing unless
`NOMI_RELEASE_DIST` names the directory that `scripts/release.sh` wrote:

```sh
export NOMI_RELEASE_DIST="$(mktemp -d)"
scripts/release.sh v0.0.0-dryrun
cargo test --manifest-path rust/Cargo.toml -p nomi-repo --test release
```

`TestInstallPowerShellScript` (`cmd/nomi`) runs `scripts/install.ps1` the same
way where there is a PowerShell, which CI's Windows and Linux runners have.

`internal/docscheck` holds the same in Go, and what only Go code has: the `go`
line of each go.mod, the Go packages that scripts name, citations of a package's
`doc.go`, and Go code that reads the text of a diagnostic.

## Golden files

`testdata/expectations/*.expect` hold the
normalized output, exit status and case count of every corpus file, stdlib
module, tour block, deliberately failing fixture, and every program an
`internal/irbuild` test runs, and `reference.expect` lists every stdlib
reference editor (a `//!` prompt as its reference page renders and runs it)
with its outcome. The VM's output must match them byte for byte. The commands
that regenerate them, and the rules for a changed record, are in `AGENTS.md`
("Golden files").

`corpus.expect`, `stdlib.expect`, `failure.expect`, `tour.expect` and
`reference.expect` each have a harness in Go and one in Rust. In Go,
`internal/expectation` owns the first four and
`TestReferenceInteractiveTestsOnTheVM` (`cmd/nomi-docgen`) the last. In Rust,
`rust/nomi-cli/tests/expect` owns all five. It compiles and runs the same
programs with the Rust compiler and engine and writes the same bytes.
`nomi_web::block` reads the files of a tour block and `nomi_web::reference` puts
an editor into its module, for it and for the site's module. The Rust harness
runs what `NOMI_EXPECT` names, and without it only checks that each file is well
formed. From the repository root, all the files whole, and the harvest below:

```sh
NOMI_EXPECT=all cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect -- --nocapture
```

A part is a file, a file and the start of its records' names, or a file and how
many of its records to take from the whole of it. Several have spaces between:

```sh
NOMI_EXPECT='corpus:02-testing/ stdlib:lists failure tour:40' cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect -- --nocapture
```

With `NOMI_REGENERATE_EXPECTATIONS=1` it writes the records that `NOMI_EXPECT`
names and leaves the others of the file as they are. `NOMI_EXPECT_DIR` names a
directory with copies of the files to use in their place. A program that the
compiler or the engine cannot run fails the check, and a file that would hold it
is not written. The failing fixtures are listed only by their records, so a new
one is added by its name: `NOMI_EXPECT=failure:<file>.nomi`, written. A record
of `reference` is a page, by its module (`reference:bytes/cursor`).

`pages` is one more source of the same harness, with no file of its own. A
record is a page of the tour (`pages:book/`, `pages:files.md`, `pages:20`), and
what is recorded is what its blocks show, in the comments after them. Writing it
writes the pages. `tour.expect` has what the same blocks print, by the line that
each starts on, so a page whose lines move needs its records there written too.
[tour.md](tour.md) has the rules for a page. The page of the cheat sheet is read
from `docs/cheatsheet.md` and written there.

`the_programs_of_the_specification_run`, in the same harness, runs each complete
program of `docs/spec.md` with `nomi-rs run` and requires that it ends well. It
requires the same output of the program under a debugger that stops it nowhere,
and from the image of `nomi-rs build`, unless the build refuses the program for
a `todo` or a `dbg`. It runs that image itself, since the executable takes the
engine's binary, which a test of `nomi-cli` does not build. It has no records,
and runs whatever `NOMI_EXPECT` says. `vmhost/spec_programs_test.go` does the
same in Go.

### The harvest

`rust/nomi-cli/tests/harvest/<package>/<Go test file>.expect` hold the programs
that only the tests of `internal/irbuild`, `vmhost`, `internal/vm`,
`internal/analysis`, `internal/parser` and `internal/frontend` have, each with
its files, its command and what it prints. The command of the last three is
`check`, since their tests run nothing, and most of their programs are rejected.
They are the source `harvest` of the same Rust harness, and stay when the Go
tests go:

```sh
NOMI_EXPECT=harvest cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect -- --nocapture
NOMI_EXPECT=harvest:vmhost/todo cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect -- --nocapture
```

A record that the Rust engine does not give is in `differ.txt` there, with the
reason. The check fails on a record that differs and is not listed, and on a
listed one that comes out. A reason that starts with `Go is wrong:` is of a
record whose answer is the right one, written by the Rust engine
(`NOMI_REGENERATE_EXPECTATIONS=1` and the record's name in `NOMI_EXPECT`), for a
defect that `rust/go-defects.md` has.

The programs come from the Go tests in two steps. With `NOMI_HARVEST` set to a
directory, a test binary of those packages writes each program it gives the
front end, the checker or the parser there (`internal/harvest`), under the name
of the test and a hash of the program. In the tests of `internal/analysis` and
`internal/parser`, a helper has its program taken by lexing it with the package's
`lex`, or with `lexWith` or `lexAt` when it has other files. Any part of the
tests can run, in any order, into one directory. Then the Rust harness runs each
new program twice with the Go command, and adds those that answer the same both
times:

```sh
NOMI_HARVEST=/tmp/harvest go test ./vmhost -run '^TestTodo' -count=1
go build -o /tmp/nomi-go ./cmd/nomi
NOMI_HARVEST=/tmp/harvest NOMI_GO=/tmp/nomi-go cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect -- --nocapture the_harvest_is_brought_in
```

A program that a record holds keeps its answer. `skipped.txt` in the directory
says which programs were not written, and why, and the second step prints those
it leaves out: one that never ends, prints the time, or that the Go engine
cannot run. A program that starts others, or names a host or a file beyond its
own directory, is checked and not run.

The other golden files are described where their tests
are: `vm-corpus-programs.txt` and `vm-corpus-reports.txt`
(`vmComparableLists`, `internal/vm/expectation_test.go`), `vm-retained.txt`
and `vm-std-retained.txt` (`internal/irbuild/vmretained_test.go`,
`vmstdretained_test.go`), and the debug-session transcripts in
`internal/dap/testdata` (`internal/dap/harness_test.go`).
