#!/bin/sh
# Refreshes the golden files under testdata/expectations, in the order
# AGENTS.md gives ("Golden files"): each run reads what the one before it
# wrote. Every run's whole output is kept in LOGS (a new directory under
# the system temp directory unless set), and a run that fails prints its
# failing tests and its log's path, so no failure needs a second run to
# be read. Exits 1 when any run failed.
#
# The Go engine writes the files of the first two runs, and the Rust engine
# then writes them again (rust/nomi-cli/tests/expect). The counts printed after
# the third say how many records the two write differently, and its log names
# each.
set -u
ROOT="$(dirname "$0")/.."
LOGS="${LOGS:-$(mktemp -d "${TMPDIR:-/tmp}/nomi-records.XXXXXX")}"
mkdir -p "$LOGS"
failed=0
run() {
	name=$1
	shift
	start=$(date +%s)
	if NOMI_REGENERATE_EXPECTATIONS=1 "$@" >"$LOGS/$name.log" 2>&1; then
		echo ">> $name ok ($(($(date +%s) - start))s)"
	else
		failed=1
		echo ">> $name FAILED ($(($(date +%s) - start))s), log: $LOGS/$name.log"
		grep -E '^(--- FAIL|    --- FAIL|FAIL|panic:|error|Error:)' "$LOGS/$name.log" | head -40
	fi
}
go_test() {
	go test -C "$ROOT" "$@" -count=1 -timeout 30m
}
run expectations go_test ./internal/expectation -run 'TestExpectation_(Corpus|Stdlib|Tour|Failure)$'
run reference go_test ./cmd/nomi-docgen -run TestReferenceInteractiveTestsOnTheVM
run rust-expectations env NOMI_EXPECT=all cargo test --release --manifest-path "$ROOT/rust/Cargo.toml" -p nomi-cli --test expect -- --nocapture
grep -E '^(corpus|stdlib|failure|tour|reference): [0-9]+ of ' "$LOGS/rust-expectations.log"
run irbuild go_test ./internal/irbuild
run image go_test ./internal/vm -run TestIRImage_DecodedProgramsMatchTheCommittedRecords
git -C "$ROOT" status --short testdata
exit $failed
