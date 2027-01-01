#!/bin/sh
# Refreshes the golden files: the records under testdata/expectations and
# crates/nomi-cli/tests/harvest, and what the tour's pages and the cheat sheet
# show under their blocks (docs/contributing/harnesses.md, "Golden files").
# crates/nomi-cli/tests/expect runs each program and writes its record.
#
#   scripts/refresh-records.sh
#
#   NOMI_EXPECT="corpus:02-testing/ stdlib:lists"
#                 the records to write (default every source but the
#                 harvest)
#   LOGS=<dir>    where the run's whole output goes (a new directory under
#                 the system temp directory unless set)
#
# It prints how many records of each file were written differently, and the log
# names each. A run that fails prints its failing tests and its log's path, so
# no failure needs a second run to be read, and exits 1.
set -u
ROOT="$(dirname "$0")/.."
LOGS="${LOGS:-$(mktemp -d "${TMPDIR:-/tmp}/nomi-records.XXXXXX")}"
mkdir -p "$LOGS"
log="$LOGS/expect.log"
failed=0
# Every source but the harvest. Its records listed in differ.txt hold the
# answer the program should give, which the command does not give yet;
# writing them would record the defect. Name `harvest:<prefix>` to write one
# whose answer was fixed.
SOURCES="corpus stdlib failure tour reference pages"
start=$(date +%s)
if NOMI_REGENERATE_EXPECTATIONS=1 NOMI_EXPECT="${NOMI_EXPECT:-$SOURCES}" cargo test --release \
	--manifest-path "$ROOT/Cargo.toml" -p nomi-cli --test expect -- \
	--nocapture programs_print_what_is_recorded >"$log" 2>&1; then
	echo ">> records ok ($(($(date +%s) - start))s), log: $log"
else
	failed=1
	echo ">> records FAILED ($(($(date +%s) - start))s), log: $log"
	grep -E '^(error|Error:|thread .* panicked)|\.\.\. FAILED$|have no answer to record|has no answer to record' "$log" | head -40
fi
grep -E '^[a-z]+: [0-9]+ of [0-9]+ run: ' "$log"
git -C "$ROOT" status --short testdata crates/nomi-cli/tests/harvest tour/src/content docs/cheatsheet.md
exit $failed
