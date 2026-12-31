#!/usr/bin/env bash
# Build every WASM/asset the language-tour runtime needs into
# tour/.wasm-build/ (gitignored), then stages them into tour/public/nomi/:
#
#   nomi-web.wasm        the compiler and the engine (rust/nomi-web, a program of
#                        wasm32-wasip1), staged for the site as nomi-web.wasm.gz;
#                        src/lib/engine/ is what loads it
#   tree-sitter-nomi.wasm  the grammar (parser + scanner), via the tree-sitter CLI
#   highlights.scm       the grammar's highlight queries (same file Zed uses)
#   web-tree-sitter.{js,wasm}  the web-tree-sitter runtime, vendored from npm
#
# So the tour examples highlight from the exact grammar + queries Zed uses,
# with the analyzer's semantic tokens overlaid — no separate highlight definition.
#
# It needs Rust's wasm32-wasip1 target (rustup target add wasm32-wasip1), and it
# builds rust/nomi-docgen for this machine, which generates pages of the site.
# With --module it builds and stages the module alone.
set -euo pipefail

ROOT="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)"
OUT="$ROOT/tour/.wasm-build"
TS="$ROOT/tree-sitter-nomi"
WTS_VERSION="0.26.9"
MARKED_VERSION="12.0.2"
DOMPURIFY_VERSION="3.2.4"

SITE_NOMI="$ROOT/tour/public/nomi"
SITE_LIB="$ROOT/tour/src/lib"
mkdir -p "$OUT" "$SITE_NOMI"

echo "==> nomi-web wasm"
# An expression of any depth is read by calls of that depth, so the module has
# 16 MiB of stack, where the linker gives 1. Its memory has a 1 GiB maximum, so
# a visitor's program that allocates without bound stops with "memory
# allocation failed" instead of taking the tab to 4 GiB. The paths of this
# machine are left out of it.
FLAGS="-C link-arg=-zstack-size=16777216 -C link-arg=--max-memory=1073741824"
FLAGS="$FLAGS --remap-path-prefix=$ROOT=nomi --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"
FLAGS="$FLAGS --remap-path-prefix=$(rustc --print sysroot)=rust"
CARGO_PROFILE_RELEASE_STRIP=symbols RUSTFLAGS="${RUSTFLAGS:-} $FLAGS" cargo build \
  --release --manifest-path "$ROOT/rust/Cargo.toml" --target wasm32-wasip1 --package nomi-web
cp "${CARGO_TARGET_DIR:-$ROOT/rust/target}/wasm32-wasip1/release/nomi-web.wasm" "$OUT/"
# It ships gzipped, a third of its size, under the 25 MiB that Cloudflare Pages
# takes of one file. The browser decompresses it itself (run-worker.js), so
# nothing depends on the host setting Content-Encoding. -n drops the name and
# mtime from the header, so the same wasm always gives the same .gz. `npm run
# build` (check-dist.mjs) fails on any file over 25 MiB and on an uncompressed
# nomi-web.wasm in dist/.
rm -f "$SITE_NOMI"/{nomi.wasm,nomi-draw.wasm,nomi-web.wasm}{,.gz} "$SITE_NOMI"/{wasm_exec,go-memfs}.js
gzip -9 -n -c "$OUT/nomi-web.wasm" > "$SITE_NOMI/nomi-web.wasm.gz"
rm -rf "$SITE_NOMI/engine"
cp -R "$SITE_LIB/engine" "$SITE_NOMI/engine"
size() { wc -c < "$1" | tr -d ' '; }
echo "nomi-web.wasm: $(size "$OUT/nomi-web.wasm") bytes, $(size "$SITE_NOMI/nomi-web.wasm.gz") gzipped"
[ "${1-}" = "--module" ] && exit 0

echo "==> grammar wasm + highlight queries"
# Use the committed grammar WASM instead of building it during deployment:
# recent tree-sitter-cli binaries can require a newer glibc than Cloudflare's
# build image, while older CLIs require Docker/Emscripten for WASM.
cp "$TS/tree-sitter-nomi.wasm" "$OUT/tree-sitter-nomi.wasm"
cp "$TS/queries/highlights.scm" "$OUT/highlights.scm"

echo "==> vendor web-tree-sitter@$WTS_VERSION, marked@$MARKED_VERSION, dompurify@$DOMPURIFY_VERSION"
VENDOR="$OUT/.vendor"
npm i --prefix "$VENDOR" --no-fund --no-audit --no-save \
  "web-tree-sitter@$WTS_VERSION" \
  "marked@$MARKED_VERSION" \
  "dompurify@$DOMPURIFY_VERSION" >/dev/null 2>&1
cp "$VENDOR/node_modules/web-tree-sitter/web-tree-sitter.js" "$OUT/"
cp "$VENDOR/node_modules/web-tree-sitter/web-tree-sitter.wasm" "$OUT/"
# marked + DOMPurify drive the hover tooltip's markdown rendering — see
# `syntax()` in tour-client.mjs. Vendored locally (not CDN) so the tour
# works offline and isn't subject to a third-party network dependency.
cp "$VENDOR/node_modules/marked/lib/marked.esm.js" "$OUT/marked.esm.js"
cp "$VENDOR/node_modules/dompurify/dist/purify.es.mjs" "$OUT/purify.es.mjs"

# docgen ARG...: run rust/nomi-docgen. It is linked without the whole-program
# optimization of a release, which takes longer than the pages do.
docgen() {
  CARGO_PROFILE_RELEASE_LTO=off cargo run --quiet --release \
    --manifest-path "$ROOT/rust/Cargo.toml" -p nomi-docgen -- "$@"
}

# Generate the stdlib API reference (tour/src/content/docs/reference/) from
# the stdlib's /// doc comments. Gitignored; regenerated here.
echo "==> generate stdlib reference (nomi-docgen)"
REF_DIR="$ROOT/tour/src/content/docs/reference"
mkdir -p "$REF_DIR"
rm -f "$REF_DIR"/*.md
docgen "$REF_DIR"

# The Specification pages (tour/src/content/docs/spec/), one per numbered
# section of docs/spec.md, which stays the one source. Gitignored; the
# spec's examples are tested from docs/spec.md itself.
echo "==> generate specification pages (nomi-docgen -spec)"
docgen -spec "$ROOT/docs/spec.md" "$ROOT/tour/src/content/docs/spec"

# The Writing Nomi pages (tour/src/content/docs/writing/), one per topic of
# docs/style.md, which stays the one source. Gitignored; the guide's
# examples are tested from docs/style.md itself.
echo "==> generate Writing Nomi pages (nomi-docgen -style)"
docgen -style "$ROOT/docs/style.md" "$ROOT/tour/src/content/docs/writing"

# The Tooling pages (tour/src/content/docs/tooling/), one per `##` section of
# docs/tooling.md, which stays the one source. Gitignored.
echo "==> generate Tooling pages (nomi-docgen -tooling)"
docgen -tooling "$ROOT/docs/tooling.md" "$ROOT/tour/src/content/docs/tooling"

# The Examples pages (tour/src/content/docs/examples/), from the Exercism
# solutions in tests/exercism. They are committed, since the doctests and
# tour.expect read them; this keeps a build current with the exercises, and
# the_examples_are_those_in_the_repository (rust/nomi-docgen/tests/pages.rs)
# fails while the committed pages are stale.
echo "==> generate examples (nomi-docgen -examples)"
docgen -examples "$ROOT/tests/exercism" "$ROOT/tour/src/content/docs/examples"

# The files for models: the cheat sheet's page (tour/src/content/docs/
# cheat-sheet.md, committed; the_cheat_sheet_is_the_one_in_the_repository, in
# the same file, fails while it is stale) from docs/cheatsheet.md, its one
# source, and llms.txt, llms-full.txt and cheatsheet.md at the site root
# (gitignored).
echo "==> generate the cheat sheet and llms.txt (nomi-docgen -llms)"
docgen -llms "$ROOT" "$ROOT/tour"

# The install scripts behind `curl -fsSL https://nomi-lang.org/install.sh | sh`
# and `irm https://nomi-lang.org/install.ps1 | iex`, from scripts/install.sh
# and scripts/install.ps1, their one sources, to the site root (gitignored).
echo "==> stage install.sh and install.ps1"
install -m 0644 "$ROOT/scripts/install.sh" "$ROOT/tour/public/install.sh"
install -m 0644 "$ROOT/scripts/install.ps1" "$ROOT/tour/public/install.ps1"

# Stage assets for the Starlight tour (tour): built wasm/grammar from $OUT,
# plus the committed client JS from the site's src/lib. The Starlight build
# serves these statically from public/nomi/ (gitignored) — the editable,
# run-on-type examples load from there (see tour/src/lib/tour-client.mjs).
echo "==> stage assets for the Starlight tour (tour)"
cp "$OUT/tree-sitter-nomi.wasm" \
   "$OUT/web-tree-sitter.wasm" "$OUT/web-tree-sitter.js" "$OUT/highlights.scm" \
   "$OUT/marked.esm.js" "$OUT/purify.es.mjs" "$SITE_NOMI/"
cp "$SITE_LIB/highlight.mjs" "$SITE_LIB/run-worker.js" "$SITE_LIB/tour-client.mjs" "$SITE_LIB/sound.mjs" "$SITE_LIB/sound-player.mjs" "$SITE_NOMI/"

echo "done → $OUT (+ $SITE_NOMI)"
