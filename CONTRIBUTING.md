# Contributing to Nomi

Nomi is not accepting pull requests yet. The language and compiler still
change too quickly for an outside change to land without being reworked.
Bug reports, questions and feedback are welcome as
[issues](https://github.com/nomi-language/nomi/issues). The rest of this file
is how to build and test Nomi from source.

Nomi is early and pre-release. The language changes freely, with no
compatibility promise yet, so expect breaking changes and prefer the better
design over the backward-compatible one.

[`AGENTS.md`](AGENTS.md) is the working guide to this repository
(verification cadence, conventions), and points to the guides under
[`docs/contributing/`](docs/contributing/) for architecture, test harnesses,
the tour, the grammar and the stdlib. They are written for human contributors
and coding agents alike. This file is the short version.

## Prerequisites

- Rust, through [rustup](https://rustup.rs), and a C compiler for the linker.
- For WebAssembly builds and the tour site: the target `wasm32-wasip1`
  (`rustup target add wasm32-wasip1`).
- For the tour site and the grammar: Node 22 or newer. The tree-sitter CLI
  runs through `npx`.
- For the Zed extension: the target `wasm32-wasip2`.

## Build

```sh
make build-cli   # `nomi` and its engines in ~/.cargo/bin, and ./nomi
```

`nomi` is the language server and the debugger too (`nomi lsp`, `nomi dap`).
Where the target `wasm32-wasip1` is installed, the engines that `nomi build
--web` and `--target wasip1/wasm` write are built with it.

## Test

```sh
nomi test tests
nomi test std
cargo test --manifest-path rust/Cargo.toml -p nomi-check   # one crate
make test                                                  # all of these, for every crate
make test-tour                                             # what the site shows
```

What programs print is checked against golden files in
`testdata/expectations/`. If your change moves one, write it again
(the command is in AGENTS.md) and say why each record moved in the commit
message.

## Environment variables for work on the compiler

These variables change what `nomi` does, for work on the compiler and the
engine. The ones a user of `nomi` sets are in the tooling reference's
"Environment variables" ([`docs/tooling.md`](docs/tooling.md)).

| Variable | What it does |
|---|---|
| `NOMI_STD_PATH` | The directory whose `.nomi` files stand for the standard library's modules when a command is given one, and that the editor opens at a definition in the standard library, in place of `std/` in the checkout that `nomi` was built from. The text that is compiled is the one in the binary. |
| `NOMI_DEBUG_LOWERING` | Any value but `0` adds the compiler's own reason to an error that says a body is not supported yet. |
| `NOMI_DEBUG_ARTIFACT_CACHE` | `1` reports on standard error what came of each record of the build cache. |
| `NOMI_RELEASE_BASE_URL` | For tests. The releases root, in place of `https://github.com/nomi-language/nomi/releases`, that a release `nomi build` downloads the engines it lacks from and `nomi upgrade` finds and downloads a release from. |

The variables that tests read are in
[`docs/contributing/harnesses.md`](docs/contributing/harnesses.md).

## Format

Run `nomi fmt -w <paths>` on any `.nomi` file you edit, and `cargo fmt
--manifest-path rust/Cargo.toml` after editing Rust.

## Where things are written down

- [Language spec](docs/spec.md): canonical for what
  the language does. Update it in the same change as the feature.
- [Style guide](docs/style.md): how to write idiomatic Nomi.
- [Feature status](docs/feature-status.md): aspirational spec
  sections, gaps, tooling capabilities and known defects.
- [Roadmap](docs/roadmap.md): the larger work ahead.
- [Tour](tour/): the documentation site; see its README to run
  it locally.

## Changes

Keep each commit one coherent change with its tests. Describe what changed
and why in the commit message. For a change to the grammar, follow the
checklist in [`docs/contributing/grammar.md`](docs/contributing/grammar.md):
the grammar feeds the Zed, Helix, Neovim and bat syntax definitions, and the
tour's grammar wasm.

## Releases

Releases are cut by the maintainer, by the checklist in
[`docs/releasing.md`](docs/releasing.md), which also says how to try the
release build without publishing anything.

## License

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as in [README.md](README.md#license), without
any additional terms or conditions.
