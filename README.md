# Nomi

[![test](https://github.com/nomi-language/nomi/actions/workflows/test.yml/badge.svg?branch=main)](https://github.com/nomi-language/nomi/actions/workflows/test.yml)

Nomi is a statically typed language where every value is immutable. It has
no null and no exceptions, and a `case` must cover every shape its value can
take, so the compiler catches those mistakes before the program runs.

**[Take the tour at nomi-lang.org](https://nomi-lang.org)** to read and run Nomi
in your browser.

- **Statically typed**, with local inference: named functions spell out their
  parameters and return types; bindings and lambdas infer.
- **Bodies end in `end`**: a function, an `if`, a `case` or a type is a
  header line, its body below and `end`. Braces hold data only.
- **Fully immutable**: bindings, structs and collections are persistent;
  "modifying" returns a new value.
- **Functional-first**: first-class functions, algebraic data types,
  exhaustive `case` destructuring, and tail calls in constant stack space.
- **Explicit interfaces**: `impl Interface for Type` blocks, `derive` for
  generated implementations, and qualified calls (`Display.to_string(x)`,
  `String.length(s)`) instead of value methods.
- **Pipe-oriented**: `x |> f()` keeps data flow reading top to bottom.
- **Structured concurrency**: `concurrent` blocks, tasks, channels,
  supervisors and context-style cancellation.
- **Built-in tests**: `test` / `group` blocks and `//!` attached examples are
  ordinary Nomi code, run by `nomi test`.

Nomi compiles programs to bytecode and runs them on its own virtual machine.
The same VM runs `nomi run`, `nomi test`, the REPL, executables written by
`nomi build`, the examples in the browser tour, and applications that embed
Nomi. Nomi is implemented in Go. A Go program, or a program in any language
with a WebAssembly runtime, can host Nomi and supply the `host fn`s it
declares; Nomi source itself calls no Go.

## Status

Nomi is very early and pre-release. The language changes without
compatibility guarantees. The core (expressions, types, pattern matching,
imports, interfaces, derives, tests, collections and control flow) is the most
exercised; concurrency, embedding and module management are younger.

## Learn

- **[The tour](https://nomi-lang.org/introduction/)**: the language a chapter
  at a time, with examples that run in the browser.
  [First Steps](https://nomi-lang.org/learn/values/) is for someone new to
  programming, and [Coming from…](https://nomi-lang.org/coming-from/) has a
  guide for each of several languages.
- **[The cheat sheet](docs/cheatsheet.md)**: the rules most often written
  wrong, with checked examples.
- **[The language spec](docs/spec.md)**: canonical for what the language
  does.
- **[The tooling reference](docs/tooling.md)**: the `nomi` command,
  `nomi.toml`, dependencies, the test runner and builds.
- **[Style guide](docs/style.md)**, **[feature status](docs/feature-status.md)**,
  **[roadmap](docs/roadmap.md)**.

## Getting started

`nomi` is one file: the compiler, the test runner, the formatter, the
language server (`nomi lsp`) and the debugger (`nomi dap`). No release is
published yet, so today you build it from source, with git and Go 1.21 or
newer. If your Go is older than the version Nomi builds with, the first
build downloads that version for you.

Clone the repository and install `nomi`:

```sh
git clone https://github.com/nomi-language/nomi.git
cd nomi
go install ./cmd/nomi
```

`go install` puts it in `$(go env GOPATH)/bin` (usually `~/go/bin`); make
sure that directory is on your `PATH`. Keep the checkout: `nomi build`
builds its runners from it. [`docs/install.md`](docs/install.md) covers the
rest, including `go install ...@latest` without a clone.

Write a first program in a directory of your own, outside the checkout. Save
this as `~/hello-nomi/hello.nomi`:

```nomi
import std::io

fn main()
    io.print("Hello, Nomi!")
end
```
```sh
cd ~/hello-nomi
nomi run hello.nomi        # prints Hello, Nomi!
nomi                       # or try expressions in the REPL
```

Then set up your editor with `nomi editor install helix` (or `nvim`,
`vscode`, `zed`); [Editor support](#editor-support) below has the details.

## Usage

```sh
nomi new hello                             # start a project in hello/: nomi.toml and main.nomi
nomi run app.nomi                          # run a program
nomi run hello                             # run a project's one entry point
./app.nomi a b                             # run a file whose first line is #!/usr/bin/env nomi
nomi test                                  # run every test under the current directory
nomi                                       # an interactive REPL
nomi build app.nomi                        # write a standalone executable
nomi build app.nomi --target linux/amd64   # ... for another platform
nomi build app.nomi --target wasip1/wasm   # ... as a WebAssembly module
nomi build app.nomi --web                  # write app-web/, a page that runs it in a browser,
                                           # with the files of web/ beside it copied in
nomi run --web app.nomi                    # serve that page and web/ on localhost; reload it on every edit
nomi build app.nomi --no-vm                # write app.nomic, the compiled program alone, for any platform's nomi-vm
nomi build-vm                              # write nomi-vm, which runs a compiled program it is given:
nomi-vm app.nomic a b                      #   by path, or
cat app.nomic input | nomi-vm              #   framed on stdin, the rest being the program's input
nomi check app.nomi                        # type-check without running
nomi fmt -w .                              # format
nomi help run                              # a command's usage, as nomi run --help prints it
```

## Editor support

Every editor launches the language server as `nomi lsp`, from the `nomi` on
`PATH`. Helix, Neovim and Zed parse with the tree-sitter grammar in
[`tree-sitter-nomi/`](tree-sitter-nomi/); VS Code and bat highlight with regex grammars instead (VS Code's is derived from
bat's). The tree-sitter grammar is also published read-only at
[nomi-language/tree-sitter-nomi](https://github.com/nomi-language/tree-sitter-nomi).
`nomi` carries each editor's files and writes them where the editor reads
them, so they match the compiler's version. Run the command again after
updating `nomi`; `nomi editor` lists what is installed and where. The
Helix and Neovim setups compile the grammar, so they need a C compiler (on
macOS, the Xcode Command Line Tools: `xcode-select --install`).

| Editor | Directory | Setup |
|---|---|---|
| Helix | [`editors/helix/`](editors/helix/) | `nomi editor install helix`. It ends with `hx --health nomi`, which should find the parser, the queries, the language server and the `nomi` formatter. |
| Neovim 0.11+ | [`editors/nvim/`](editors/nvim/) | `nomi editor install nvim`. Its README covers lazy.nvim. |
| VS Code | [`editors/vscode/`](editors/vscode/) | `nomi editor install vscode` from a release `nomi`. A `nomi` built from source carries no extension: from the clone, `make install-vscode` (Node 22+ and npm) builds and installs it. |
| Zed | [`editors/zed/`](editors/zed/) | `nomi editor install zed` from a release `nomi`, then restart Zed. A `nomi` built from source carries no compiled extension: from the clone, `make install-zed` (Rust through rustup, with the `wasm32-wasip2` target) builds and installs it. |
| bat (and syntect users) | [`editors/bat/`](editors/bat/) | See its README. |

Helix, Neovim, VS Code and Zed draw attached tests (`//!` lines) dimmed, so they do
not compete with the code they test; their diagnostics are drawn at full
strength. Neovim and VS Code show the attached test under the cursor normally
(their READMEs have the settings). In Zed, if you turn semantic tokens on, the
extension's `semantic_token_rules.json` keeps their identifiers dimmed too.

VS Code, Neovim, Zed and Helix debug Nomi through `nomi dap`, a Debug Adapter
Protocol server: breakpoints with conditions, hit counts and logpoints,
stepping, the call stack, locals, each pipeline stage's value, watches, hovers
and a debug console that evaluate Nomi in the paused frame, restart frame,
function breakpoints, step into target, go to a variable's binding, and step
back and reverse continue (by replaying the program with the input, clock and
randomness it recorded), for a program's `main` or a single test. VS Code
and Neovim put a Debug lens beside each Run lens; VS Code needs nothing more, and Neovim needs
[nvim-dap](https://github.com/mfussenegger/nvim-dap). Zed's extension
registers the adapter and gives each `nomi run` and `nomi test` task a debug
entry. Helix's `languages.toml` block adds run and test templates to
`:debug-start`. The VS Code and Neovim READMEs have the launch settings.

Each editor also attaches the language server to a module's `nomi.toml`,
for the errors `nomi check` reports there and completion in its `[effects]`
lists, and to its phrase catalogs, the TOML files under its
`[i18n].catalogs` directory (`locales/` unless the manifest names another),
for their diagnostics, completion, hover and quick fixes. The file keeps
the editor's TOML highlighting. VS Code and Neovim attach to every
`nomi.toml`, and read each one to attach to its module's catalogs only.
Helix's `languages.toml` adds a `nomi-catalog` language for `nomi.toml` and
`locales/**/*.toml`, using Helix's TOML grammar. Zed attaches a server by
language, not by path, so the server is sent every TOML buffer and responds
only for a `nomi.toml` and catalogs; `"languages": { "TOML": {
"language_servers": ["!nomi", "..."] } }` turns that off.

Comments wrap at 100 columns, `nomi fmt`'s line width. Neovim sets
`textwidth=100`, so a comment breaks as you type and `gw` reflows it (`gq`
goes to the formatter in most LSP setups, and `nomi fmt` leaves comments
alone), and
Helix sets `text-width = 100` for `:reflow`. A Zed extension cannot set a
line length, so add it to your Zed settings for "editor: rewrap":
`"languages": { "Nomi": { "preferred_line_length": 100 } }`. Nor can it set
indent guides; to turn them off for Nomi, add
`"languages": { "Nomi": { "indent_guides": { "enabled": false } } }` to
Zed's `settings.json`.

To work on Nomi itself, run `make dev-editors` instead. It installs `nomi`
from the checkout and makes each installed editor read the checkout: Helix's
queries are linked rather than copied, Neovim loads `editors/nvim` through
lazy.nvim with a parser compiled beside it, and it says when Zed's dev
extension needs reinstalling.

## Contributing

Nomi is not accepting pull requests yet. The language and compiler still
change too quickly for an outside change to land without being reworked, and
that isn't a fair use of a contributor's time. Bug reports, questions and
feedback are welcome as [issues](https://github.com/nomi-language/nomi/issues).

To build and test from source, see [`CONTRIBUTING.md`](CONTRIBUTING.md) and
[`AGENTS.md`](AGENTS.md).

## License

Nomi is distributed under the terms of both the MIT license and the Apache
License (Version 2.0), at your option.

See [LICENSE-APACHE](LICENSE-APACHE) and [LICENSE-MIT](LICENSE-MIT) for
details.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
