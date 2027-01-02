#!/usr/bin/env bash
# check-full.sh: the full check a batch passes before `make publish-main`
# squashes next to main (AGENTS.md, "Verification cadence").
#
# The steps, in the order they run, one at a time, since each builds with
# cargo in the same directory and uses every core:
#   - format: cargo fmt over the workspace, and every tracked .nomi file laid
#     out as `nomi fmt` lays it out;
#   - clippy: over the workspace and its tests, with no warning allowed;
#   - tourwasm: the tour's bundle, which expect reads;
#   - rust: the tests of the workspace, but for those that the steps below
#     run. The fuzz targets are among them. Each replays its saved inputs and
#     makes a few new ones;
#   - expect: every program that a golden file or the harvest records, the
#     blocks of the tour's pages, the programs of the spec, and the bundle
#     under Node, with the time that a page gives a block;
#   - lib: the packages under lib/;
#   - treesitter: the grammar's tests (when npx is on PATH);
#   - repo: what the repository says of itself (crates/nomi-repo);
#   - release: a release of this tree for this machine, built by
#     scripts/release.sh and installed from a server on this machine.
# The fuzz targets run for longer only when asked (FUZZ=1, or STEPS naming
# them; `make fuzz`), one after another, FUZZTIME each: they run after a push,
# not before it, and what they find is fixed on next for the following batch.
# Every step runs even when an earlier one fails; each prints its output,
# its exit status and its time, and the script exits 1 when any step
# failed.
# Each test binary has a time limit (TEST_TIMEOUT): one that passes it is
# killed, and cargo names it. A test that ran for over a minute is named above
# that. On Windows there is no limit.
# expect, lib and the fuzz targets run a release build, linked without the
# whole-program optimization of a release, which takes minutes for each
# test binary.
#
# Usage:
#   scripts/check-full.sh
#
#   FUZZ=1            also run the fuzz targets (`make fuzz` runs only them)
#   FUZZTIME=5m       how long each fuzz target runs (default 5m)
#   TEST_TIMEOUT=30m  the limit for each test binary (default 30m)
#   STEPS="a b ..."   run only the named steps: format clippy tourwasm rust
#                     expect lib treesitter repo release, and fuzz-<target>
#                     for each crates/nomi-<crate>/tests/fuzz*.rs (fuzz-cli
#                     fuzz-compile fuzz-format fuzz-lsp fuzz-phrase fuzz-vm
#                     fuzz-vm_templates); `fuzz` names every target. Empty
#                     runs every step but the fuzz targets, which FUZZ=1
#                     adds.

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MANIFEST="$ROOT/Cargo.toml"
STEPS="${STEPS:-}"
FUZZ="${FUZZ:-0}"
T0=$SECONDS
failed=()

# seconds TIME: TIME (90s, 5m, 1h, or a number of seconds) in seconds.
seconds() {
  local n="${1%[smh]}"
  if ! [[ "$n" =~ ^[1-9][0-9]*$ ]]; then
    echo "check-full: $1 is no time; write 90s, 5m or 1h" >&2
    return 1
  fi
  case "$1" in
    *m) echo $(( n * 60 )) ;;
    *h) echo $(( n * 3600 )) ;;
    *) echo "$n" ;;
  esac
}
FUZZ_SECONDS="$(seconds "${FUZZTIME:-5m}")" || exit 2
LIMIT="$(seconds "${TEST_TIMEOUT:-30m}")" || exit 2

# Cargo starts each test binary through its runner, which here is a Perl that
# sets an alarm and becomes the binary. A binary that is still there when the
# alarm goes off is ended by it.
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) ;;
  *)
    HOST="$(rustc -vV | sed -n 's/^host: //p' | tr 'a-z-' 'A-Z_')"
    [[ -n "$HOST" ]] || exit 2
    export "CARGO_TARGET_${HOST}_RUNNER=perl -e alarm(shift);exec(@ARGV) $LIMIT"
    ;;
esac

# FUZZERS are the fuzz targets, a line each: the step, the crate and the test.
FUZZERS="$(for file in "$ROOT"/crates/*/tests/fuzz*.rs; do
  crate="${file%/tests/*}"
  crate="${crate##*/}"
  test="$(basename "$file" .rs)"
  echo "fuzz-${crate#nomi-}${test#fuzz} $crate $test"
done)"

KNOWN="format clippy tourwasm rust expect lib treesitter repo release fuzz"
while read -r name _; do
  KNOWN="$KNOWN $name"
done <<<"$FUZZERS"
for name in $STEPS; do
  if [[ " $KNOWN " != *" $name "* ]]; then
    echo "check-full: no step named $name; the steps are: $KNOWN" >&2
    exit 2
  fi
done

# selected NAME: STEPS is empty, names NAME, or names NAME's group (`fuzz`
# for fuzz-lsp).
selected() {
  if [[ -z "$STEPS" ]]; then
    [[ "$1" != fuzz-* || "$FUZZ" == 1 ]]
    return
  fi
  [[ " $STEPS " == *" $1 "* || " $STEPS " == *" ${1%%-*} "* ]]
}

# step NAME CMD...: run CMD when NAME is selected.
step() {
  local name="$1"; shift
  selected "$name" || return 0
  echo ">> $name"
  local s=$SECONDS
  "$@"
  local rc=$?
  echo ">> $name exit $rc ($(( SECONDS - s ))s, $(( SECONDS - T0 ))s elapsed)"
  [[ $rc -eq 0 ]] || failed+=("$name")
}

# tests ARG...: cargo test over the workspace's manifest, going on past a
# test binary that fails.
tests() {
  cargo test --manifest-path "$MANIFEST" --no-fail-fast "$@"
}

release_tests() {
  CARGO_PROFILE_RELEASE_LTO=off tests --release "$@"
}

format() {
  local rc=0
  cargo fmt --all --manifest-path "$MANIFEST" -- --check || rc=1
  tests -p nomi-format --test differential a_tracked_file_is_formatted || rc=1
  return $rc
}

clippy() {
  cargo clippy --manifest-path "$MANIFEST" --workspace --all-targets -- -D warnings
}

tourwasm() {
  local log rc
  log="$(mktemp "${TMPDIR:-/tmp}/nomi-tourwasm.XXXXXX")"
  "$ROOT/scripts/build-tour-wasm.sh" >"$log" 2>&1
  rc=$?
  if [[ $rc -eq 0 ]]; then
    rm -f "$log"
  else
    tail -n 40 "$log"
    echo "   full log: $log"
  fi
  return $rc
}

# rust: nomi-repo's tests are the steps repo and release, and two test
# binaries of nomi-cli are the steps expect and lib, so the others of
# nomi-cli are named one by one, as they are in its directory.
rust() {
  local rc=0 file name others=()
  for file in "$ROOT"/crates/nomi-cli/tests/*.rs "$ROOT"/crates/nomi-cli/tests/*/main.rs; do
    name="${file#"$ROOT"/crates/nomi-cli/tests/}"
    name="${name%.rs}"
    name="${name%/main}"
    case "$name" in
      expect | lib_packages) ;;
      *) others+=(--test "$name") ;;
    esac
  done
  tests --workspace --exclude nomi-cli --exclude nomi-repo || rc=1
  tests -p nomi-cli --bins "${others[@]}" || rc=1
  return $rc
}

# expect: where the bundle or Node is missing the bundle's tests fail;
# without the first variable they pass and run nothing. They time each block,
# so the recorded programs, which use every core, do not run beside them.
expect() {
  local rc=0
  NOMI_REQUIRE_TOUR_WASM=1 NOMI_TOUR_RUN_BUDGET=1 \
    release_tests -p nomi-cli --test expect -- --nocapture bundle:: || rc=1
  NOMI_EXPECT=all \
    release_tests -p nomi-cli --test expect -- --nocapture --skip bundle:: || rc=1
  return $rc
}

lib() {
  release_tests -p nomi-cli --test lib_packages -- --nocapture
}

treesitter() {
  if ! command -v npx >/dev/null 2>&1; then
    echo "   npx is not on PATH; skipping the tree-sitter tests"
    return 0
  fi
  "$ROOT/scripts/tree-sitter.sh" test
}

repo() {
  tests -p nomi-repo --test repo
}

release() {
  local dist rc=0
  dist="$(mktemp -d "${TMPDIR:-/tmp}/nomi-release.XXXXXX")" || return
  NOMI_RELEASE_DIST="$dist" "$ROOT/scripts/release.sh" v0.0.0-dryrun &&
    NOMI_RELEASE_DIST="$dist" tests -p nomi-repo --test release || rc=1
  rm -rf "$dist"
  return $rc
}

# fuzz CRATE TEST: run the target for FUZZ_SECONDS. A target makes as many
# inputs as NOMI_FUZZ says, each from its number, so this gives it one range
# of numbers after another until the time is over. The first number is the
# clock's, so that no two runs make the same inputs. The ranges grow until one
# takes ten seconds, so the last one ends soon after the time does.
fuzz() {
  local count=100 from to end began
  release_tests -p "$1" --test "$2" --no-run || return
  from="$(date +%s)000000"
  end=$(( SECONDS + FUZZ_SECONDS ))
  while (( SECONDS < end )); do
    began=$SECONDS
    to=$(( from + count ))
    echo "   NOMI_FUZZ=$from..$to"
    NOMI_FUZZ="$from..$to" release_tests -p "$1" --test "$2" -- --nocapture || return
    from=$to
    if (( SECONDS - began < 10 )); then
      count=$(( count * 2 ))
    fi
  done
}

step format format
step clippy clippy
step tourwasm tourwasm
step rust rust
step expect expect
step lib lib
step treesitter treesitter
step repo repo
step release release
while read -r name crate test; do
  step "$name" fuzz "$crate" "$test" </dev/null
done <<<"$FUZZERS"

if [[ ${#failed[@]} -gt 0 ]]; then
  echo ">> FAILED after $(( SECONDS - T0 ))s: ${failed[*]}"
  exit 1
fi
echo ">> every step passed in $(( SECONDS - T0 ))s"
