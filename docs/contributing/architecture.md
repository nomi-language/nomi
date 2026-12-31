# Architecture

This file holds the full repository layout and the subsystem-by-subsystem
architecture of the compiler, with the caches tests use; `AGENTS.md` points
here and keeps the pipeline and one line per subsystem.

## Repository layout

One repository holds the language and its editor support. Keep it together.
The repository root is the compiler's Go module,
`github.com/nomi-language/nomi`.

| Path | What it is |
|---|---|
| `cmd/` | Binaries: `nomi` (the CLI, with the language server as `nomi lsp`, the debugger as `nomi dap` and the compiler's tools for coding agents as `nomi mcp`), `nomi-vm` (the VM binary: what `nomi build` appends a program to, and what runs a `.nomic` file; a release `nomi` carries its platform's two builds of it), `nomi-vm-reactor` (the wasip1 reactor a program with an `export fn` is appended to; with none appended it loads a `.nomic` through `nomi_load`), `nomi-wasm` (the browser build: the tour's compiler), `nomi-draw` (the tour's drawing runner, a module beside it with no front end, which runs a block's pictures), `nomi-docgen` (stdlib reference). |
| `vmhost/` | The public embedding API. |
| `vmrunner/` | What `nomi-vm` and a built executable run. An embedder runs compiled programs with it. |
| `hostadapt/` | Support package for host tables: std's generated adapters and an embedder's own functions. |
| `internal/` | Everything else. Syntax: `lexer`, `parser`, `ast`, `token`, `strlit`. `analysis` (resolution and the type checker), `frontend` (the whole front end as one call), `dap` (`nomi dap`), `editors` (`nomi editor`: each editor's Nomi support, written from the files the packages in `editors/` and `tree-sitter-nomi/` embed), `mcp` (`nomi mcp`, the compiler as Model Context Protocol tools), `irbuild` (IR builder), `ir` (IR, lint, image encoding), `vm` (bytecode VM), `lsp`, `completion` (completion for the language server and the tour's editors), `format`, `runners` (finding, unpacking, downloading, building and caching the runners `nomi build` appends to), `pkgcache` and `pkgfetch` (dependencies), `artifactcache` (what the compiler builds once and reads back: the std bundle), `std*` (Go-backed stdlib adapters), `websocket` (the WebSocket protocol under std/websocket), `mf2` (MessageFormat 2) and `catalog` (phrase catalogs), and the tooling behind them. |
| `std/` | The standard library's `.nomi` sources, embedded into the binaries. A module that helps test another is nested in that module's directory: `std/fs/testing.nomi` is `std::fs::testing`. |
| `lib/` | First-party packages outside std, each a directory with its own `nomi.toml`, all of them members of one workspace (`lib/nomi-workspace.toml`, so `nomi check`, `nomi test` and `nomi fmt -l` in `lib/` cover every one), versioned with the compiler by the repository's one release tag and naming its neighbors by `dir` (internal/pkgcache package doc): `lib/sql/sqlite` (the SQLite driver: SQLite compiled to WebAssembly in the package, run by std::wasm, its file layer in Nomi over std::fs; `sqlite::jobs` is std/jobs's queue in a SQLite database), `lib/sql/postgres` (the Postgres driver, in Nomi over std::net and std::tls; `postgres::jobs` is std/jobs's queue in a Postgres table), `lib/sql/migrate` (migrations), `lib/sql/sqlkit` (checked SQL), `lib/sql/examples/shop`, `lib/markdown` (Markdown to std/html's `Html`, in Nomi), `lib/play` (the book's companion library for animations and small games, in Nomi over std::picture and std::canvas), `lib/image` (decoding, resizing and encoding JPEG, PNG and WebP: C codecs compiled to WebAssembly in the package, run by std::wasm), `lib/jobs/examples/notify`, `lib/jobs/examples/sqlite_worker` (tests that run a worker over `sqlite::jobs`), `lib/storage/s3` (std/storage's backend for S3-protocol servers), `lib/storage/minio` (its tests against a MinIO server). They hold no Go. `lib/embed.go` embeds the directories of the packages the tour links (`tourpackages.Packages`) for `internal/tourpackages`, and is the compiler's Go module's one package under `lib/`. |
| `rt/` | The runtime library, `github.com/nomi-language/nomi/rt`. The VM runs over it and built executables link it. It may import only the standard library and `github.com/rivo/uniseg` (`TestRuntimeImportsOnlyItsAllowlist`). |
| `docs/` | The spec, style guide, cheat sheet, tooling reference, feature status, roadmap and install guide. |
| `tour/` | The Astro Starlight site at nomi-lang.org: the tour and the generated stdlib reference. |
| `tests/` | The test corpus. |
| `testdata/expectations/` | Golden files. |
| `benchmarks/` | Engine benchmark programs. |
| `packaging/` | Package manager files: `packaging/homebrew/nomi.rb`, the template of the formula `scripts/homebrew-formula.sh` renders for the tap repository `nomi-language/homebrew-nomi`. |
| `tree-sitter-nomi/` | The tree-sitter grammar, source of truth for editor parsing. The generated `src/` and `tree-sitter-nomi.wasm` are committed. Published read-only to github.com/nomi-language/tree-sitter-nomi by `scripts/publish-grammar.sh`, which leaves out `embed.go`, the Go package that carries the C and the wasm into `nomi` for `nomi editor install`. |
| `editors/zed/` | Zed extension (highlighting, LSP launch, the `nomi dap` debug adapter and a locator for the run and test tasks; `cargo test --manifest-path editors/zed/Cargo.toml` tests the locator). |
| `editors/helix/` | Helix language config and runtime queries. |
| `editors/*/embed.go` | In `zed/`, `helix/` and `nvim/`: a Go package whose only job is to `//go:embed` the files `nomi editor install` writes (`internal/editors` package doc). |
| `editors/nvim/` | Neovim 0.11+ plugin: filetype, LSP config, generated queries, test runner, neotest adapter, nvim-dap adapter. |
| `editors/vscode/` | VS Code extension (TypeScript): language configuration, a TextMate grammar derived from the bat syntax, the `nomi lsp` client, run and test commands, the `nomi` debugger. |
| `editors/bat/` | `bat`/syntect syntax definition. |
| `scripts/` | Tour wasm build, release and its tags, the install scripts `curl` pipes to `sh` and PowerShell's `irm` to `iex` (`install.sh` and `install.ps1`, which the tour build copies to the site root), the Homebrew formula's renderer, grammar publish, full check, publish to `main`, the js/wasm test runner, the tree-sitter wrapper, git hooks, and editor sync scripts. |

## Architecture in brief

The pipeline every way of running Nomi uses is in `AGENTS.md`. Each
subsystem:

- **Front end.** `internal/frontend` parses, expands `phrase` and `noun`
  declarations, lowers derives and runs whole-program analysis
  (`internal/analysis`). Imports may be cyclic. Nomi has no macros; a
  library that generates code ships a `nomi tool`. Details:
  [front end](../../internal/frontend/doc.go),
  [keyword declarations](../../internal/frontend/doc.go).
- **Language server analysis.** `analysis.DocumentManager` keeps a checked
  program per project root and entry and rechecks edits incrementally, to
  the answer a full check gives. A program whose files are as an earlier
  server left them opens from a record of its interfaces in the artifact
  cache, each open document checked against them. Details:
  [language server analysis](../../internal/analysis/doc.go).
- **IR builder.** `internal/irbuild` lowers every body a program runs into an
  `ir.Func`; a program that reaches a body it declines fails before its first
  effect. A symbol another module names carries a linkage name built from
  its declaration, so modules encoded apart (`ir.EncodeObject`) link by
  name (`ir.Linker`). No Go text or Go names in the builder. Details:
  [IR builder](../../internal/irbuild/doc.go),
  [linkage names](../../internal/irbuild/doc.go).
- **VM and rt.** `internal/vm` compiles each `ir.Func` to register bytecode
  over `rt` values; `rt` holds collections, exact Int arithmetic, hashing,
  rendering and tasks. Neither links the front end. Details:
  [VM](../../internal/vm/doc.go), [rt](../../rt/doc.go),
  [debugging and `nomi dap`](../../internal/dap/doc.go).
- **Stdlib.** `std/` is one embedded package. Each process builds it from
  its modules' interfaces, only the modules its programs reach, and checks
  a module's bodies only when something lowers one (`std.Shared`,
  `StdLib.Ensure`, `StdLib.Bodies`; `std.All` builds every module);
  `programStdModules` are declared with each program and linked by name
  from one lowering of all of them. Its interfaces and its lowering are
  decoded from artifacts the binary embeds or caches. A
  `host fn` is a VM intrinsic or an
  adapter generated from `internal/stdlibbindings`. `lib/` holds first-party
  packages outside std, one workspace. Details:
  [stdlib](../../std/shared.go),
  [the std bundle](../../internal/irbuild/doc.go),
  [the stdlib from its interfaces](../../std/shared.go),
  [the stdlib a module at a time](../../std/shared.go),
  [std and lib](../../std/doc.go),
  [host functions](../../internal/stdlibbindings/doc.go),
  [files](../../internal/stdio/doc.go),
  [processes](../../internal/stdprocess/doc.go),
  [terminals](../../internal/stdterminal/doc.go) (`std/terminal` and
  `io.terminal?`),
  [HTTP, TLS and sockets](../../internal/stdhttp/doc.go) (`std/http`,
  `std/tls`, `std/net` and `std/udp` over `internal/stdhttp`),
  [WebAssembly](../../internal/stdwasm/doc.go) (`std/wasm`, modules run by
  wazero, their machine code kept in the artifact cache, and in a js
  build by the host's own engine; `scripts/test-js.sh` runs a package's
  tests built for js under Node),
  [logging and actors](../../std/doc.go)
  (`std/log`, `std/log/testing` and `std/actors`, written in Nomi alone).
- **Locale data and collation.** CLDR data in `rust/nomi-locale/data`, cut per
  program to its listed locales. `rust/nomi-cldr` writes it, and
  `internal/cldrgen` writes the same bytes. `internal/collation` is a UCA
  collator over it. Details: [locale data](../../rust/nomi-cldr/src/lib.rs),
  [its generator in Go](../../internal/cldrgen/doc.go),
  [collation](../../internal/collation/doc.go).
- **Embedding and packages.** `vmhost` is the public Go API that the CLI,
  REPL and tour wasm use, and through which a Go program hosts Nomi and
  answers its `host fn` declarations from host tables. Nomi source binds
  no Go code. `internal/pkgcache` and `internal/pkgfetch` find the
  dependencies each `nomi.toml` names, fetch each repository's tag from
  its host (or through git) into Nomi's package cache and lock them in
  `nomi.lock`, with no `go` command and no go.mod. Details:
  [embedding](../../vmhost/doc.go),
  [packages](../../internal/pkgcache/doc.go).
- **`nomi build` and the REPL.** `nomi build` appends a pruned IR image to
  `nomi-vm` or the wasip1 reactor, or writes a browser folder or a `.nomic`.
  `internal/runners` takes the runner a release `nomi` carries for its own
  platform, or finds it beside `nomi` or in a release, or builds it from
  the compiler's source, and caches it. A release is one file per
  platform: `nomi`, built with the `nomi_hostrunners` tag, carries that
  platform's two runners gzipped, and never builds one; the release ships
  each platform's runners in a `_runners` archive for `--target`, and
  std/compiler's in a `_compiler` archive. The runners come in two tiers,
  never a combination: the lean one (`nomi-vm-nonet`), built with every
  optional family's tag (`nomi_nonet`, `nomi_nowasm`), with no net/http,
  crypto/tls, net or wazero, which a program that reaches no family's
  crossing is appended to, and the full one, which has every family; a new
  family joins the full one. `go generate ./internal/stdlibadapters` writes
  the split. No wasip1 runner has WebAssembly modules. The same walk holds a
  program to the effects nomi.toml's `[effects]` lists and an
  embedding host's `vmhost.WithEffects` allow, in `check`, `run`,
  `test`, `build` and every `vmhost` load, run and call (vmhost's
  effects.go). The REPL links each input into one live VM. Details:
  [`nomi build`](../../vmrunner/doc.go),
  [runners](../../internal/runners/doc.go),
  [REPL](../../cmd/nomi/doc.go).

## Linking `nomi` on a Mac

On a Mac with Xcode's command line tools, `make build-cli` and `dev-editors`
link `nomi` with `CGO_ENABLED=1 -ldflags=-linkmode=external`: the system
linker writes chained fixups, so `nomi` reaches `main` about 1 ms sooner. On
macOS cgo picks no different std files. Releases are cross-built with `CGO_ENABLED=0` on one Linux runner and
keep Go's linker, and so does every `nomi-vm`, which gains nothing measurable.

## Caches under `go test`

- `nomi run`, `check`, `test` and `build` keep each program in the artifact
  cache, with a record of its files from which an edit that changes only
  bodies relinks it ([kept programs](../../vmhost/doc.go)). Under
  `go test` a process keeps none unless the test sets `NOMI_ARTIFACT_CACHE`
  to a directory of its own; a `nomi` a test starts keeps them under the
  directory the test binary chose. `NOMI_DEBUG_ARTIFACT_CACHE=1` says why a
  command read or kept nothing.
- The build cache of runners (`internal/runners`) refuses the real user
  cache under `go test`; set
  `NOMI_RUNNER_CACHE_ROOT`. The package cache refuses the real user
  cache under `go test`; set `NOMI_PACKAGE_CACHE`.
