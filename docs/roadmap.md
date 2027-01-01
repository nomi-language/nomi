# Nomi Roadmap: Big-Ticket Items

The strategic punch list of large, cross-cutting initiatives: the things that
take a design pass and several changes. It complements:

- [`spec.md`](spec.md), the canonical spec for what the language does.
- [`feature-status.md`](feature-status.md), the aspirational-spec punch list, gaps in shipped features, tooling capabilities and known defects.

This file is the forward view: open work only. When an item lands, delete it here; the spec says what works, and feature-status.md lists what the item left unbuilt.

## The organizing principle

Sort by retrofit cost: how expensive a thing is to change after code depends
on it.

1. **There is one engine.** The front end parses and checks a program, the
   builder (`crates/nomi-build`) lowers every body to IR, and the engine
   (`crates/nomi-vm`) runs it. `nomi run`, `nomi test`, the REPL, the site,
   `nomi build`'s executables and WebAssembly modules all use it. Golden files
   under `testdata/expectations/` are the only oracle.
2. **Irreversible semantics before additive features.** A numeric, string or
   collection decision baked into every program matters more than any feature
   that can be added later without breaking anyone.

## Track 1: Execution and tooling

- [ ] **The engine's speed.** Programs that compute take many times what the same program takes compiled to machine code ([`benchmarks/RESULTS.md`](../benchmarks/RESULTS.md)). Where the time goes, and what has been tried, is in the doc of [`nomi-vm`](../crates/nomi-vm/src/lib.rs), "Where the time goes".
- [ ] **Stdlib startup cost.** `nomi run` of a program that prints one line parses and checks 56 of std's modules in each run, and takes 0.03 s. About 70% of the CPU time is the parsing and checking of std, which a prebuilt form of its checked state would take away (the doc of [`nomi-compile`](../crates/nomi-compile/src/lib.rs), "Start-up", has what it needs).
- [ ] **Incremental compilation.** `nomi check` and `nomi test` keep what they found of a program and read it back when none of its files changed. A command that runs a program checks and lowers every file of it each time. The language server checks the edited file by itself first, then the program: a file whose text is the same keeps its tree, and nothing else is taken from an earlier check.
- [ ] **Debugger follow-ups.** Beyond what feature-status's *Debugger* section lists as built: attaching to a running process or a `nomi build` executable (the image keeps the debug info), and step back in a program with more than one task, which a replay cannot reproduce without recording the scheduler's choices too.
- [ ] **Host follow-ups.**
  - Runtime-typed dispatch (an `import_impls` escape hatch) for values from a host or deserialization whose impls the checker cannot record statically.
  - `host type` field access and Nomi-side construction.
- [ ] **Package manager installs.** Homebrew has a formula. A Scoop package is not written: it needs a bucket repository.
- [ ] **WebAssembly programs, what remains.** `nomi build --web` and `--target wasip1/wasm` write modules that need no file access to start. A hello world for a browser is 8.2 MB, most of it the engine. The tests drive both under Node; no browser runs them, and so is the reactor under wasmtime. There is no counterpart of `nomi test` in a browser.
- [ ] **Calling JavaScript from Nomi.** A page calls a Nomi program's exported functions (`nomi.js`'s `load` and `call`), but Nomi cannot call the page: no DOM, `fetch` or local storage. The mirror of `export fn` would be a small set of host functions in a `std::web`-like module, or the page passing callbacks to `load`. Nothing is designed.
- [ ] **An npm package for the wasm build** (`crates/nomi-web`, the tour's runtime) with a small JS API: run source, hover, semantic tokens.
- [ ] **Tour hardening, what remains.** What the page does when a program runs out of stack or memory is measured in Chrome and Node only. Firefox and Safari are unmeasured.
- [ ] **Doc-gen, registry and package-manager UX.** `nomi doc`, publishing, distribution polish. Packages are fetched from their git repositories, at version tags.
  - `nomi publish` is reserved. Publishing a package is pushing a version tag to its repository, and `nomi` fetches the tag from the repository's host.
  - A registry. There is no Nomi-specific registry, and none is planned; if Nomi-specific package discovery becomes a need, the simplest path is an index of tags on existing git hosts rather than a registry that holds the packages.
  - Compiler-enforced semver: a compiler that diffs the public API between versions and rejects mismatched version bumps. A long-horizon nice-to-have. The closest existing precedent is Elm/Gleam; the mechanism requires both a registry hook (where to compare against) and a published-API extraction step that doesn't exist yet.

## Track 2: Irreversible semantics

- [ ] **Language versioning and compatibility.** The mechanism (editions, fixers, a compatibility promise) for when the language stops breaking. Until then it breaks freely, which is correct before a first release.

## Track 3: Architecture to leave room for

- [ ] **A stable serialization format.** The image (`crates/nomi-image`) is the one serialized form of a program. It has a format version, and no compatibility promise: a `.nomic` file runs on the engines of its own version.
- [ ] **WASM Component Model interop** for cross-language imports and exports. WIT interfaces and `wasip2` components are the standard that would replace the wasip1 reactor's generic `nomi_call` ABI, which passes function names and JSON as data because one prebuilt module serves every program. Nothing is designed.

## Track 4: Big but additive

- [ ] **Unified container type/value syntax.** Tuples (`(Int, String)` ↔ `(1, "x")`) and anonymous structs (`{a: Int}` ↔ `{a: 1}`) already use one outer syntax for type and value; lists and maps do not (`List<Int>` vs `[1, 2, 3]`). Proposal: also accept `[Int]` and `{String => Int}` as type forms. Needs its own design.
- [ ] **Field-projection derive** (`derive Getters for T`). For an interface whose functions are pure field projections (`fn hour(value: self) -> Int`), synthesize the trivial impl, which would remove boilerplate like `std::calendar`'s `DateParts`/`TimeParts` impls. `derive` covers `Equatable`, `Hashable`, `Comparable`, `Debug`, `Display`, `ToJson` and `FromJson` today.
- [ ] **Opaque handles for exported functions.** Every argument and result of an `export fn` crosses as JSON, so a value the host passes back unchanged is encoded and decoded on each call. A handle (a value that stays in the engine, referred to by an id) would matter for large values and values with no JSON form. Wait for a program that needs it.
- [ ] **Checked examples in stdlib `///` comments.** The generated reference renders a declaration's `//!` attached tests as runnable editors, and those are the stdlib's examples. A ` ```nomi ` block inside a `///` comment is only highlighted: nothing parses, checks or runs it, so one can go stale unnoticed. Either check those blocks or settle that `//!` is the only example form.

## Track 5: Standard library I/O and services

Where each item lives follows one rule. std holds what most programs that talk to the outside need, and the vocabulary that packages share: `std::fs`, `std::http`, `std::sql`. `lib/` holds first-party packages that carry an engine or code of someone else's as WebAssembly, or are opinionated layers over std: database drivers (`lib/sql/sqlite`, SQLite compiled to WebAssembly), `lib/sql/sqlkit`, later an HTTP router or framework. Each `lib/` module is a directory of the compiler's repository with its own `nomi.toml`, versioned by the compiler's release tags, tested by nomi's checks, and added by users with `nomi add github.com/nomi-language/nomi/lib/...`.

- [ ] **The file system, the rest.** `std::fs`, `std::path` and `std::fs::testing` exist (whole files with a `WriteMode`, lines and chunks, streams, directories, walks and globs, metadata with every time, link count, identity and owner, symlinks and hard links, modes, times and owners set, disk usage, `io.File` with reads and writes at a position, `fs.within`, temporary directories, an in-memory sandbox, a conformance suite, the browser's in-memory file system). Missing: a test group line that seals a test's real file calls. Paths use `/` on every system, Windows hosts accepting `\` too.
