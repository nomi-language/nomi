#!/usr/bin/env bash
# Builds the tour's compiler and engine from the Rust workspace, with the
# script that loads them, into tour/.wasm-build-rs (gitignored). The site does
# not use it: tour/public holds what scripts/build-tour-wasm.sh builds.
#
# It needs Rust's wasm32-wasip1 target, and installs nothing.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/tour/.wasm-build-rs"
crate="$root/rust/nomi-web"

# An expression of any depth is read by calls of that depth, so the module has
# more of a stack than the 1 MiB that the linker gives.
CARGO_PROFILE_RELEASE_STRIP=symbols RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-zstack-size=16777216" cargo build \
  --release --manifest-path "$root/rust/Cargo.toml" \
  --target wasm32-wasip1 --package nomi-web

target="${CARGO_TARGET_DIR:-$root/rust/target}"
rm -rf "$out"
mkdir -p "$out"
cp "$crate"/*.mjs "$out/"
cp "$target/wasm32-wasip1/release/nomi-web.wasm" "$out/"
gzip -9 -n -c "$out/nomi-web.wasm" > "$out/nomi-web.wasm.gz"

size() { wc -c < "$1" | tr -d ' '; }
echo "nomi-web.wasm: $(size "$out/nomi-web.wasm") bytes, $(size "$out/nomi-web.wasm.gz") gzipped"
