#!/bin/sh
# Refreshes the golden files under testdata/expectations, in the order
# AGENTS.md gives ("Golden files"): each run reads what the one before it
# wrote. Every run's whole output is kept in LOGS (a new directory under
# the system temp directory unless set), and a run that fails prints its
# failing tests and its log's path, so no failure needs a second run to
# be read. Exits 1 when any run failed.
set -u
ROOT="$(dirname "$0")/.."
LOGS="${LOGS:-$(mktemp -d "${TMPDIR:-/tmp}/nomi-records.XXXXXX")}"
mkdir -p "$LOGS"
failed=0
run() {
	name=$1
	shift
	start=$(date +%s)
	if NOMI_REGENERATE_EXPECTATIONS=1 go test -C "$ROOT" "$@" -count=1 -timeout 30m >"$LOGS/$name.log" 2>&1; then
		echo ">> $name ok ($(($(date +%s) - start))s)"
	else
		failed=1
		echo ">> $name FAILED ($(($(date +%s) - start))s), log: $LOGS/$name.log"
		grep -E '^(--- FAIL|    --- FAIL|FAIL|panic:)' "$LOGS/$name.log" | head -40
	fi
}
run expectations ./internal/expectation -run 'TestExpectation_(Corpus|Stdlib|Tour|Failure)$'
run irbuild ./internal/irbuild
run reference ./cmd/nomi-docgen -run TestReferenceInteractiveTestsOnTheVM
run image ./internal/vm -run TestIRImage_DecodedProgramsMatchTheCommittedRecords
git -C "$ROOT" status --short testdata
exit $failed
