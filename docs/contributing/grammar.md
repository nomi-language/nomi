# Grammar and editor extensions

This file holds the checklist after a grammar change, publishing the
grammar, and setting up local editors; `AGENTS.md` points here.

The grammar in `tree-sitter-nomi/` is copied into several query sets, and every
query file references grammar node names. Renaming or removing a node breaks
each query that names it, and in Zed a single bad query file stops the whole
language from loading (no highlighting and no LSP).

After changing `tree-sitter-nomi/grammar.js`:

1. `scripts/tree-sitter.sh generate` (runs the CLI from `tree-sitter-nomi/`),
   then `scripts/tree-sitter.sh test`. The script pins tree-sitter-cli 0.20.8,
   which generated the committed `src/parser.c` (ABI 14); a newer CLI
   rewrites it at ABI 15. Never run a bare `npx tree-sitter generate`.
   Add a case to `tree-sitter-nomi/test/corpus` for what changed, then run
   `cargo test --release --manifest-path rust/Cargo.toml -p nomi-repo --test repo grammar::programs`.
   It parses the repository's Nomi files and the documents' blocks, and fails
   where the grammar has an error in what the compiler's parser accepts.
   `rust/nomi-repo/tests/repo/grammar/exceptions.txt` lists what the grammar
   does not parse yet, each with a reason. Delete a line when the test says
   that the two agree. Add one only for a gap that you do not close.
2. Update `tree-sitter-nomi/queries/highlights.scm` (first match wins:
   specific patterns first) and `queries/injections.scm`.
   `scripts/tree-sitter.sh test` also checks the `// ^ capture` assertions
   in `tree-sitter-nomi/test/highlight/*.nomi` against this file; their
   rules are in [`tree-sitter-nomi/README.md`](../../tree-sitter-nomi/README.md#checks-in-the-main-repository).
3. `make build-zed-queries` (step 6's targets run it too).
   `editors/zed/languages/nomi/highlights.scm` is generated from the
   canonical query by `scripts/sync-zed-highlights.sh`: its patterns in
   reverse order, since Zed's last capture wins, the capture names Zed
   styles, and the attached-test dim, written by hand in
   `editors/zed/attached-test-dim.scm`. Never edit the generated file;
   `cargo test --manifest-path rust/Cargo.toml -p nomi-repo generated` fails
   while it is stale.
4. `cp tree-sitter-nomi/queries/injections.scm editors/zed/languages/nomi/injections.scm`
   (a byte-identical copy).
5. Check `editors/zed/languages/nomi/outline.scm` and `runnables.scm`:
   `grep -rn '<node>' editors/zed/languages/nomi/ editors/helix/runtime/queries/nomi/`.
6. `make build-helix` and `make build-nvim`. Helix's `highlights.scm` and all
   of Neovim's queries are generated from Zed's; never edit them by hand. `make
   build-nvim` also recompiles the gitignored `editors/nvim/parser/nomi.so`
   that a Neovim loading the plugin from this checkout uses. Confirm
   `grep -rn '<node>' editors/nvim/queries/nomi/` is empty.
7. Update `editors/bat/nomi.sublime-syntax` and
   `editors/vscode/syntaxes/nomi.tmLanguage.json` if highlighting rules changed
   (both are regex-based and independent of tree-sitter; the VS Code grammar
   is derived from the bat one), then `make test-vscode`.
8. `make build-tour-grammar-wasm` and commit the regenerated
   `tree-sitter-nomi/tree-sitter-nomi.wasm`; the tour deploy copies it. It
   compiles the committed `parser.c` with tree-sitter-cli 0.27.0, pinned in
   the Makefile, which needs no Docker or Emscripten and rebuilds the
   committed wasm byte for byte. `cargo test --manifest-path rust/Cargo.toml -p
   nomi-repo grammar::` holds it to `src/parser.c`, and each query to the names
   that the grammar has.
9. To ship the change to editor users, publish the grammar (below).

**Publishing the grammar.** Zed and Helix build the grammar from
github.com/nomi-language/tree-sitter-nomi, a read-only mirror of
`tree-sitter-nomi/`, at the rev pinned in `editors/zed/extension.toml` and
`editors/helix/languages.toml`. Never commit to the mirror directly.
`scripts/publish-grammar.sh` (on a clean tree) fetches the mirror's `main`
and, when its tree differs from HEAD's `tree-sitter-nomi/`, makes one commit
with that tree on top of the mirror's tip and pushes it as `main` (a
fast-forward, never forced). It then writes the published sha into both
files; commit those two files afterward. A rerun with no grammar change does
nothing. `--dry-run` reports only; `--remote <url>` pushes somewhere other
than the https URL (for example over ssh). `make publish-main` runs it, over
ssh, whenever `tree-sitter-nomi/` differs between `origin/main` and `next`,
and commits the two pins on `next`.

**Local editors.** A user sets up an editor with `nomi editor install
<editor>` (`rust/nomi-cli/src/editor`); `make install-helix`, `install-nvim`,
`install-vscode` and `install-zed` run it from this checkout, building the
VS Code and Zed extensions first. `make dev-editors` installs `nomi` from
this checkout and sets up each editor's dev install. `make use-release`
puts the release's `nomi` and editor files on this machine in place of
the build from this checkout, and `make use-source` goes back. `make enable-hooks` enables, once per
clone, the `post-merge` hook, which does the parts of that a merge
into `main` needs, and the `pre-push` hook, which refuses any push to `main`
(the grammar mirror's excepted) that `make publish-main` does not make.
Per-editor setup (the Zed dev extension, Helix, Neovim, VS Code, bat) is in
[`editors/README.md`](../../editors/README.md).

The tree-sitter CLI reads a global parser-directories config that may point
at another checkout; `scripts/tree-sitter.sh` runs it from this checkout's
`tree-sitter-nomi/`.
