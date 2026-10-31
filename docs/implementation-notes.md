# Nomi implementation notes

How the implementation is built: each subsystem, the stdlib's Go side, the
formatter's layout rules, the test harnesses, the editors' dev setup and the
tour's machinery. A language user does not need any of this; the
[spec](spec.md) says what the language does, and this file says where and
how the implementation does it. [`AGENTS.md`](../AGENTS.md) holds the rules
every change follows and a short map of the pipeline that links each
subsystem here. Read the section for the area you work in.

## Contents

**How the implementation is built.** [The engine and `nomi check`](#the-engine-and-nomi-check), [Front end](#front-end), [Keyword declarations and their inputs](#keyword-declarations-and-their-inputs), [Language server analysis](#language-server-analysis), [IR builder](#ir-builder), [VM](#vm), [Debugging and `nomi dap`](#debugging-and-nomi-dap), [rt](#rt), [Int: exact at any size](#int-exact-at-any-size), [Stdlib](#stdlib), [std and lib](#std-and-lib), [Host functions](#host-functions), [Standard-library adapters](#standard-library-adapters), [Why std uses `host` rather than `go`](#why-std-uses-host-rather-than-go), [Files](#files), [Locale data](#locale-data), [Collation](#collation), [Embedding](#embedding), [Go FFI wrapper](#go-ffi-wrapper), [Modules](#modules), [`nomi build`](#nomi-build), [REPL](#repl).

**Formatter and syntax.** [Formatter: brace-bounded field constructs](#formatter-brace-bounded-field-constructs), [Formatter: one-line `if` and binding `else`](#formatter-one-line-if-and-binding-else), [Formatter: a line break after a literal's opening bracket](#formatter-a-line-break-after-a-literals-opening-bracket), [Formatter: filled literal lists](#formatter-filled-literal-lists), [Formatter: comparison and boolean operators](#formatter-comparison-and-boolean-operators), [Formatter: compound depth](#formatter-compound-depth), [Formatter: comments in lists](#formatter-comments-in-lists), [Formatter: comments with no slot](#formatter-comments-with-no-slot), [Iteration callbacks](#iteration-callbacks), [Unimplemented syntax](#unimplemented-syntax), [`or` patterns](#or-patterns), [Captures](#captures).

**Testing, editors and the tour.** [Test harnesses](#test-harnesses), [Grammar checks](#grammar-checks), [Editor development setup](#editor-development-setup), [Tour internals](#tour-internals).

## The engine and `nomi check`

Every way of running Nomi uses one pipeline: the front end, then
`internal/irbuild` to IR, then `internal/vm`, which compiles each `ir.Func`
to bytecode on its first call and runs it over `rt` values. `nomi run`,
`nomi test`, the REPL, the tour and `nomi build`'s executables all run on
the VM. There is no interpreter and no Go backend. `nomi fmt` executes
nothing.

`nomi check` lowers the program as `nomi run` does, and a test file's cases
as `nomi test` does. It reports each body the run would refuse as an error
at its source (`vmhost.Program.Unsupported`).

The language server does the same in the background: when a file is opened
or saved, and 400 ms after the last edit of a burst
(`internal/lsp/lowering.go`). It lowers its own analysis of the file's
program when the program it keeps for the file checked cleanly and every
other file it read still holds that text on disk
(`internal/analyzedlowering`). A file an entry reaches is lowered as
`nomi check <file>` lowers it, from the kept analyses of the files it
reaches (`analysis.memberProgramOf`), unless a file outside those could
change what the front end decides about them. A run over the same texts as
the document's last one answers from `analyzedlowering.Memo`. An edit stops
the document's run in progress (`irbuild.Program.Stop`, through
`vmhost.CheckLowering`'s context).

Every load, `nomi check`'s included, executes one thing on the VM before the
program runs: the handler of each backtick typed literal whose handler
returns a `Result` (`vmhost/literals.go`). An `Err` is a compile error at
the literal. A handler is refused when `vm.Machine.Effects` finds that
something it can reach acts outside the machine. The language server also
evaluates double-quoted typed literals with no `${...}` the same way, for
hovers and diagnostics (`internal/lsp/literal_eval.go`).

## Front end

`internal/frontend` parses, injects synthetic host declarations, expands
keyword declarations, lowers derives, synthesizes universal `Debug`, and
runs whole-program analysis. The checker (`internal/analysis/checker.go`)
has two phases: `BuildTypes` registers types, and `CheckTypes` walks bodies.
Names resolve whole-program, so the import graph may be cyclic and import
order never matters.

The lexer leaves `>>>` as three `>` tokens. The expression parser joins them
into the shift operator only after an operand, so nested type arguments such
as `List<Maybe<Box<Int>>>` still close one `>` at a time.

## Keyword declarations and their inputs

A top-level declaration that starts with a keyword and a name
(``message cart_items(count: Int) `...` ``) is an `ast.KeywordDecl`, read by
one rule whatever the keyword. `message` and `noun` are the only keywords
Nomi knows, and any other is an error (`internal/analysis/keyword_decl.go`).
Nomi has no macros: a library that generates code ships a tool
(`nomi tool`) that writes ordinary `.nomi` files.

Every path that prepares a file expands these declarations
(`analysis.ExpandDeclarations`, at an `ExpansionSite`: the module root, the
file's path under it, the manifest and an `InputReader`). `LowerDerives`
expands any left with no site.

- A `message` becomes the function it declares, in its place, with the
  declaration's parameter nodes and its name's position, and a body in the
  synthesized band. It gets two hidden imports (`message$`,
  `message_format$`) that no source can name.
- A `noun` becomes the `once` of std/message's `Noun` it names, the same
  way.

Those hidden imports are the only way in to std's internals: std/message's
private constructors (`compiled`, `integer`, ...) and the internal modules
`std/message_format` and `std/money_format` (`analysis.InternalStdModule`).
A program that names one is told it is internal
(`internal/analysis/internal_std.go`), and docgen does not document them.
The IR builder lowers a call to a std module's private function for that
reason (`fileFuncShell`).

The expansion reads inputs, the catalogs, and records each with its text
(`ExpansionInputs`). `ExpansionOf` and `ExpansionOfNode` are its span map
(the declaration and each catalog entry). Agreement of nouns and messages is
checked over the whole program (`analysis.CheckProgramDeclarations`). An
error in an input is a `TypeError` whose `File` is the input; `nomi check`
prints it with the input's text, and the language server publishes it on the
input's URI (`internal/lsp/inputs.go`).

A kept program records its inputs (`CheckedProgram.Inputs`). A changed input
is an edit to the files that read it, with their text unchanged, so a
catalog edit that keeps every message's signature rebuilds one file's bodies
(`ProgramEdit.Input`, `programFor`, `InputsChanged`).

## Language server analysis

An open document is analyzed as part of a whole program that the
`DocumentManager` keeps per project root and entry
(`internal/analysis/document_programs.go`): the program of the first entry
candidate that reaches it, else its own.

An edit to one file or several (`DocumentManager.Recheck`, `RecheckEdits`)
that leaves each file's interface fingerprint as it was rebuilds only those
files' bodies, in place (`internal/analysis/recheck.go`). A `once`'s value is
a body; an unannotated one is inferred again and must keep its type (early
cutoff, `OnceTable.reinfer`).

Any other edit checks the edited files, and the files that import them
directly or through others, afresh, and keeps every other file's analysis
(`recheck_dependents.go`, `checkProgramFrom`). The whole program is checked
afresh instead when the edit changes the impls a file brings
(`implsFingerprint`), when a kept file holds something of a rechecked one,
or when the rechecked files are every file.

The reductions over every file's bodies keep each file's part with the
analysis and body part it came from (`FileBodies.generation`, which
`walkBodiesAgain` renews): coherence (`programDemands`), whole-file imports
(`keptImplUses`) and a rootless file's application-field roots. So a body
edit reads only the edited files again.

A recheck rewrites installed analyses, so a reader of one holds
`DocumentManager.View`, and a recheck takes that lock exclusively until it
has installed its answer.

`TestIncrementalMatchesFull` and `FuzzIncrementalMatchesFull` hold a recheck
to a full check, dump for dump, with no kept analysis holding one a recheck
replaced (`StaleForTest`). `TestOpenDocumentEditsMatchFreshBuilds` holds each
document's diagnostics to an analysis of the file on its own. See
[incremental checking](#incremental-checking).

The server never applies an edit computed from an analysis older than the
text it edits. `didChange` stores the text and returns, and the document is
analyzed 50 ms after the last edit (`internal/lsp/docsched.go`). Completion
and signature help answer at once from the last finished analysis, with
positions mapped into it. Hover, definition, references, symbols, semantic
tokens and inlay hints wait up to 2 s for the current analysis. Rename and
code actions fail with `ContentModified` rather than answer from an older
one.

The background lowering lowers the editor's own analysis when it can
(`internal/analyzedlowering`), which is several times faster than reading
the files again. `TestLoweringFromAnalysisMatchesTheSource` holds a run from
the analysis to report exactly what a run from the text reports. An imported
file open with unsaved edits sends the run to the text, since `nomi check`
reads that file from disk.

## IR builder

`internal/irbuild` lowers every body a program runs (module functions, impl
functions, `once` initializers, test bodies, lambdas, stdlib bodies) into an
`ir.Func`. Generic functions, types and impls are instantiated per
type-argument tuple a program reaches. Generic stdlib bodies are
instantiated per program, never in the shared cache.

A std module in `programStdModules` is not in the shared cache at all.
`GenerateIR` appends each one the program's files import, directly or
through another listed module, to the program as one more `Module` built
from the shared analysis, and lowers it as it lowers the program's own files
(`withProgramStd`). Its types are the program's types, keyed by declaration
node in the program's type registry, so one program has one descriptor for
each. Its interfaces are program interfaces, boxed and dispatched by the
VM's ordinary path. Nothing of it is cached between programs. Its positions
are stdlib positions (`ir.Pos.WithStdlib`), so a trap inside it is reported
at the program's call, as one inside a shared module is.
`TestProgramStdModulesQualify` holds each listed module to the rule: no
`host fn` or `host type`, no shared std module imports it, and it checks and
lowers with no decline.

A `Regex<C>`'s capture type C is phantom. The builder lowers every
`Regex<X>` as one host handle, and a std function whose type parameters
appear only inside `Regex<...>` is not generic to it. `String.captures`
builds the C value from a match's groups by C's shape alone, through the VM
intrinsic `strings.capture_shape`, so no std body is instantiated per
capture type.

Every IR temporary has a stored value type (`ir.ValType`), and a retained
graph must pass `ir.Lint`. The shared stdlib lowering skips lint outside
`go test` (`lintEmbeddedStdlib`), since it is the same in every process of a
binary; `TestStdlibLowersTheSameWithoutLint` requires that lowering to pass
lint and to retain what the linted one retains.

A body the builder declines is not retained, and a program that reaches one
fails before its first effect. `nomi run` prints the diagnostic `nomi check`
gives, at the expression the builder stopped at and worded for the author
("this call to `f` is not supported yet, so `fn g` cannot run"). `nomi test`
reports the case as `BLOCKED` with that diagnostic. The builder's own
decline reason is never shown unless `NOMI_DEBUG_LOWERING=1` is set, which
adds it to each such diagnostic as a hint (`vmhost.DebugLowering`).
`vmhost.Blocked.Reasons` and `CaseResult.Reasons` carry it for tests.

The builder's own type is `kind` (a tag plus declaration pointers, spelled
in Nomi by `nomi()`), and a value is an `expr`: its IR temporary and its
kind. Do not add Go text or Go names to the builder.

## VM

`internal/vm` compiles each `ir.Func` to a flat `[]uint32` bytecode with
three typed register banks (word, string, reference). Values are `rt`
values: scalars, `*rt.Record` for structs, enums, tuples and the like, and
`rt`'s persistent collections. An `Int` is exact at any size: one that fits
int64 is the word itself, and a larger one (`*rt.BigInt`) is the word
`rt.BigWord` with its value in the word bank's shadow (`regStack.b`) or a
record's big slots (see [Int: exact at any size](#int-exact-at-any-size)).
Tail calls replace the caller's activation.

Interface dispatch selects an impl body by the runtime type name of the
declared `self` operand. A value whose runtime type names no impl (a std
container, a value widened into an `embeds` variant) is boxed where it
becomes an interface value, a program's or std's `Display` or `Debug`
(`ir.MakeExistential`, `rt.Box`, `internal/irbuild/irboxed.go`). The box
names the static type. Dispatch selects by that name and opens the box for
a body that takes the concrete type. An erased Display rendering selects
the `impl Display` recorded under that name, and hashing and rendering
otherwise see through the box (`rt.Unbox`).

`==` on two interface values (`ir.ValIface`), a Set element and a Map key
compare by run-time type. Values of two types (two box names) are unequal.
Values of one type compare through its hand-written `Equatable` and
`Hashable` when the module records them (`internal/vm/keys.go`, which a
box's name reaches too), and structurally otherwise. So an interface value
satisfies an `Equatable` or `Hashable` bound: `Equatable.equal` on two is
the same `ir.ValIface` comparison, and `Hashable.hash` on one is the
`vm.hash_value` intrinsic over the same keys.

The VM links no front end (`TestVM_ReadsTheIRAndNothingElse`).

## Debugging and `nomi dap`

The builder records each function's variables (`ir.Func.Vars`: name,
temporary, Nomi type, scope) and statement marks (`ir.Block.Stmts`:
statements, arms, loop iterations, pipe stages); the image carries both. A
machine opened `WithDebugger` (`internal/vm/debug.go`,
`vmhost.Program.SetDebugger`) compiles a `stmt` hook at each mark and a `pc`
hook before each instruction that may call back into Nomi. `vm.Debugger`
answers breakpoints, steps, pauses, exception stops, the logical call stack
and each frame's locals (rendered by `rt.Inspect`). A machine without a
debugger compiles neither hook
(`TestDebug_AMachineWithoutADebuggerCompilesNoHooks`).

`internal/dap` is a Debug Adapter Protocol server over stdio (message types
from `github.com/google/go-dap`). It loads the program with `vmhost`, gives
it a `vm.Debugger`, and runs `main` or a file's tests in process. A launch
with `console: "integratedTerminal"` asks the client to `runInTerminal` the
hidden `nomi dap-terminal <socket>` (`dap.RunTerminal`), which connects back
over a Unix socket and carries the program's input and output. The VS Code
extension and the Neovim plugin start it; `nomi-lsp`'s Debug lenses name
`nomi.debugTest` and `nomi.debugMain`.

Step back replays the program rather than restoring a saved state. A debug
machine counts the statements it runs and records each crossing out of the
machine whose answer a replay cannot compute (input, the clock, randomness,
timers, files, std/compiler's hosts) with its result and statement
(`internal/vm/debugtravel.go`). Going back abandons the run and replays the
program from its start on a fresh machine, answering each crossing from the
recording and checking that it is the same call at the same statement. There
are no checkpoints, so going back from statement N runs every statement
before the target again. A read that an `io.capture` or `io.replay` answers
runs again instead of being recorded, so the capture's transcript replays
too. A replay cannot reproduce how tasks interleave, so step back turns off
at the first task, `concurrent`, supervisor or channel.

An evaluated expression (a watch, a hover, the debug console) is checked and
lowered as a function appended to the frame's file, whose parameters are the
frame's variables it names, at their recorded types
(`vmhost.Program.CompileExpr`). It runs on a view of the stopped machine
that links its lowering without changing the machine (`vm.Scope.Run`). An
expression that can reach an effect is refused unless it ends with
`// allow effects`, and such an expression runs outside the step-back
recording.

go-dap v0.12.0 has neither the `declarationLocationReference` field nor the
`locations` request, so `internal/dap/protocol.go` defines them over its
types.

## rt

The runtime library holds collections, exact Int arithmetic (int64 while a
value fits, `math/big` past it, `rt/bigint.go`), Float semantics, hashing,
equality, rendering, the task and supervisor runtime, and the test reporter.
It links no front end (`TestRuntimeArtifactLinksNoFrontEnd`) and imports
nothing outside the standard library, `uniseg` and itself
(`TestRuntimeImportsOnlyItsAllowlist`). Its internal organization may change
freely to serve the VM.

## Int: exact at any size

An `Int` holds a whole number of any size, and its arithmetic is exact. The
representation keeps the common case, a value that fits in 64 bits, as cheap
as it was when `Int` was 64 bits.

**In `rt`.** A value that fits int64 is an `int64`, in every place an Int was
one before: a `Value`, a VM word register, a record's word slot. A value past
int64's range is a `*rt.BigInt`, an immutable `math/big` integer
(`rt/bigint.go`). There is one canonical form: every operation answers an
int64 when the value fits (`intOwned`), so `big - big` that lands back in
range is an int64 again. Equality, hashing, ordering, Map keys and rendering
therefore compare like with like and need no normalization where they are
used. `rt.IntAdd` and its siblings take two Int values, run on int64 while
the result fits, and fall back to `math/big`.

**In the VM's registers.** Int stays in the word bank. A pointer cannot live
in a word: the collector does not scan the word bank, and a pointer stored
there as bits would be freed under it. So the word bank has a shadow,
`regStack.b`, a slice of `any` with one entry per word. A big Int occupies the
word `rt.BigWord` (2^63, the bits of `math.MinInt64`) and its `*rt.BigInt`
sits in the shadow at the same index. A word of `rt.BigWord` with a nil shadow
is the int64 `math.MinInt64`.

A reader looks beside a word only when the word is `rt.BigWord`, so the
shadow beside any other word may be stale. Every path that can write the word
`rt.BigWord` writes its shadow too: constant loads (`opLoadI`), moves, call
arguments, returns (`regStack.rr` holds the shadow of a word return), tail
calls, field reads, `frame.write`, and the slow path of each Int operation.
A closing window clears its shadows only once a big value has been written
on that stack (`regStack.bigs`), so a program that stays within int64 pays
one predictable branch per return.

The fast path of `opAddI` adds two words when neither is `rt.BigWord` and
the result fits int64 and is not `rt.BigWord`; anything else goes to
`frame.slowInt`, kept out of the loop, which reads both operands as Int
values and answers exactly. `opMulI` detects a product past int64 with
`bits.Mul64` rather than a division. `opCmpI` compares words unless one is
`rt.BigWord`; `opEqW` compares words and looks at the shadows only when both
are `rt.BigWord`, since in canonical form a big value never equals an int64.
Division and remainder fault on a zero divisor and on nothing else.

**In records.** An Int field is a word slot. A big value is `rt.BigWord` in
the slot and the `*rt.BigInt` in the record's big slots: entries of `R` past
the layout's own references, one per word slot, which a record allocates only
when it holds a big Int (`Record.SetBigSlot`, `Record.IntSlot`). A record that
holds none has the layout it had before, and code that writes an int64 word
straight into `W` stays right, since a word with no big slot beside it is its
own int64.

**Alternatives not taken.**

- Int in the reference bank, as `any`: Go allocates when it boxes an int64 of
  256 or more into an interface, so most arithmetic results would allocate.
- A 16-byte register of a word and a pointer: it doubles the word bank, makes
  every Float and Bool register a pointer the collector scans, and adds a
  store to every write.
- A tagged word holding an index into a table of big values: entries would
  need a collector of their own to be freed.
- A separate `BigInt` type beside a 64-bit `Int`, the roadmap's earlier plan:
  it keeps the fast path, but every API has to choose between two integer
  types, and `Int` arithmetic still traps where it runs out of bits.

**Constants and the image.** A literal of any length is an `ast.IntLit` with
`Big` set when it does not fit int64; the IR's `ir.Const` of kind `int`
carries it as `Big`, and the image encodes it as base-10 text in the string
table (`ir.FormatVersion` 42).

**64-bit modular arithmetic.** `derive Hashable`'s mixers (`ir.OverflowWraps`)
and `Int.wrapping_add`, `wrapping_sub` and `wrapping_mul` answer the low 64
bits of the exact result as a signed int64 (`rt.Wrap64`), so a hash stays a
64-bit number.

**Where an Int must fit a machine integer.**

- An index, a count or a size (`List.get`, `Iter.take`, `String.slice`,
  `Bytes.get`, ...) reads an Int past int64's range as past any collection
  (`rt.IntSaturated`): out of range, all of it or none of it.
- A Go function bound with `go`: an `int64`, `int` or narrower parameter
  refuses a value it cannot hold (`hostadapt.ToSigned`, a
  `hostadapt.ConvertError`), and the adapter turns that into an `*rt.Error`
  naming the Go function and parameter (`hostadapt.Param`; a result Nomi
  cannot hold, `hostadapt.Returned`), which the VM raises at the call as a
  fault (`callAdapter`); a `uint64` result past int64's range is a big Int;
  a `*big.Int` or `rt.Int` parameter or result takes any Int.
- A std host function written in Go takes `rt.Int` when it handles every Int
  (`Int.pow`, `Int.format`, `Bytes.get`), and `int64` otherwise, where the
  adapter refuses a value that does not fit.
- `Duration` and `Instant` are 64-bit counts of nanoseconds, which clocks,
  timers and Go's `time` package count in. Their constructors and operators
  fault past that (`rt.DurationNanosInRange`, `rt.InstantNanosInRange`).
- SQLite's `INTEGER` is 64 bits, so lib/sql/sqlite refuses an `Int`
  parameter past that range with `sql.Error.Database` and the code
  `SQLITE_MISMATCH`, rather than writing it as a float or as text that reads
  back as another value.
- JSON: an integer of any length decodes to an exact `Int` and encodes as its
  digits. nomi.js and nomi-wasi.js hand JavaScript an Int past
  `Number.MAX_SAFE_INTEGER` as a BigInt and take a BigInt argument as the Int
  it holds; nomi.d.ts types an Int as `number | bigint`.
- A Range's count protocol inside rt (`Seq.Count`) counts in int64; a range
  of more elements than that declines there, while `known_count` answers the
  exact count.

## Stdlib

`std/` is one Nomi module embedded into the binaries. Each process analyzes
it once (`std.Shared`) and lowers it once, except the modules listed in
`programStdModules` (`internal/irbuild/programstd.go`), which are lowered
with each program that imports them (see [IR builder](#ir-builder)).

The analysis also works out the stdlib's share of a program's impl index and
coherence facts once (`analysis.StdBase`, `std.StdLib.Base`). A build given
those analyses folds only its own files and lays them over the base, which
no build writes. The `TestStdBase_*` tests in `internal/analysis` and
`vmhost` hold it to a build that folds every file.

Stdlib files import each other with bare paths (`import iter.Iter`); code
outside writes `std/iter`.

`std/_fixtures/<name>.nomi` files are test-only modules
(`std/_fixtures/<name>`). They are in the stdlib only of a test binary run
with `NOMI_STD_FIXTURES=1` (`std.FixturesLoaded`), so a test that needs one
runs itself again in a child process with it set. They are always lowered
per program.

## std and lib

std holds what Go's standard library can back with no third-party code:
`std/fs`, `std/sql`'s vocabulary, later `std/http` over `net/http`. `lib/`
holds first-party modules that need third-party Go code or are opinionated
layers over std: database drivers (`lib/sql/sqlite`, over
modernc.org/sqlite), `lib/sql/sqlkit`, later an HTTP router or framework.

Each lib module is its own module with its own `go.mod` and `nomi.toml`,
nested in this repository, so the compiler's module excludes it and its
requirements never enter the compiler's go.mod. It is versioned with nomi's
commits, with no tags. A module that requires a sibling `replace`s it with
the sibling's directory, and requires a published commit only as a floor:
`nomi add` and `nomi update` keep every `github.com/nomi-language/nomi/lib/...`
module a project requires on one commit, the one added or the newest
(`modfetch.alignLib`), so a sibling require never needs moving when a batch
is pushed. `scripts/pin-lib.sh <commit>` moves the floors when a module comes
to need a newer sibling, and `scripts/pin-lib.sh --verify <commit>` adds
sqlkit at a pushed commit from the proxy into a fresh project and runs
sqlite.

nomi's checks test them: `TestLibModules` in `cmd/nomi` runs `nomi test` on
`lib/sql/sqlite` and `lib/sql/sqlkit`, `nomi tool sqlkit generate --check`
and `nomi test .` in `lib/sql/examples/shop`, and `go test ./...` in
`lib/sql/sqlite`, after `go mod download` there puts modernc.org/sqlite in
the Go module cache (from the network when it is missing). CI's lib job vets
and tests their Go side. By hand: `go test -C lib/sql/sqlite ./...`, and
`go vet` the same way in `lib/sql/sqlite` and `lib/sql/sqlkit`. Users add
them with `nomi add github.com/nomi-language/nomi/lib/...`. The tour links a
lib module's browser build through a workspace (see
[Tour internals](#tour-internals)).

## Host functions

A stdlib `host fn` is answered either by a VM intrinsic (tasks, channels,
collection kernels, `io.print`) or by a generated adapter.
`internal/stdlibbindings` is the one hand-maintained table: `Funcs()` for
the Go-backed modules (`std/calendar`, `std/collation`, `std/currency`,
`std/locale`, `std/money_format`, `std/plural`, `std/random`, `std/regex`,
and the formatting and case rows of `std/int`, `std/float`, `std/decimal`,
`std/duration` and `std/strings`) and `RtFuncs()` for functions over rt
values. `internal/stdlibadapters/adapters_gen.go` is generated from it.
AGENTS.md's "Adding a stdlib host function" lists the steps for a new row.

A new Go-backed module also needs:

- its package in `hostPackages` (`internal/irbuild/stdlib.go`);
- its crossings in `vm`'s `pureCrossings` when they act on nothing outside
  the machine (a typed literal's handler may only reach those);
- a row in `stdlibInventory`.

In a module lowered once for the process, a std type that a public
signature names (an enum, an opaque distinct, a carrier struct a host
function returns) needs an rt Go type and a row in `internal/irbuild`'s
`stdenum.go`, `opaque.go` or `stdstruct.go`. An interface used as a value
needs a `stdIfaceSpecs` row and an rt dispatch table. Without them, every
call whose signature names the type is reported as not supported yet.

The std modules are lowered once in import order (`stdLoweringOrder`), and a
body that calls into a module lowered after its own is refused. So a
foundational module that names a later one's type (std/int naming `Locale`)
passes the value to its host function rather than calling the later
module's functions on it (`"${locale}"` would call its `Display`).
`typeOnlyImportModules` keeps such an import from reordering the modules. In
a shared module, a function's parameter cannot be an `Iter<T>` unless it is
generic, and a generic function's defaults cannot be left out at a call.

A module written only in Nomi (no `host fn`, no `host type`) that no shared
std module imports needs none of that: add its name to `programStdModules`
(`internal/irbuild/programstd.go`) and a row in `stdlibInventory`, and it is
lowered with each program like the program's own files (`std/uuid` is).

## Standard-library adapters

A Go-backed std module keeps its public import, such as `std/regex`. The
facade is the flat `std/regex.nomi` like every other stdlib module; its Go is a
package in the compiler's module (`internal/stdregex`), reached through
`internal/stdlibbindings` rather than through a generated wrapper. The stdlib
is one Nomi module, an adapter is not separately distributable, and it
therefore carries neither `nomi.toml` nor `go.mod`.

## Why std uses `host` rather than `go`

`host` means the implementation is outside Nomi and the standard library owns
it. Where the Go code sits is a layout question the binding table
(`internal/stdlibbindings`) answers, not something the declaration spells.
That is OCaml's arrangement under one keyword rather than two:
`external length : string -> int = "%string_length"` marks a compiler
primitive and `external open : ... = "unix_open"` marks a C stub, both
`external`, with the symbol saying which.

The implementation sits in one of two places:

- **`rt`**, the runtime library the VM runs over. The language primitives:
  `String.trim`, `Map.get`, `Int.add`, `Bytes.length`, the `Iter` adapters.
- **A package in the compiler's module**: `internal/stdcalendar`,
  `internal/stdio`, `internal/stdregex`, `internal/stdrandom`,
  `internal/stdstrings`, `internal/stdcompiler`. These wrap a library or an OS
  facility, and keeping them out of `rt` puts their dependency and their
  binary size on the programs that ask for them. `std/calendar` is why a
  hello-world artifact contains no `time/tzdata`.

Why std does not use the `go` spelling:

- **It would need a Go toolchain.** A `go`-bound module makes `internal/ffirun`
  stage and build a wrapper, so a program importing it needs a Go toolchain;
  on a machine without Go, the first `nomi run` downloads one (the managed
  toolchain, about 70 MB) and every new set of bindings is a Go build.
  `internal/ffirun/hostkeyword_toolchain_test.go` asserts that no stdlib import
  takes that path.
- **It pays the FFI projection on every call.** An `rt`-backed `host fn` is
  called with the VM's own values; a `go` binding goes through the FFI
  projection, which converts each argument into a Go value and the result
  back. `Bytes` crossing as `[]byte` makes an O(1) length read cost an O(n)
  copy.
- **`rt`'s own types do not project.** `rt.Bytes` is a Go string, so the
  boundary would read it as a Nomi `String`, and `rt.Maybe[rt.Byte]` is a
  struct, so a `Maybe<Byte>` return would arrive as a record of its Go fields.
  `rt` chose its representations for a path that has no projection.

A user's `go` binding pays the same projection, which is correct: it crosses a
real FFI boundary into code the compiler does not own.

## Files

`std/fs`, `std/path` and `std/fs_testing` are lowered with each program.
std/fs's crossings are the internal module `std/fs_host` (`files` class),
answered by `internal/stdio` over a `Backend`. There are two:

- the operating system's (`osfs.go`): one implementation over `osOps` for
  the whole disk and for an `*os.Root`, with every path going through
  `ospath.go`, `/` on every system;
- an in-memory one (`memfs.go`), which resolves symlinks a name at a time.

Each `rt.Frame` carries the backend it reaches as an opaque slot
(`rt/files.go`): the machine's (`vm.Machine.WithFiles`,
`vmhost.WithFileSystem`), else the build's (the disk natively, one in-memory
file system on js/wasm, `default_js.go`). `nomi test`, in process and in a
Go-FFI wrapper, gives a test file the disk with its working directory at its
module root (`vmhost.TestDir`, `vmhost.DiskFilesAt` over `stdio.OSAt`).

`fs_testing.run` and `fs.within` replace the backend for their body
(`fs_host.run_on`, a VM intrinsic, `internal/vm/sandbox.go`, over an
`rt.FileSystem`; `within`'s is `Backend.Within`). Tasks inherit it as they
inherit `io.capture`.

A stream over a file is an rt handle (`rt.NewReader`, `rt.NewWriter`) over
the io.Reader or io.Writer stdio opens, and an `io.File` is one over its
positional reads and writes (`rt.NewFile`).

`fs_testing.conformance` holds the in-memory backend to the disk; std's
tests run it against both. A test that touches the disk does it inside
`fs.with_temp_dir` or a Go `t.TempDir()`.

## Locale data

`std/locale`, `std/plural` and the locale-aware formatting and parsing
(`internal/stdformat`: `Int.format`, `Decimal.parse_in`, `String.join_list`,
`Money.format`, `Date.format`, the skeleton generator, `Duration.format`,
...) read CLDR data that `internal/cldrgen` writes into `internal/cldrfull`:

- `root.cldr`: plural rules, parent locales, numbering-system digits, ISO
  4217 codes and their minor digits;
- `locales.cldr`: each locale's number symbols, decimal, percent and
  currency patterns, list patterns, grammatical features, currency symbols
  and plural names, Gregorian names, patterns and available formats,
  relative-time forms and duration units, only what its parents do not
  already give it.

The source is cldr-json 48.2, vendored in `internal/cldrgen/data`. The
cldr-core supplemental files are unchanged, except `currencyData.json`, cut
to what is read. `numbers.json` and `listPatterns.json` gather every
locale's file into one, with the keys cldrgen reads. `currencies.json`,
`ca-gregorian.json`, `dateFields.json`, `timeZoneNames.json` and
`units.json` are gathered the same way but hold each locale's own values
only, those its parent does not give it (cldrgen resolves them along the
same chain). `go run ./internal/cldrgen/extract <dir>` writes them all from
the unpacked npm packages (cldr-core, cldr-numbers-full, cldr-misc-full,
cldr-dates-full, cldr-units-full). `go generate ./internal/cldrfull`
rewrites the blobs; `TestGeneratedDataIsCurrent` fails while they are stale.

A program carries the locales its `nomi.toml` lists under `[i18n]` (every
locale without one), cut to the parts it reaches. `nomi build` writes that
bundle into the image (`ir.Image.Locales`, `cldrdata.Data.Select`, the parts
each crossing reads in `stdlibbindings.LocaleParts`, and the currency and
date parts a program's message texts use). `nomi run`, `nomi test` and the
REPL give the machine the same data from `cldrfull.ForProgram`. A built
program whose date skeletons are all literals (`vm.SkeletonLiterals`) and
message fields carries each one's pattern resolved per listed locale in
place of the locales' available formats (`cldrdata.Selection.Skeletons`,
resolved by `stdformat.ResolveSkeleton`, which vmhost installs as
`cldrfull.Resolver`).

A machine hands the data to the adapters on its frames' context
(`vm.Machine.WithLocaleData`, `cldrdata.From`); a Go function that reads it
takes the `*rt.Frame` first. A locale whose chain reaches no carried locale
(or only a browser build's locale whose file is not loaded) is looked up as
the source locale before root, when the program lists it (the bundle's
`source` record, `cldrdata.Data.SourceFallback`), and a ``Locale`…` ``
literal of one is a compile error (`vmhost/literals.go`'s `notCarried`).

Runners never link `cldrfull` (`TestRuntimeArtifactLinksNoFrontEnd`). x/text
is used only for BCP 47 syntax and matching and for Unicode normalization,
never inside `rt`. Its likely-subtag data is CLDR 32, older than the vendored
data, and it decides a few fallback steps (`zh-TW` to `zh-Hant`) and the
distances `Locale.negotiate` uses.

`Catalog.load` runs the compiler's own catalog checks
(`internal/catalogcheck`) while the program runs. Each message's function
carries a table of its parameters with the types the checker resolved
(`analysis.MessageTableText`, written by the IR builder), and a running
program finds the tables in the functions it carries (`vm.MessageTables`).
A built image holds only the messages it reaches, and `nomi run` walks the
same reach, so both accept the same entries.

## Collation

`std/collation`'s `Collator` compares through
`internal/stdformat/collate.go` with `internal/collation`, a UCA collator
over tables in the locale data. The root collation is a `collation-root`
record in `root.cldr`. Each locale's tailorings are `collation` records in
its section. The Chinese and Korean ones, over 64 KB each, are in
`collation-cjk.cldr`, which `cldrfull.Full` leaves out and a bundle for
listed locales reads, so only a program that lists them carries them.
Tailorings follow their own chain (`stdlocale.CollationFallbacks`).

`internal/collation/collgen` builds both when the data is generated: the
root from `internal/cldrgen/data/collation/FractionalUCA_SHORT.txt`, and
each tailoring by compiling CLDR's rules (`data/collation/rules.txt`, the
`collation/*.xml` rules of the types `cldrgen.CollationTypes` names) with a
port of ICU's CollationBuilder. `go run ./internal/cldrgen/extract
collation <dir>` writes both from the unpacked CLDR source release.

`internal/collation`'s conformance tests run CLDR's `CollationTest` files
(vendored gzipped) against the root a program carries.
`TestCollationMatchesICU` compares every type with ICU when
`NOMI_ICU_ORACLE` names a build of `internal/cldrgen/testdata/icuoracle.c`
(macOS). It skips three known differences, where Nomi follows UTS #10 and
CLDR's conformance files rather than ICU4C. ICU4C's default root orders Han
by radical and stroke, and Nomi orders it by code point. ICU orders a
precomposed Turkish `â̧` apart from its NFD form, and Nomi treats the two
alike. ICU keeps U+0901 and U+0A01 after a variable character in shifted
mode, and UTS #10 makes them ignorable. A few CLDR rule sets (`aa`, `bal`,
`cu`, `dz`, `vo`, `wae` and others, and `cs`'s `digits-after`) are not in
ICU's data, so nothing compares them.

`String.uppercase_in`, `lowercase_in` and `fold_case` are
`internal/stdstrings/casing.go`, over tables that `go generate
./internal/stdstrings` writes from the vendored Unicode `SpecialCasing.txt`
and `CaseFolding.txt` (`TestTablesAreCurrent`).

## Embedding

`github.com/nomi-language/nomi/vmhost` is the public Go API:
`Load`/`LoadSource` with options (`WithHosts`, `WithVirtualFiles`,
`WithOutput`, `WithInput`, ...), `Program.Run`, `Program.Call`,
`Program.Test`, and `Check`. The CLI, REPL, tour wasm and FFI wrapper all go
through it.

A plain user `host fn` or `host type` is answered by an embedder's host
table, keyed by the declaration's key (`frontend.HostKey`). A project's
crossing, a `go` binding's included, is named `hostadapt.ProjectName(key)`,
and a machine binds every table but std/compiler's under those names
(`hostadapt.ProjectTable`). So a project file named like a Go-backed std
module (`regex.nomi` binding `compile`) never shares a crossing with std's
rows (`TestHosts_AProjectFileNamedLikeAStdModuleRunsBesideIt`).

An embedder's own files are a `vmhost.FileSystem` (`WithFileSystem`,
`vmhost/filesystem.go`, adapted to stdio's `Backend`); `DiskFiles` and
`NewMemoryFiles` are two.

## Go FFI wrapper

`nomi run`, `nomi check` and `nomi test` on a program with Go bindings scan its
`.nomi` files for `gopkg` handles and `go package.Symbol` bindings, and
generate a cached Go wrapper that imports the referenced Go packages and holds
a host adapter for each bound declaration, keyed by its Nomi key
(`internal/ffirun`). `nomi run` and `nomi test` then run the program on the VM
inside the wrapper, which answers a crossing into Go through that adapter;
`nomi check` stops after load and analysis. Pure-Nomi programs and tests run
in-process with no wrapper. The wrapper's `go.mod`, its cache and the `go` it
builds with are described [below](#the-wrappers-module-its-cache-and-the-toolchain).

A bound Go standard library package is read from the source of the toolchain
`go env GOROOT` names, with that toolchain's build constraints for this
platform, so a binding to `strings.ToUpper` is validated and adapted like one
to the project's own package. It needs no `go.mod`: a project with none gets a
wrapper that is its own module. The toolchain's version is part of the cached
wrapper's key whenever a binding names a standard library package
(`internal/ffirun/gostd.go`).

A Go map crosses to Nomi in ascending key order. A Nomi `Map` keeps the order
its entries were inserted in, and Go iterates a map in a random order, so the
adapter (`internal/hostgen`'s `mapEntries`) collects the entries and sorts
them before inserting (`hostadapt.SortedEntries`). A string, integer or float
key, or a named type over one, sorts by `cmp.Compare`, with NaN first. A bool
key sorts `false` first. A struct key compares its exported fields in
declaration order, each by the same rules, and a `time.Time` key or field by
`Time.Compare`. Any other key type (a pointer, an interface, a channel, an
array) is refused when the adapter is generated, since its only order is an
address or a dynamic type and would differ from run to run. A Nomi `Map`
passed to Go needs no order: a Go map has none.

A Go `io.Reader` or `io.ReadCloser` result becomes a `Reader` handle whose
source is the Go value (`hostadapt.ReaderFromGo`, over `rt.NewReader`), and
an `io.Writer` or `io.WriteCloser` result a `Writer` that hands it each
write as it is made, leaving buffering to the Go value
(`hostadapt.WriterFromGo`); either closes the Go value through its own
`Close` when it has one. A `Reader` or `Writer` passed to such a parameter
reaches Go as an `io.ReadCloser` or `io.WriteCloser` that calls the
handle's own operations (`hostadapt.GoReader`, `GoWriter`, over
`rt.ReaderRead` and `rt.WriterWrite`), so Go reads from the handle's buffer
and writes in order with the program, under the handle's lock, on the frame
of the binding's call. A Go value that keeps the stream past the call reads
or writes it later on that frame. The match is by the declared Go type, so
a function that answers a concrete type (`*gzip.Reader`) needs a one-line
Go function in the project that answers the interface.

### The wrapper's module, its cache and the toolchain

A Nomi file declares `gopkg` handles and `go alias.Symbol` bindings.
`internal/ffirun` discovers them, generates a wrapper `main.go` with typed
adapters (`nomiHostTable`) under the user cache directory
(`os.UserCacheDir()/nomi/builds/<hash>/`), and runs it. `.nomi` edits need
no rebuild; Go changes invalidate the cache key. The cache is safe to
delete. Tests must set `NOMI_FFIRUN_CACHE_ROOT`: `cacheRoot()` refuses the
real cache under `go test`.

The wrapper's go.mod names the compiler module in one of two ways
(`internal/ffirun/compilersource.go`):

- A versioned `nomi` (its main module version is a tag, or a pseudo-version
  from `go install ...@version`, with no `+dirty`) requires
  `github.com/nomi-language/nomi` at that version, and Go fetches it. The
  cache key uses the version instead of hashing a tree.
- Any other build, including one from a checkout at an untagged commit,
  replaces the module with the tree it was built from (located via
  `runtime.Caller`).

`NOMI_COMPILER_SOURCE=<checkout>` forces the replace with that checkout in
either case.

A project's `go.mod` holds only its own module and dependencies. The wrapper
and `nomi build`'s FFI `nomi-vm` add the compiler's `require` and `replace`
themselves, overriding any the project wrote, and merge the compiler's
go.sum into theirs (`internal/ffirun/gomod.go`;
`TestFFI_AProjectOutsideTheRepositoryRuns`). A versioned `nomi` fetches the
compiler module at its own version through `GOPROXY`, so every release tag
must be pushed for the proxy to serve it.
`TestReleaseArchive_RunsAGoBindingFromAFetchedModule` builds `nomi` as
`scripts/release.sh` does and runs a Go binding with no checkout and no `go`
on PATH.

A bound package of a required module is read from the Go module cache
(`ffirun.GoPackageDir`). One that needs cgo is an error at its `gopkg`
(`internal/ffirun/cgo.go`), since wrappers build with `CGO_ENABLED=0`.

The `go` every build runs is `gotoolchain`'s: `NOMI_GO`, else the one on
PATH, else the managed toolchain. That is the Go release `nomi` was built
with, downloaded from go.dev (`NOMI_GO_DOWNLOAD_URL`) into
`<user cache>/nomi/go/<version>` and checked against
`internal/gotoolchain/pinned_gen.go`. `NOMI_TOOLCHAIN_ROOT` replaces that
directory; tests must set it, and the real one is refused under `go test`.
Only the CLI may download the toolchain (`gotoolchain.AllowDownload`). After
bumping the Go version, `go generate ./internal/gotoolchain` pins the new
archives; `scripts/release.sh` refuses a Go it does not pin.

## Modules

A project's dependencies are the modules its `go.mod` requires.
`internal/modcache` answers which it needs and where each is (a local
`replace`, or the Go module cache), reading only the disk. The front end's
`BuildModuleIndex`, FFI discovery and the language server use it.

`internal/modfetch` downloads missing modules through the module proxy
protocol and the checksum database with `golang.org/x/mod`, with no `go`
command. It writes `go.mod` and `go.sum` for `nomi add` and `nomi fetch`,
and edits them for `nomi add <directory>` (a `require` and a local
`replace`), `nomi remove` and `nomi update` (`internal/modfetch/edit.go`).
`nomi new` writes a project's first `go.mod` in a new directory, and
`nomi init` writes the `nomi.toml` and `go.mod` an existing directory lacks
(`cmd/nomi/init_cmd.go`).

A Nomi user never edits `go.mod` or runs `go`, so an error or hint about a
missing requirement names the `nomi` command that fixes it, never a
directive to write. A `gopkg` no go.mod provides is explained by
`ffirun.GoImportProblemFix` (`internal/ffirun/unprovided.go`), for the
checker and a run's FFI validation alike: Go code beside the file in a
directory that is not a project names `nomi init`, and a missing dependency
names `nomi add`.

The CLI installs a fetcher (`modcache.SetFetcher`), so `run`, `test`,
`check` and `build` download a Nomi module before the front end reads the
cache. The language server installs none and never downloads. Under
`go test` a download refuses unless `GOMODCACHE` is set; tests serve modules
from a `file://` GOPROXY and a fake checksum database
(`internal/modfetch`'s tests), never the network.

## `nomi build`

`nomi build` writes one executable: the `nomi-vm` binary with the program's
linked IR image appended (`ir.EncodeImage`). It is not native code; it skips
the front end at startup. `--target goos/goarch` cross-compiles.

**Pruning.** The image holds only the functions the VM's own reachability
walk (`vm.Machine.Reached`, the walk behind `Unretained`) reaches from
`main`, the boot and each `export fn` (`vm.PruneImage`). A call the walk did
not foresee fails naming the callee, never running something else.
`TestIRImage_PrunedProgramsMatchTheCommittedRecords` (`internal/vm`) runs
every corpus and tour program pruned against its record.

**File names.** The image names each source file as `go build -trimpath`
would (`ir.WithFileNames`, `vmhost`'s `imageName`): a stdlib module as
`std/<file>.nomi`, a project file by its path from the project root. It
records the project root only for a program that reaches `std/compiler`. A
Go-FFI runner recognizes an entry that declares its own bindings by that
relative name (`nomiExternKey`).

**WebAssembly.** Nothing may follow a WebAssembly module's last section, so
a wasm target carries the image inside the module (`vmrunner/wasm.go`).

- A wasip1 runner (`nomi-vm` or `nomi-vm-reactor`) declares a 4 MiB bss
  array and an initialized slot holding a magic, the array's address and
  its size (`vmrunner/image_wasip1.go`). `nomi build` finds the slot in the
  data segments (no symbols needed, so a stripped release runner works) and
  adds an active data segment at the array's address holding the image's
  length and the image, which the engine writes before Go starts. The array
  is bss below Go's heap, so it costs no file bytes, the allocator never
  reuses it, and the module needs no file access.
- A js/wasm module carries the image in a `nomi.image` custom section that
  nomi.js hands it.

**`--web`** writes a browser folder instead: the js/wasm module `app.wasm`;
`nomi.js` (the `wasm_exec.js` cached beside its `nomi-vm`, unchanged inside
a function, then the loader from `cmd/nomi/web/nomi.js`, which starts itself
as each run's module worker); `nomi.d.ts` (its TypeScript declarations, with
a typed `call` per exported function: `internal/webtypes`, from the front
end's `irbuild.Result.Exports`); and the page, plus the author's static files
from the program's `web/` folder or `--static <dir>` (`webStaticDir`). A
program that lists its locales embeds only `[i18n].web_embedded`'s and gets
one `locales/<tag>.nomil` per other listed locale, which `Locale.load`
fetches through nomi.js (`vmhost.Program.BuildWebImage`,
`internal/localefiles`; the image's message tables are written without
those locales' texts, `ir.WithConstTexts`).

`nomi run --web` (`cmd/nomi/run_web.go`) serves the generated files from a
temporary directory and the static files from where they are, on localhost.
It polls both, and rebuilds on a source change or only reloads on a static
one. The reload script (`cmd/nomi/web/nomi-dev.js`) is added to each `.html`
page only as it is served, never written.

**Exports.** A program with `export fn`s records each in the image
(`ir.Image.Exports`: the function, and std/json's `export_argument` and
`export_result` instantiated at each parameter's and the result's type,
which convert JSON text). `vmrunner.Start` boots an image once, runs its
`main`, and answers an `Instance` whose `Call(name, argsJSON)` runs one
exported function at a time on that booted program. nomi.js's `load` starts
the worker in call mode, and the js/wasm runner serves its calls through
`globalThis.nomiServe` (`vmrunner/calls_js.go`).

**Go bindings.** A project with Go bindings gets its own runner for a
WebAssembly target as for any other (`ffirun.ProjectRunner`; `--web`'s
image, nomi.d.ts and locale files come from the wrapper's `vmimage` mode,
`ffirun.BuildImageVM`). A bound package that does not build for the target
is reported at its `gopkg` with the import chain
(`internal/ffirun/target.go`). A Go binding carries no capability class:
Go's build decides.

**The wasip1 reactor.** `--target wasip1/wasm` of a program with an
`export fn` appends it to `cmd/nomi-vm-reactor` instead: the VM linked
`-buildmode=c-shared` as a WASI reactor that exports `_initialize` and the
generic call ABI `nomi_alloc`, `nomi_call`, `nomi_free`, `nomi_load` and
`nomi_main` (`ffirun.Variant`). A program without one stays a command
module. The ABI is generic because Go fixes a module's export names when the
runner is compiled, and one runner serves every program, so a program's
function names travel as data rather than as per-function exports. A project with Go bindings and an `export fn` gets the reactor
variant of its own runner (`ffirun.ProjectRunner` with `Variant.Reactor`):
the generated main imports `vmrunner/reactor`, which holds the ABI's
`//go:wasmexport` functions that `cmd/nomi-vm-reactor` imports too, and
passes its host table to `reactor.Use` from `init`. It is linked
`-buildmode=c-shared`, and the wrapper's `vmimage` mode builds its image
with the exported functions.

`nomi build-vm --reactor` (`cmd/nomi/build_vm.go`) copies out
`nomi-vm-reactor` with nothing embedded. Its image area's length is zero, so
a runner compiles it once, instantiates it per script and hands each
instance one `.nomic` through `nomi_load` (`vmrunner.LoadProgram`): one
program per instance, and a reactor with an embedded program refuses it.
Releases ship the reactor in the wasip1 archive beside `nomi-vm`.

`nomi build-vm --reactor` also writes `nomi-wasi.js` and `nomi-wasi.d.ts`
beside the reactor (`cmd/nomi/wasi/`, embedded): an ES module with no
dependency that implements the WASI preview1 imports the reactor needs
(stdio, clocks, random, a blocking `poll_oneoff` sleep, no preopens,
`ENOSYS` for any import it does not know). It offers `loadRuntime`,
`load`/`call` and `run` over that ABI in browsers and Node
(`TestBuildCommand_ReactorWritesTheWasiLoader` drives it in Node).
`nomi build --target wasip1/wasm` writes the same two files beside a reactor
with an embedded program, whose `load()` and `run()` with no argument call
`nomi_load` with length 0. That boots the embedded program and answers its
exports, and a reactor with none refuses it.

**`--no-vm`** writes the image alone as a compiled program,
`<entry>.nomic`: a header with magic `NOMIC\0\0\0`, `ir.FormatVersion`,
flags, the writer's version and the length (`vmrunner/imagefile.go`, where
Go code calls it an image file). It needs no Go toolchain; Go-FFI projects
are refused. It records the program's exported functions, so a reactor can
call them. `nomi build-vm [--compiler]` copies out the `nomi-vm` binary
`ffirun.Runner` answers. A `nomi-vm` with nothing appended runs a `.nomic`
file by path or framed on stdin (`vmrunner/bare.go`), and `nomi run` runs
one in process.

**Format version.** A field added to an IR node fails
`TestImage_EveryNodeFieldIsEncoded` until the encoder, decoder and
`ir.FormatVersion` carry it. The bump makes every `nomi-vm` refuse `.nomic`
files of the old format by name.

**Runners from a release.** Release archives ship `nomi-vm`, and `nomi
build` uses the one beside `nomi` only after checking that it comes from the
same commit. `--target` downloads, checksum-verifies and caches another
platform's runner from the same release (`internal/ffirun/prebuilt.go`). A
wasm runner's commit is read from its data section (`internal/gobuildinfo`),
since `debug/buildinfo` cannot read a WebAssembly module.

## REPL

`nomi` with no arguments keeps one live VM and links each input into it as
a new program (`cmd/nomi/repl_vm.go`, `vmhost.Session`). It is lexically
scoped across inputs, as GHCi is.

## Formatter: brace-bounded field constructs

The formatter renders anonymous struct types by width: short shapes stay flat
(`#{name: String, age: Int}`), and long shapes break onto multiple lines with
each field indented and trailing-commaed. The break decision happens at the
anonymous struct itself, so a long parameter annotation breaks its own
anonymous struct rather than just spilling the parameter list. The same rule
applies to struct-shaped enum variant payloads (`HttpError {status: Int, ...}`)
and to struct literals (named `#Point{x: 3, y: 4}` and anonymous
`#{x: 3, y: 4}`), since the surface syntax is identical. An anonymous struct
nested inside another type expression also breaks at its own column:
`#(String, #{long anon})`, `List<#{long anon}>` and
`Map<String, List<#{long anon}>>` all keep the outer container inline and flow
the inner anonymous struct multi-line. The one exception is an anonymous struct
inside a function type's parameter list (`(#{long anon}) -> R`): the function
type wraps its parameter list in a Group so the whole signature including
`-> R` is fit-checked as one unit, so a too-long signature breaks at the
parameter list rather than inside the anonymous struct, which then sits flat at
the inner indent.

Fits are tail-aware: every Group's flat-or-broken decision considers the rest
of the line that follows it, not only the Group's own content. A struct literal
whose flat form fits at its column but whose trailing siblings push the line
past the width breaks, instead of staying flat and overflowing. The rest of
the line ends at the first place it may break, and at the `{` of a
construct kept multi-line (below), so `#A{a} + #B{` measures the same whether
`#B{...}` was broken for width or kept broken from the source. Trailing
comments (`x = 1 // explanatory note`) are invisible to fits, so the formatter
does not break code to make room for a comment; the comment can run past the
width instead.

Anonymous struct types and struct-shaped variant payloads keep a multi-line
shape: if the source had fields on more than one line, the multi-line shape is
preserved even when it would fit flat. This is the same rule as for `fn`
bodies: typing a brace, pressing enter and saving does not collapse the layout
just made. Literals follow Prettier's rule for objects instead (below): a line
break right after the opening bracket keeps one broken.

The preserved shape is local; it does not force the surrounding constructs
(parameter lists, call argument lists, struct literals containing it) to
break, so a call can hug it (`f(#Point{` on one line). The exception is a
surrounding call argument list or parameter list already written one element
per line, its first element on a line below its opening bracket: it stays that
way when it holds an element that breaks whatever the width. Otherwise a list
broken for width would hug its literal on the next format. The same holds for
an or-pattern written one alternative per line, the short form of a block of
one statement (`if`, `else`), and a case arm's body below its `->`
(`keepsBrokenLines` in `internal/format/list_comments.go`).

## Formatter: one-line `if` and binding `else`

A guard, a plain `if` with no `else` whose block is one statement with no
comment, and a binding `else` whose block is one statement, are written on
one line when the whole statement fits the line (`emitIf`,
`oneLineIfMaxWidth` and `emitPatternBinding` in `internal/format/emit.go`).
The one-line form is a Group, and the renderer decides it as it decides any
Group: from the column the statement starts at, its indentation counted,
and the rest of the line after it, against the 100-column width. A `fits`
check of the flat form against 100 columns first rejects a form that holds a
forced break (a `case`, a block of several statements, a stacked pipe).

A plain `if`/`else` with two one-statement branches has one more limit: its
flat form must be at most 50 columns (`singleLineValueIfMaxWidth`, rustfmt's
`single_line_if_else_max_width`), whatever room the line has. An `else if`
chain is always broken.

## Formatter: a line break after a literal's opening bracket

A list, vector, set, map, tuple or struct literal, and a list, vector, set,
map or struct pattern, whose source has a line break between its opening bracket and its
first element stays broken, one element per line, even when it would fit on
one line (`brokenAfterOpen` in `internal/format/list_comments.go`). It is
Prettier's rule for objects, and the author joins the literal again by
deleting that one line break. Only that break counts: `[1,\n 2]` and
`#Point{x: 1,\n y: 2}` join when they fit. The parser records the line of the
opening bracket on each literal (`Line`), and the formatter compares it with
the line its first element starts on, the `..` of a leading spread included,
so the flag needs no field of its own. The broken form puts the first element
on the line below the bracket, so the next format finds the same break and
the layout is stable. Without that break the width and depth rules decide. A
list literal with a spread (`[a, ..rest]`, `[..xs, b]`) and a list, vector or
set pattern with a `..` are written on one line as before, and every other bracketed form
(call arguments, parameter lists, type argument lists, pipes) is laid out by
width alone. A kept-broken literal is local, as a struct literal written
across lines is, so a call hugs it (`f([` on one line).

A kept-broken list, vector or set whose elements are all number literals is
filled (below), broken even when it fits: the fill's own output breaks after
the bracket, so a list filled for width stays filled. A list of anything else,
strings included, is written one element per line, so a board written one row
per line keeps one row per line.

A lambda body written in braces whose first statement starts on a line below the `{` stays a block,
each statement on its own line, however short; this is Prettier's rule that
a line break after an object literal's `{` keeps it expanded. A braced body
whose contents start on the `{` line (`fn x -> { x + 1 }`) and a bare body
(`fn x -> x + 1`) are laid out by width, one expression going on the
parameters' line without braces when it fits. When it does not fit, the
formatter writes the body as a braced block below the parameters, as
rustfmt writes a closure, wherever the lambda stands: a call argument, a
named argument, a pipe or `then`/`tap` stage, a binding, a struct field or
a list item (`openBraceWhenBroken` and `closeBraceWhenBroken`, inside the
lambda's own Group). An `if` that holds `break`, `continue` or `return`
always goes there, broken. The parser builds the same tree for
`fn x -> { e }` and `fn x -> e`, a `Block` holding one `ExprStmt`, and records the
`{` line and the first statement's line, which is all the formatter reads
(`lambdaKeepsBlock` in `internal/format/emit.go`). So the braces the
formatter adds stay on later runs, even after the body shrinks to fit the
parameters' line; delete the line break after the `{` to let it go back.
A block as a call's last argument hugs its `)` (`})`).

## Formatter: filled literal lists

A list, vector (`#[...]`) or set (`%[...]`) literal too wide for its line
breaks after its opening bracket. When every element is a number literal
(an Int, Float or Decimal literal, alone, after a unary `-` or in
parentheses the formatter drops), the formatter then fills: it packs as
many elements on each line as fit the width, each followed by `,` (the
last one too), and puts the closing bracket on a line of its own. Any other
element keeps the one-element-per-line layout: a string, codepoint or
boolean (a list of those is usually read one element at a time, as
messages or the rows of a grid), a name, a dot variant (`.Red`), a call, a
compound literal or a lambda. So does a spread, a comment anywhere in the
list, and every map literal. The packing is greedy, measured in display
columns (`textWidth`), with no alignment into columns; an element wider
than a line takes a line of its own. It is decided when the list renders,
from the indent its elements start at (`filledList` in
`internal/format/fill_list.go`), so it depends on the syntax tree, the
list's position and whether the source breaks the line after its opening
bracket, which keeps it broken and filled even when it fits. The derive and
impl conformance lists pack their entries with the same function
(`packGreedy`).

## Formatter: comparison and boolean operators

A comparison (`==`, `!=`, `<`, `<=`, `>`, `>=`), `and` or `or` may start a
continuation line, so `emitBinary` writes one as a group whose break is a
line break before the operator, the right operand one indent in. The
renderer breaks the outermost group first, so a long comparison breaks
before its operator before it breaks inside a call on either side. A chain
of the same `and` or `or` (`a and b and c`, left-nested) is one group
(`emitBinaryParts`), so a chain that breaks puts each operator on its own
line. The operator stays on the line, with no group, when either operand
already spans lines (a lambda's block: `}) == 3`), when the left operand
is a pipeline (its last stage is what the operator follows), or when the
right operand is a bracketed literal, which breaks inside its brackets
(`== [`).

## Formatter: compound depth

A list, vector, set, map or struct literal, or a list, vector, map or struct
pattern, three compound levels deep breaks one element per line even when it
fits, since three levels of brackets on one line are hard to match up
(`maxCompoundDepth` and `compoundDepth` in `internal/format/emit.go`). Each
of those literals and patterns adds a level. A call (`Ok(...)`), an enum
pattern's payload, a tuple, an `as` or `or` pattern and parentheses add
none but pass their contents' depth through, so `[#("a", #[#[0, 1]])]` is
three deep. Only the literal or pattern that reaches the depth breaks for
it: its elements are laid out on their own merits, by width and by their
own depth, so `[#R{p: #P{x: 0, y: 0}, n: 1}]` breaks the list and keeps
`#R{p: #P{x: 0, y: 0}, n: 1}` on one line inside it.

## Formatter: comments in lists

A comment inside a bracketed, comma-separated list belongs to one of its
items (`ast.ItemComments`): a comment on its own line, or after the opening
bracket, goes above the next item (`Before`); one ending the line of an item
or its comma goes after that item's comma (`Trailing`); one on its own line
after the last item goes below it (`After`). A list item that is a node keeps
them on its `TriviaCarrier.ItemComments`; a parameter, type parameter and
struct pattern field have a `Comments` field. A map entry's comments are its
key's, and a list whose node has an `EndTrivia` (list, vector, set, map and
struct literals, list, vector, set and map patterns) keeps the comments before its closing
bracket there. A call or parameter list with no item keeps its comments in
`Call.EndTrivia` or `ParamsEndTrivia`. The parser's `listComments` places
them as each list's loop walks it (`internal/parser/list_comments.go`).

The formatter writes a list holding a comment one item per line
(`emitCommentedList`), each comment where it was, and with no trailing comma
where the list's syntax takes none: a lambda's parameters, type arguments
and type parameters, a tuple or variant pattern, a tuple destructure, a list,
vector, set or map literal ending in a spread, and a call with one argument. Parentheses around an
expression holding a comment stay, the comment inside them. A lambda header
whose only comments each end the line of a parameter other than the last
keeps its own layout, the first parameter on the `fn` line.

## Formatter: comments with no slot

The parser keeps most comments as trivia on the construct they sit in: a
statement's leading and trailing comments, the comments before a closing
`}` (`EndTrivia`), a struct field's leading comments, a list item's comments,
and so on. A comment anywhere else, such as after a `with` statement's `=`,
after a list spread's `..` or inside the parentheses around a pattern, has no
slot of its own. `parser.ParseFile` gives each such comment to the node
nearest it (`attachDangling`): inside the innermost node whose extent
contains the comment, it goes after the last node that ends before the
comment (`DanglingAfter`), else before the first node that starts after it
(`DanglingBefore`). The formatter writes a comment before a node on the line
above it when the node starts a line, and otherwise at the end of the line (a
`LineSuffix` document, written just before the next line break). A comment
after a node goes at the end of the line the node ends on. A comment that
cannot end its line, because the line already ends in a comment or in an
opening bracket or `|`, goes on a line of its own above the next line of
code, at that line's indent when it follows an opening bracket, where it
reads back as the first item's comment. So `with App.logger = // why` then
`Silent` becomes `with App.logger = Silent // why`.

## Iteration callbacks

The closed set of functions whose callbacks accept `break` and `continue` is
listed in `internal/analysis/iter_sensitive.go`, and the analyzer rejects the
keywords anywhere else.

## Unimplemented syntax

A generic `typealias Name<T> ...` stops in the parser. The AST has no field for
a type-parameter list: `ast.TypeAlias` carries `Name`, `Public`,
`TargetTypeExpr` and `Bounds`.

## `or` patterns

`A or B` is `ast.OrPattern`. The builder makes each name the alternatives
bind one symbol, defined at every alternative's site
(`builder.bindPatternName`), and the checker compares the alternatives' name
sets and types (`internal/analysis/or_pattern.go`). Coverage expands an `or`
into its alternatives in each column of the constructor matrix.

The IR builder tests the alternatives in order against one value
(`internal/irbuild/irorpattern.go`). An alternative that matches copies each
name into a join temporary and jumps to the pattern's success block, where
each name gets its one `ir.Bind`; so an arm's guard and body are lowered once.
A parameter's straight-line destructuring prologue cannot branch, so it holds
the value an `or` inside a parameter matches, and the body's builder tests it
before the body.

## Captures

The lexer reads `&` written against a name, `(`, `#`, `%`, `[` or `.` as a
CAPTURE token, and `&` with a number as a parameter token. The parser
(`internal/parser/captures.go`) reads one postfix-level operand after the
`&` and refuses a body that is no call,
parenthesized expression or literal. The body is an `ast.Capture`'s; its
`&N`s are `ast.PlaceholderParam`s, except that the `&N`s of a partial
capture's call are written as `ast.Placeholder`, the call's open arguments,
so the checker's and the builder's partial-application paths read the
call as they read any call (`ast.Capture.PartialCall`).

The checker (`internal/analysis/captures.go`) types a partial capture as
its call, and any other as a lambda whose parameters the expected
function type gives, with each `&N` read as parameter N. It keeps the
captures it is inside, which a lambda's body resets, to report nesting.
An `&N` outside every capture is found by a walk of the file's syntax
(`strayPlaceholders`), which writes the help's capture from the nodes
around it.

The IR builder lowers a capture as the lambda it stands for
(`internal/irbuild/capture.go`): the body is the capture's own
expression, lowered with each `&N` read as the lambda's parameter
(`holeSubst`), so nothing runs when the capture is made. A partial
capture's lambda (`irpartial.go`) takes the callee's parameters at the
open slots, with their defaults and names, and its body is the call with
the written arguments in place, written by name in evaluation order when
that is not their slots' order.

The formatter writes `&` against the body and keeps a parenthesized
body's parentheses, which `emitGroupedExpr` would drop: `&(f(&1))` is no
partial and `&f(&1)` is one.

## Test harnesses

AGENTS.md's "Test" section holds the commands, the verification cadence and
the golden-file rules. This section describes each harness that holds the
implementation to a property, with its commands and environment variables.

### A program the front end accepts must lower

`go test ./vmhost -run '^$' -fuzz '^FuzzFrontEndAcceptsSoItLowers$' -fuzztime 5m`
mutates the corpus files, tour blocks, spec programs and generated programs
(`vmhost/lowering_gen_test.go`). It checks each as `nomi check` does,
without running it, and fails on one the front end accepts and the IR
builder declines, or on a compiler panic. Under plain `go test`,
`TestFrontEndAcceptsSoItLowers` checks the generated programs, and
`TestKnownLoweringGaps` pins each known decline in `knownLoweringGaps`
(`vmhost/lowering_gaps_test.go`) by a reproducer. The generator avoids those
shapes, so remove a gap and its avoidance together when it is fixed.

A test about how a blocked program is reported (`nomi run`, `nomi test`,
`nomi check`, the REPL, exports, the language server) blocks on a planted
decline: a call to `planted_decline`, which `irbuild.PlantDeclineForTest`
makes the builder decline. It never blocks on a real gap, which a fix would
close.

### Decline sites

`testdata/lowering-declines.txt` lists every place the builder can decline a
body, one line per site, with its class and a reproducer or reason. The
class says whether a suite reaches the site, it is dead because the checker
rejects what would reach it, it is a gap found and pinned, or it is
undecided. `internal/declinesites` finds the sites by reading
`internal/irbuild`'s source (its package comment gives the rule), and
`TestDeclineSitesAreListed` fails when a site is added or removed without the
file.

`NOMI_REGENERATE_EXPECTATIONS=1 go test ./internal/declinesites -run TestDeclineSitesAreListed -count=1`
rewrites the list and keeps each site's class and note; classify a new site
by hand. `NOMI_DECLINE_COVERAGE=1` instead runs the suites that hold
programs to lowering, with coverage of `internal/irbuild`, and records which
execute each site. That takes about ten minutes, including the whole irbuild
package: add `-timeout 0`, and `NOMI_DECLINE_PROFILES=<dir>` to keep the
profiles there or, alone, to reread them. An unreached site is a place to
look for a gap: write the program that reaches it, and pin it in
`knownLoweringGaps` if the front end accepts it.

### A program that lowers must run

`go test ./vmhost -run '^$' -fuzz '^FuzzLoweredProgramsRun$' -fuzztime 5m -parallel 4`
(`vmhost/run_fuzz_test.go`) runs each input's `main`, or its test cases,
with no input, its output in a buffer and a step budget
(`vm.Machine.WithLimits`). A Nomi trap, a failed assertion and an `Err` from
main are the program's own outcomes. It fails on:

- a Go panic or a bytecode compiler panic;
- a machine limit reached mid-run;
- a loop-free program that uses its budget;
- two runs of a program with no clock, randomness or concurrency that
  differ, or such a program's `main` running differently from the image
  `nomi build` writes.

A program that may loop and uses its budget is skipped, and so is one whose
effects reach outside the machine (files, `std/compiler`, Go bindings).
`TestLoweredProgramsRun` runs the generated programs and every seed with a
`fn main` (about 13 seconds), and `TestKnownRunGaps` pins each known crash in
`knownRunGaps` (`vmhost/run_gaps_test.go`) by a reproducer.

### The feature × context matrix

The generator and the fuzzers find a gap by chance; the matrix
(`vmhost/feature_matrix_test.go`) looks for one on purpose. A feature is a
small construct with a known value (a literal, a declared type, a function
value, an existential, an `Iter` chain, a pattern, a call with named
arguments, a derived impl). A context is a place the value stands (a
binding, an argument, a `case` arm, a list element, a lambda, a `once`, a
task body, a test, a `defer`, a `with` write, another file).

`TestFeatureContextMatrix` (about 10 seconds) builds every feature in every
context, and a fixed twelfth of the triples (a fragile feature in two
contexts). Each program must be rejected with the text the matrix expects
for it, or lower and print the feature's value. `NOMI_MATRIX=full` checks
every triple (about a minute), `NOMI_MATRIX_ONLY=<text>` the cells whose
name holds the text, and `TestFeatureContextMatrixRotating` 60 more triples
a day. A new feature or context is one entry in `mxFeatures`, `mxWraps`,
`mxShells` or `mxPlacements`. A pair the type system makes invalid gets a
tag or an `mxCheckerRules` entry that says why. The matrix's findings are
pinned in `vmhost/lowering_gaps_matrix_test.go`.

### Debug machines run programs as plain ones do

`TestExpectation_ADebugMachineRunsEveryProgramAsAPlainOneDoes`
(`internal/expectation`) runs every fourth corpus file and tour block, and
every deliberately failing fixture, on debug machines, and compares each
transcript with its committed record. `NOMI_DEBUG_IDENTICAL=full` runs them
all. `vmhost`'s `TestSpecProgramsOnADebugMachine` does the same for the
spec's programs.

### Load order does not change a program

`TestLoadOrderDoesNotChangeAProgram` (`vmhost/load_order_test.go`, about 6
seconds) loads a sample of seeds and generated programs in two child
processes, one in order and one in reverse. It fails when a program's
declines, unsupported diagnostic or run transcript differ.
`NOMI_ORDER_COUNT=100000` checks every seed (about 90 seconds).

### Every expression has a type after checking

`analysis.UnresolvedExprs` lists each value expression of a checked file
with no type in `FileAnalysis.ExprTypes`, a nil one, or an unsolved variable
as its own type (one nested in a type argument, as in `[]`'s `List<?1>`, is
allowed). It runs in tests only. `vmhost`'s `checkLowers` reports it beside
the builder's declines, so `TestFrontEndAcceptsSoItLowers` and the lowering
fuzz target name a checker skip at its source. `TestSeedExprsAreTyped` and
`TestStdlibExprsAreTyped` hold the corpus, tour, spec and stdlib to it. A
known skip is pinned in `knownCheckerGaps` (`vmhost/checker_gaps_test.go`)
with a reproducer that `TestKnownCheckerGaps` checks; a fix removes its
entry in the same change.

### `nomi fmt` keeps meaning

`TestFormatKeepsMeaning` (`vmhost/format_meaning_test.go`, about 4 seconds)
formats every tracked `.nomi` file, tour and spec block, corpus seed and
generated program, and two layout variants of each
(`vmhost/format_layout_test.go`: respaced, broken across lines, commented,
parenthesized, renamed long). It fails when the output does not parse, its
syntax tree or comments differ (`format.SameMeaning`), a second format
changes it, or the front end accepts one of source and output and rejects
the other. `go test ./vmhost -run '^$' -fuzz '^FuzzFormatKeepsMeaning$' -fuzztime 5m -parallel 4`
fuzzes the same check. `TestKnownFormatGaps` pins each known break in
`knownFormatGaps` (`vmhost/format_gaps_test.go`) by a reproducer that fails
once it is fixed.

### Incremental checking

An incremental check must answer what a full check answers. The seam is
`analysis.DocumentManager.Recheck` (`internal/analysis/document_program.go`):
it takes a `CheckedProgram` and an edit and answers the program after the
edit, which must be what `CheckProgram` builds from the edited texts (see
[Language server analysis](#language-server-analysis)).

`analysis.DumpProgramForTest` renders a checked program as text: each file's
syntax errors, diagnostics in front-end order, analysis and syntax tree, the
program's own errors, every `once` with its type, and the diagnostics
`nomi check` prints (`TestCheckProgramPrintsWhatTheFrontEndPrints` holds
that list to the front end).

`TestIncrementalMatchesFull` (`internal/analysis/incremental_test.go`, about
13 seconds) applies fixed edit sequences to `orderProject`, small projects
the test declares (layered imports, message catalogs, dispatch, app types)
and the multi-file corpus directories. After each edit it compares the
recheck's dump with a fresh full check's, byte for byte.
`TestIncrementalHarnessCatchesAStaleResult` proves a stale recheck fails it.

`go test ./internal/analysis -run '^$' -fuzz '^FuzzIncrementalMatchesFull$' -fuzztime 5m -fuzzminimizetime 5s -parallel 4`
mutates a project file and edits it the same way, and
`TestIncrementalMatchesFullSample` (about 2 seconds) runs a fixed sample of
those edits under plain `go test`. Its `messages` project holds catalogs on
disk: an edit step whose key ends in `.toml` writes that input and rechecks
with an input edit, and `TestOpenDocumentCatalogEditsMatchFreshBuilds` holds
open documents to fresh builds through the same edits.

### The language server survives typing

`TestLSPSurvivesTyping` (`internal/lsp/typing_test.go`) types a fixed sample
of files into the server and fails on any panic it recovers.
`NOMI_LSP_TYPING=full` types every tracked `.nomi` file and tour block
instead (about 7 minutes split four ways with `NOMI_LSP_TYPING_SHARD=k/4`),
and
`go test ./internal/lsp -run '^$' -fuzz '^FuzzLSPSurvivesEdits$' -fuzztime 5m -fuzzminimizetime 5s -parallel 4`
mutates them. A known panic is pinned in `knownTypingGaps` with a
reproducer.

### Rotating sets

The fixed inputs above are the regression baseline. Beside them, tests
check a rotating set from a start seed that changes every UTC day
(`internal/rotation`), so each day checks inputs no earlier run did:

- `TestFrontEndAcceptsSoItLowersRotating` checks 150 more generated programs;
- `TestLoweredProgramsRunRotating` runs 150 more;
- `TestFormatKeepsMeaningRotating` checks two more layout variants of every
  format input;
- `TestLSPSurvivesTypingRotating` types five more documents of at most 400
  lines;
- `TestIncrementalMatchesFullRotating` runs six more edit sequences;
- `TestFeatureContextMatrixRotating` checks 60 more matrix triples.

Each of the first five adds 2 to 4 seconds, the incremental one under one.
The log names the start seed. `NOMI_GEN_SEED=<n>` pins it and makes the run
repeatable, and `NOMI_GEN_COUNT=<n>` changes how many seeds the set holds. A
failure there says it came from the rotating set and prints its seed and a
command that checks exactly that program, variant (with
`NOMI_GEN_INPUT=<name>`) or document. AGENTS.md says how to treat such a
failure.

### Scale

`internal/projectgen` generates a multi-file project from a seed and a line
count: hub files most files import, unit files of 50 to 300 lines in
clusters with chains and import cycles, an entry and test files. Every
project checks with no diagnostic, runs, and passes its tests
(`TestGeneratedProjectsAreClean`, at about 1k and 10k lines). To open one in
an editor:

```
NOMI_GENPROJECT_DIR=/tmp/gen NOMI_GENPROJECT_LINES=50000 go test ./internal/projectgen -run TestWriteGeneratedProject -count=1 -v
```

`TestEditWorkStaysFlatAsAProjectGrows` (`internal/analysis`, under a
second) counts the files whose bodies each kind of edit re-checks
(`BodyChecksForTest`) at about 1k and 10k lines. A body-only edit re-checks
the edited file alone, and a signature edit the edited file and the files
that import it. It also counts the program-wide passes' visits to project
files (`CountProgramWorkForTest`): a body-only edit's reductions visit the
edited file once, at every size, and the recordings a dependents recheck
looks up to drop duplicates grow no faster than the project. It pins, with a
comment, the work that still grows with the project: the full check after an
impl is added.

The table of time and allocations per operation (check cold and warm,
`nomi check`, the language server's edits and lowering, `nomi run`, the heap
a kept program holds) at 1k, 10k and 50k lines and on the stdlib takes about
two minutes:

```
NOMI_SCALE_TABLE=1 go test ./internal/scalebench -run TestScaleTable -count=1 -v -timeout 0
```

`NOMI_SCALE_SIZES=1000,10000` picks the sizes. The same operations are Go
benchmarks for profiling one:
`go test ./internal/scalebench -run '^$' -bench 'Scale/50000/signature_edit_hub' -cpuprofile cpu.out`.

### CI

CI (`.github/workflows/test.yml`, on pushes to `main` and on pull requests)
runs `go vet ./...` and `go test ./...` with `internal/irbuild` as its own
job, builds the tour bundle and runs `TestTourWasm*` against it, vets and
tests the Go side of the `lib/` modules in their own job, and runs `make
test-vscode`'s tests. It does not run the tree-sitter tests. Two Windows
jobs run the same `go vet` and `go test`, irbuild apart, with no Node and
with `core.autocrlf` off so golden files keep LF.

### Golden files beyond the expectations

AGENTS.md lists the `testdata/expectations/*.expect` files, their
regeneration commands and the rules for changing a golden file. These are
the others.

**`vm-corpus-programs.txt` and `vm-corpus-reports.txt`** list the corpus
files `internal/vm`'s harnesses compare whole, as programs and as test
reports. The last regeneration command in AGENTS.md rewrites them. Every
tour and failure record must compare, so those populations have no list. A
corpus file leaving a list stopped comparing and needs a named cause. No Go
test pins a population count, and tests name a tour block by a substring of
its code (`tourBlock(t, "pipes.md", marker)` in `internal/vm`), never by its
`chapter:L<line>` id.

**`internal/dap/testdata/*.golden`** are scripted debug sessions. Each test
in `internal/dap/session_test.go` and `eval_test.go` plays a client against
the server in process and records every request, response and event, with
paths normalized. `NOMI_REGENERATE_EXPECTATIONS=1 go test ./internal/dap -count=1`
rewrites them; a moved transcript needs a named reason like any golden file.

**`vm-retained.txt`** lists every function the builder retains over the
corpus, with whether the VM ran it on synthesized arguments
(`TestIRRetainedPopulationRuns`). A function ran when the machine entered
its body (`vm.Machine.WithEntryCounts`, which compiles an `enter` at pc 0 of
every function, and `Entries`) and the run did not end in a machine refusal:
a construct the machine runs no code for, an undeclared local, a callee no
module retained, or a crossing with no binding. A trap, an `Err`, a `todo`
or a limit is the body's answer.

A dispatched call whose receiver's type has no retained impl
(`vm.DispatchMiss`) counts as a missing callee, unless the receiver is not a
value of the operand's declared type, which the machine can decide only for
a concrete type. Every dispatched operand today is an interface value, so
every such miss is LINKING. The probe hands an interface-typed parameter or
field a value of a type the program retains an impl of, so such a miss is a
real gap. A function not entered on any argument is in the `PROBE` bucket.

A counting machine also refuses, at a call from Go, a scalar argument of the
wrong kind, which is what lets `TestIRParamShapeAgreesWithTheVM` catch a
wrong recorded scalar shape. A machine without counting compiles no `enter`
(`TestEntries_AMachineWithoutCountingCompilesNoEnter`).

A new corpus file or a builder change moves the list. Regenerate it with
`NOMI_REGENERATE_EXPECTATIONS=1 go test ./internal/irbuild -run '^TestIRRetainedPopulationRuns$' -count=1`
(the whole-package regeneration in AGENTS.md also rewrites it) and name each
moved function's cause. A function that ran and no longer runs fails by
name.

**`vm-std-retained.txt`** is the same list for the cached std modules, keyed
by the file under `std/` and the function's index name
(`calendar.nomi:Date.Add<Days, Date>.add`), from
`TestIRRetainedStdPopulationRuns`. A change to `std/` or to how the builder
lowers it moves it. Regenerate with
`NOMI_REGENERATE_EXPECTATIONS=1 go test ./internal/irbuild -run '^TestIRRetainedStdPopulationRuns$' -count=1`.
`TestIRParamShapeAgreesWithTheVM` and its `ForStd` counterpart read their
expected `ran` counts from these two lists.

## Grammar checks

AGENTS.md's "Grammar and editor extensions" holds the checklist after a
grammar change. Two of its checks have rules worth knowing.

`go test ./internal/parser -run TestTreeSitterParsesWhatTheParserAccepts`
parses with tree-sitter every tracked `.nomi` file and every tour and spec
block the Go parser accepts, plus the line-break cases in `lineBreakInputs`.
It fails on each one with an ERROR or MISSING node, or with a statement list
(top level, block, `//!` prompt, case or else arms) whose statement count
differs from the Go parser's, unless `treeSitterParityGaps` pins it with a
reason. It also parses each malformed source in `rejectedInputs`, which the
Go parser must reject, and fails on one tree-sitter reads with no ERROR or
MISSING node. It runs the CLI through `scripts/tree-sitter.sh` and skips
when `npx` or a cached copy of the pinned CLI is missing.

`scripts/tree-sitter.sh test` checks the `// ^ capture` assertions in
`tree-sitter-nomi/test/highlight/*.nomi` against
`tree-sitter-nomi/queries/highlights.scm`. `make test-nvim` checks which of
`discards.nomi`'s tokens read as comments, and which of `delimiters.nomi`'s
read as `@type`, against the Neovim query generated from Zed's. Those
fixtures are tracked `.nomi` files, so they must parse, be formatted and
type-check (`TestWorkspaceFixtureDiagnosticsAreQuietWhenExpectationsMatch`
in `internal/lsp` analyzes them). A caret can only point at a column three
or more past the comment's indentation, `// <-` points at the indentation
itself, and an assertion separated from its line by a blank line checks the
blank line. `nomi fmt` indents a comment after a line ending in `{` into the
block.

## Editor development setup

AGENTS.md's "Grammar and editor extensions" holds the checklist after a
grammar change and the rule for publishing the grammar. This section is the
setup for running each editor against this checkout.

**Zed dev extension.** For a dev install Zed uses `editors/zed/grammars/nomi/`
(gitignored) as the grammar checkout. It requires that directory's `origin`
to equal `extension.toml`'s `repository`, tries `git fetch origin <rev>` (a
failure is ignored), then runs `git checkout <rev>`. Run
`scripts/sync-zed-grammar.sh` in any fresh clone or worktree, and after
grammar changes. It makes that directory a git repository with the
published origin whose `dev` branch holds this checkout's
`tree-sitter-nomi/`. When the pinned rev's files equal the local grammar,
`extension.toml` is left alone; otherwise the script points `rev` at the
local commit and says so. Do not commit that rev:
`scripts/sync-zed-grammar.sh --restore` puts the committed one back, and a
publish overwrites it. Then run "zed: install dev extension" and select the
`editors/zed/` directory itself. Install the LSP with
`go install ./cmd/nomi-lsp` (Zed launches `nomi-lsp` from PATH).

**Helix.** `make dev-helix` links your Helix config's Nomi queries to this
checkout and installs a `languages.toml` block whose grammar source is this
checkout's `tree-sitter-nomi/` path, so local grammar changes need no
publish. `make install-helix` copies the queries instead, for people who
only use Nomi.

**Neovim.** Load `editors/nvim` from this checkout (lazy.nvim `dir =`) and
run `make dev-nvim` to compile `editors/nvim/parser/nomi.so`.
`make install-nvim` copies a snapshot into Neovim's package directory, for
people who only use Nomi. Nothing under `plugin/` or `ftplugin/` may require
neotest or nvim-dap at load time. The test keys require neotest at keypress
only when it is installed, and the debug commands require nvim-dap at
keypress (`lua/nomi/dap.lua` registers its adapter when lazy.nvim loads it).
`make test-nvim` runs the plugin's headless checks
(`editors/nvim/tests/run.lua`, with neotest, nvim-dap, lazy.nvim and
snacks.nvim stubbed); CI does not run them. See `editors/nvim/README.md`.

**Local editors after a change.** `make dev-editors`
(`scripts/dev-editors.sh`) installs `nomi` and `nomi-lsp` from this
checkout, runs the Neovim and Helix dev setups, syncs Zed's grammar
checkout, says when Zed's dev extension must be reinstalled, and rebuilds
and installs the VS Code extension when `code` is on PATH.
`scripts/git-hooks/post-merge` runs the parts a merge into `main` needs (Go
or `std/` changes, grammar or editor changes, `editors/vscode/` changes). It
acts only on `main`, or on the branches listed in
`git config nomi.editorBranches` (space-separated, for example `main next`
when work lands on a local branch first), so agent worktrees, which share
the clone's config, are unaffected. `scripts/git-hooks/pre-push` refuses any
push to `main` (the grammar mirror's excepted) that `make publish-main` does
not make. Enable both once per clone with `make enable-hooks`.

**VS Code.** `make install-vscode` builds `editors/vscode/nomi.vsix` with
`vsce package` and installs it with `code --install-extension`; never
publish it. `make test-vscode` runs its unit tests, which include tokenizing
every `.nomi` file under `tests/` and `std/` with the grammar, and its
grammar assertions (`editors/vscode/test/grammar/syntax.nomi-test`).
`npm --prefix editors/vscode run test:smoke` runs the extension in a
downloaded VS Code against `nomi` and `nomi-lsp` built from the checkout.
Test at Cursor finds the enclosing test by scanning text
(`src/testLine.ts`), since VS Code has no tree-sitter. See
`editors/vscode/README.md`.

**bat.** `cp editors/bat/nomi.sublime-syntax "$(bat --config-dir)/syntaxes/" && bat cache --build`.

**Publishing the grammar.** `scripts/publish-grammar.sh` builds its commit on
the mirror's tip rather than on a `git subtree split`, which keeps
publishing working after `next` is squashed into `main`. `make publish-main`
runs it over ssh whenever `tree-sitter-nomi/` differs between `origin/main`
and `next`.

## Tour internals

AGENTS.md's "The tour and stdlib reference" holds the rules an author
follows: the words a ` ```nomi-run ` fence may carry, expect blocks, and how
the Examples pages are generated. This section is how blocks are run and
shown.

### Running a block

A block runs against an in-memory file system, never the disk. Each of its
`// FILE: <name>` sections that is not a Nomi source or `nomi.toml`
(`// FILE: notes.txt`) is a file it starts with, by its path from `/work`.
The tour's editor shows it as a plain-text tab, and the doctest, the tour
wasm and the expectation harnesses all seed it (`vmhost.DataFiles`).

An `error` block fails to compile or stops while it runs (a `todo` reached,
a trap, an `Err` from `main`). Its expect block is `doctest.Shown`
(`todo reached at main.nomi:6: ...`), the same text as the page's
`showOutput`, and the page marks the block "Expected error".
tour.expect records a block that stops at run time with exit 1 and its
failure on stderr, as `nomi run` prints it, and `internal/vm`'s
whole-program harness excludes a record with a nonzero exit
(`candidateIDs`).

A file in a live example is editable only when an edit can change what it
prints. Go files, `go.mod`, `go.sum` and a `nomi.toml` whose only table is
`[module]` are read-only by kind (tour-client.mjs's `readOnlyReason`). For a
block on the in-memory file system, a successful open of a data file's
contents counts as a read for the `read-only:` checks; a listing or metadata
does not.

The tour's wasm reaches nothing outside its worker: std/fs goes to an
in-memory file system, and the stdlib has no networking module
(`cmd/nomi-wasm/browser_build_test.go`). Memory is capped at 1 GiB
(`internal/wasmmem`) and call depth at 1,000 under js/wasm
(`rt/calldepth_js.go`). `tour/public/_headers` keeps a hash-pinned
`script-src`, which `csp-audit.mjs` checks against the built HTML.

### Manual blocks

A manual block's run gets `MANUAL_RUN_BUDGET_MS` (60 s) instead of
`RUN_BUDGET_MS` (6 s) in `tour-client.mjs`. Until the first run its output
panel shows its expect block, labelled "Recorded output. Press Run to run
it.", over the files as the block holds them (a tool's generated files as
committed), and the page asks the worker only for the analyzer's tokens (its
`sem` op). Ctrl+Enter runs it as the Run button does, and that button sits
in the block's output header. The build carries the expect text in a hidden
`span[data-nomi-recorded]` after the block's code (`rehype-shiki.mjs`), so a
manual block needs an expect block (`TestTourDoctests`). The doctest and
`TestTourWasmAnswersTheTourBlocks` compare the report of a manual block's
tests with its expect block.

`npm --prefix tour test` loads a manual block into headless Chrome with a
fake worker and holds it to that (`tour/test/`; it skips without Chrome or
the staged `tour/public/nomi/`). `astro.config.mjs` passes a hash of
`rehype-shiki.mjs` as the plugin's option, so an edit to it clears Astro's
cache of rendered pages.

`TestTourWasmAnswersTheTourBlocks` times each block's run under Node and
logs the slowest. With `NOMI_TOUR_RUN_BUDGET=1`, which `make check-full`
sets, it fails one that takes more than half of its budget, since a browser
runs the wasm slower than Node. A run over that limit runs once more, and
the faster time counts. The deploy build does not set it, since its machine
is slower and its times say nothing about the program.

### Tools

A `tool:` word runs through `vmhost.ToolMarked` and nomi-wasm's `nomiTool`.
The files the tool writes replace the block's, in its tabs too, and what it
prints comes before the run's output. When the
module is a tour module the block imports, whose Go side only the tour's
wasm links, the doctest only checks the block's words and expect block, and
`TestTourWasmAnswersTheTourBlocks` runs the tools and the block. When it is a
module the block holds (the block's own, as the Generating Code chapter's
cafe runs `tools/choices.nomi`, or one under a directory of its own, as its
`csvdata/`), the doctest runs the tools and the block too, and compares what
they print, the tests' report included, with the expect block
(`checkOwnToolBlock`). The tour expectations record the block's run without
its tools, over the generated files the block holds.

### Projects of modules and sibling projects

A block with a `// FILE: go.mod` section is a project of modules: a root
module that requires and replaces one under it, such as a generator's
`csvdata/`. `vmhost.LoadMarked` writes its files under a directory and loads
them from there, as the same files on disk load, so module resolution and
the files a tool reads need nothing special. The doctest and harnesses use a
temporary directory; the browser uses `/tour` in the in-memory file system
`tour/src/lib/go-memfs.js` gives Go's `os` in the worker. Diagnostics name
files by their path from the project root.

A block with no go.mod at its root and one in two or more top-level
directories holds sibling projects (`rates/` and `csvdata/`, whose go.mod
`rates/go.mod` replaces with `../csvdata`), and every file is in one of them
(virtualproject's `projectsDir`). Its project is the top-level directory of
its first file, since a dependency's tool has a `fn main` too. The block's
run, tests and `tool:` steps happen in that directory, as a reader runs
`nomi run`, `nomi test` and `nomi tool` there (`Project.Dir`,
`vmhost.BlockFiles`), and a tool writes back only that project's files.
Diagnostics still name files by their path from the block's root
(`csvdata/csvdata.nomi`), as the tabs do.

The editor opens on a block's first file that is not a setup file
(`go.mod`, `go.sum`, `nomi.toml`); in a block of sibling projects, on its
project's first. A block's entry is its first file with a `fn main` (in a
block of modules, its root module's or its project's), else its first Nomi
file in block order that declares tests, else its first Nomi file. A block
runs the tests of every Nomi file that declares them, the entry's and then
each other test file's in block order, each loaded entered at its file
(`Project.TestFiles`, `vmhost.LoadMarked`), as `nomi test` runs a project's.

### The live editor

A block of up to four files, none under a directory, picks files from a tab
strip. A larger one, or one with a file under a directory, picks them from a
file tree beside the editor (`usesTree` in `tour/src/lib/tour-client.mjs`),
which lists setup files muted and is a menu above the editor on a narrow
screen.

Every runnable block has an "Open large" button that moves the editor
itself into a modal `<dialog>` and back, so its edits and output carry over.
In the large view a block of several files can show its files in two
groups, each a pane with its own tabs (`splitPanes`). The open tab of a lone
group has a right and a down arrow that split it off into a new group on
that side. In a split, each group's open tab has one arrow pointing at the
other group, which moves it there, and a group a move empties closes. The
split lasts while the page is open. The output's header has an arrow that
moves the output below the code, across both groups but beside the file
tree, and back (`outPlaceButton`); that choice and the panes' sizes last for
the visit. A block that is a solution and its test (two Nomi files, one
declaring tests) opens the first time, in a large view at least 1100px wide,
with the two side by side and, until the reader picks a side, the output
below (`pairedFiles`).

Highlighting, hovers and runs happen client-side with the same grammar,
queries, analyzer and VM the editor uses, compiled to wasm.

### Examples pages

`cmd/nomi-docgen/examples.go` writes one page per `tests/exercism/<slug>/`
and an intro page whose table lists the chapters each solution's tokens show
it uses, and removes the page of an exercise that is gone. For a NOTES.md
with a `Run: manual` line, the generator runs the exercise to write the
tests' report into the expect block (`vmhost.CaseReport`, the playground's
report). The pages are committed because the doctests and tour.expect read
every page under `src/content/docs`.

### Go bindings in a block

A block with `go` bindings runs too. The tour links the Go its blocks bind
into the tour wasm (`internal/tourgo`). A block's Go file
(`// FILE: urltools.go`) is `internal/tourgo/<package>/<file>.go`, byte for
byte (`TestTourGoFilesAreTheLinkedSources`), shown in a read-only tab that
`rehype-shiki.mjs` highlights at build time. `go generate ./internal/tourgo`
writes `linked_gen.go` from the blocks: ffirun's adapters for each, and
`linked`, the one list of linked Go functions with the declaration each was
generated for. `TestGeneratedFileIsCurrent` (`internal/tourgo/tourgogen`)
fails while it is stale, so after editing such a block's bindings or its Go,
regenerate.

Every runner of tour blocks (`cmd/nomi-wasm`, the doctests, the expectation
and VM harnesses) loads a block with `tourgo.Hosts`. It rekeys the linked
adapters to the edited program's keys and refuses a binding the tour does
not link, at the binding: ``this example's Go code is fixed in the tour:
`urltools.Foo` is not available``.

### Modules the tour links

A block may also import a module the tour links (`tourgo.Modules`: today
`sqlite`, the driver in `lib/sql/sqlite`, and `sqlkit`, from
`lib/sql/sqlkit`), with nothing in the block that says where it comes from.
Every runner loads a block through `tourgo.Source`, which attaches each such
module it imports as a project that names modules (a go.mod requiring it,
its files under `tour_modules/<name>/`). `tourgo.MarkedHosts` adds the
module's adapters (`linkedModules` in `linked_modules_gen.go`, built for js
only). The module's Nomi files reach the tour from `modules_sources_gen.go`,
since a nested module's files cannot be embedded by the compiler's module.
Both generated files come from the module's directory under `lib/`, by
`go generate ./internal/tourgo`, and `TestGeneratedFileIsCurrent` fails while
either is stale.

The compiler's go.mod does not require the module. A Nomi module it required
would be a dependency of every program whose go.mod is the compiler's (the
corpus), linked into its wrapper, and the driver's module requires
modernc.org/sqlite. A replace in the compiler's go.mod would also break
`go install github.com/nomi-language/nomi/cmd/nomi@latest`.

Instead every js/wasm build of `cmd/nomi-wasm` runs in the Go workspace
`internal/tourgo/tour.work` (`GOWORK`; `scripts/build-tour-wasm.sh`,
`vmhost`'s rebuild and `internal/wasmsmoke` set it). The workspace puts the
module's directory beside the compiler's, so `linked_modules_gen.go` imports
`lib/sql/sqlite/goside` from the tree. That package's js/wasm build (the
browser driver, which calls SQLite's official WebAssembly build through
`globalThis.sqlite3`) imports no modernc.org/sqlite. A js/wasm build without
the workspace fails at that import. The workspace's checksums are
`internal/tourgo/tour.work.sum`, which the go command writes as it needs
them (go.mod checksums only); commit it when it moves.
`TestTourWorkspaceUsesEveryModule` holds `tour.work` to `tourgo.Modules`.

Outside the browser no binary links a tour module's Go side. The doctests
only compile a block that imports one (`tourgo.Unlinked`), tour.expect has
no record of it, and `TestTourWasmAnswersTheTourBlocks` runs it on the
staged wasm under Node, held to its expect block.
`TestTourWasmRunsTheSqliteDriversTests` runs the driver's own
`sqlite_test.nomi` there, and `TestLibModules` runs it natively. The tour's
worker loads SQLite's WebAssembly build (staged in `public/nomi/sqlite/` by
`scripts/build-tour-wasm.sh`, pinned by version and checksum) the first time
a run imports sqlite, before the run's budget starts.
