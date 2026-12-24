# Working on the stdlib

This file holds how a build finds and caches the stdlib and how to add a
stdlib host function; `AGENTS.md` points here.

## The stdlib in a build

The stdlib is embedded, and `nomi` is rebuilt after editing `std/`
(`AGENTS.md`, "Build"). When the server has no
source tree to point at, go-to-definition into std opens the embedded std
written to `~/.cache/nomi/std/<version>/`, one directory per std version
(`internal/stdcache`), so an old server still running never shares files with
a new one. A version directory unused for 14 days is removed by the next
server that starts navigating. Tests never write there: `NOMI_STD_CACHE_ROOT`
replaces `~/.cache/nomi`, and under `go test` without it the files go under
the system temp directory.

A binary built from source analyzes and lowers the stdlib on its first run
and caches the stdlib's interfaces and facts and its lowering, a std
bundle, under its build ID in `os.UserCacheDir()/nomi/artifacts/std/`
(`NOMI_ARTIFACT_CACHE` replaces the directory; `off` keeps none), so each
new build of `nomi` pays one slower first run (about 0.8 s for hello
world), and the base modules' state on its second. Every cache Nomi
keeps, under the user cache and under the system temp directory for
tests, drops an entry nothing has used for 14 days, and a build's std
artifacts after a day and a kept program after five
(internal/artifactcache package doc, "Pruning").
`scripts/build-tour-wasm.sh` and `scripts/release.sh` embed all three
instead (the `nomi_stdbundle` tag). Under `go test` the cache is under
the system temp directory, for the test and every process it starts.
Details: [the std bundle](../../internal/irbuild/doc.go).

## Adding a stdlib host function

1. Declare the `host fn` in `std/<module>.nomi`. A first-party
   facade names no Go symbol.
2. Add a row to `internal/stdlibbindings`: `Funcs()` for an adapter package's
   function, `RtFuncs()` for a function over rt values. A function that acts
   outside the machine in a way some target cannot gets the row's `Class`
   (`files`), which `nomi build` checks against the target
   (`vmhost.TargetLacks`, `vmhost.Program.CheckTarget`). A function that
   computes its answer from its operands alone and acts on nothing outside
   the machine gets `Pure`, so a subtype rule or a typed literal's
   handler may call it; unset, a call to it is an effect. A `Pure` function
   whose one call costs more as an operand's value grows also gets
   `Unbounded`, and those evaluations refuse it as unbounded. A `Pure`
   function whose answer is a hash keyed by the run's seed also gets
   `Seeded`, and a subtype rule, a typed literal's handler and a `check`
   refuse it, since their answer must hold in every run. A row that is not
   `Pure` sets `World: Inside` or `World: Outside`, whether a call to it
   acts on or reads from anything outside the machine (the
   `internal/stdlibbindings` package doc, "Effects and World");
   `TestEveryRowDecidesItsWorld` fails for one that sets neither.
3. `go generate ./internal/stdlibadapters`.
4. Add recorded cases for the new row (`internal/stdlibadapters/testdata/*.golden`).
5. `go test ./internal/hostpair ./internal/stdlibadapters ./internal/hostgen/...`.
6. A row that is neither `Pure` nor `Held` has an effect, and each public
   std function that reaches it is in the tooling reference's table of
   functions with effects (`docs/tooling.md`, "Functions with effects"), which
   holds what the stdlib reference marks "Has effects";
   `TestEffectTableMatchesTheReference` (`cmd/nomi-docgen`) fails
   until the table holds it, and prints the table to paste.

`TestGeneratedFileIsCurrent` fails until you regenerate, and generation refuses
a row whose Go signature does not match its declaration. A Go parameter or
result for a Nomi `Int` is `rt.Int` when the function handles an Int of any
size, and `int64` when it needs a machine integer; generation refuses an
`int64` parameter whose declared type admits Ints past its range, so declare
it `Int64` (std::int) or take `rt.Int` and define what a large value means.
An adapter returning a
Nomi struct must build it with the declared type's descriptor, or every impl
lookup on it misses.

A new Go-backed module, a std type a public signature names, and a module
written only in Nomi each need more: see
the [`internal/stdlibbindings` package doc](../../internal/stdlibbindings/doc.go).

