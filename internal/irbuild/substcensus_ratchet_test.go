package irbuild

import (
	"fmt"
	"sort"
	"strings"
	"testing"
)

// maxSubstWithoutCheckerTypes is how many type parameters of instances the
// programs TestIRGolden_RecordsMatchTheVM runs enter with no checker type
// beside their kind, by entry (substFrame, substCensus): each parameter of
// each instance of one program's lowering once. An entry that reads its
// instance's arguments off an annotation or an operand kind has none, and
// each count only goes down as entries read the checker's record instead.
var maxSubstWithoutCheckerTypes = map[substEntry]int{
	// Instances spelled in an annotation (`b: Box<Int>`), and the impls of
	// those instances and of std containers at a program type, whose
	// arguments are read off the receiver kind.
	substType: 36,
	substImpl: 50,
	// Generic interface instances named from a frame or a kind
	// (declaredIface, instimpl.go, stdprogiface.go) rather than from an
	// impl block's record.
	substIfaceImpl: 22,
	// Parameter defaults of a generic interface's functions.
	substIfaceDefault: 6,
	// Std impl members a receiver kind selects (stdRecvTypeArgs) and the
	// std instances the builder asks for at operand kinds: equality,
	// Display, hashing, iteration.
	substStd: 43,
	// Generic refinements spelled in an annotation.
	substRefinement: 0,
}

// checkSubstCensus fails when an entry's count rises past its maximum, and
// logs one that fell. A fall is not a failure: the count depends on how
// much this process lowers, and a run that reads std's lowering from the
// artifact cache a first run wrote enters fewer instances (157 against 237
// when this was written). Lower a maximum from a run with a fresh cache
// (NOMI_ARTIFACT_CACHE set to an empty directory).
func checkSubstCensus(t *testing.T, counts map[substEntry]int) {
	t.Helper()
	var lines []string
	total := 0
	for e := substEntry(0); e < substEntries; e++ {
		n, max := counts[e], maxSubstWithoutCheckerTypes[e]
		total += n
		if n > 0 || max > 0 {
			lines = append(lines, fmt.Sprintf("%s: %d", e, n))
		}
		switch {
		case n > max:
			t.Errorf("%d type parameters of %s instances are entered with no checker type, and at most %d may: read the instance's arguments from the checker's record", n, e, max)
		case n < max:
			t.Logf("%d type parameters of %s instances are entered with no checker type: lower maxSubstWithoutCheckerTypes[%s] to %d", n, e, substEntryGoName(e), n)
		}
	}
	sort.Strings(lines)
	t.Logf("instance type parameters with no checker type: %d (%s)", total, strings.Join(lines, ", "))
}

// substEntryGoName is e's constant name, for a failure message.
func substEntryGoName(e substEntry) string {
	return [substEntries]string{
		substMono: "substMono", substNested: "substNested", substType: "substType",
		substImpl: "substImpl", substMethod: "substMethod", substIfaceImpl: "substIfaceImpl",
		substIfaceDefault: "substIfaceDefault", substStd: "substStd",
		substAlias: "substAlias", substRefinement: "substRefinement", substProbe: "substProbe",
	}[e]
}
