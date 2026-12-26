//go:build !analysisworkcount

package analysis

// The work counters, compiled to nothing, as rt's map counters are
// (rt/mapcount_off.go). workcount_on.go is the counting half, built with
// `-tags analysisworkcount`; the cost tests that read a counter re-run
// themselves under that tag (runCountingBuild), so a plain `go test` still
// checks the counts.

const workCounting = false

type workCounter struct{}

var leavesWork, coverageWork workCounter

func (*workCounter) add(int)   {}
func (*workCounter) reset(int) {}
func (*workCounter) read() int { return 0 }
