package irbuild

import (
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"
)

// maxExprKindSites is how many distinct source sites of each known way the
// kind the builder lowers an expression at and the type the checker
// recorded for it differ (verifyExprKind, knownExprKindClasses) the
// programs TestIRGolden_RecordsMatchTheVM runs reach, in their own files
// (a site in a std file is counted apart). Each count only goes down. Every class's cause is in
// knownExprKindClasses.
//
// The verifier runs on every expression lowerExact answers, in every test
// binary, and in any binary under NOMI_SUBST_VERIFY=1 (substVerify): the
// corpus, std's cases, the tour, the spec's programs, the type grid and the
// feature matrix all lower through it, and an unlisted disagreement fails
// there at once. Only this test's population is counted and held, with
//
//	go test ./internal/irbuild -run '^TestIRGolden_RecordsMatchTheVM$' -count=1 -v
//
// whose log gives each tally: the sites that agree, by the record they
// agree with; the classes; the sites with no record, by why; and the
// sites in std files apart, which are reported and never held.
// NOMI_CALLEE_LOG=<file> writes an unlisted disagreement to the file
// instead of failing, to list them all in one run. The program's counts,
// agreements and sites with no record included, are the same with
// NOMI_ARTIFACT_CACHE set to an empty directory, to the same directory
// warm, and to off.
//
// The classes the other populations reach and this one does not are held
// at 0 here, and pass wherever they are met: a generic call instantiated
// at its arguments' kinds (the type grid's `d: Display = Iter.loop(...)`),
// an impl lowered outside its where bound (std/presence's FromJson for a
// Presence of a type without one, in the feature matrix), Bool's variants
// at their host types (std/bool), a function value keeping its where bound
// (tests/exercism's custom-set and binary-search-tree), a partial's Iter
// parameter and a literal recorded at its position's Iter type (tests/).
var maxExprKindSites = map[exprKindClass]int{
	exprKindHeldConcrete:      0,
	exprKindCallSiteDefault:   3,
	exprKindOutsideBound:      0,
	exprKindVariantAtEnum:     0,
	exprKindUnprojected:       5,
	exprKindBoundFuncValue:    0,
	exprKindCaptureView:       0,
	exprKindLiteralAtPosition: 0,
	exprKindCallOfValue:       1,
}

// checkExprKindCensus fails when a class's sites in the programs' own
// files rise past its maximum, naming them, and logs one that fell, as
// checkOperatorCensus does, so the check never depends on what else the
// process lowered or read from the artifact cache. It logs the agreements
// and the sites with no record by kind, and the counts in std files
// apart.
func checkExprKindCensus(t *testing.T, counts exprKindTallies) {
	t.Helper()
	program, std := counts.program, counts.std
	for class := range maxExprKindSites {
		if _, known := knownExprKindClasses[class]; !known {
			t.Errorf("maxExprKindSites holds %q, which knownExprKindClasses does not list: remove it", class)
		}
	}
	for class := range knownExprKindClasses {
		n := len(program.classes[class])
		max, listed := maxExprKindSites[class]
		switch {
		case !listed:
			t.Errorf("%q is a known class with no maxExprKindSites entry: add it at %d", class, n)
		case n > max:
			list := append([]string(nil), program.classes[class]...)
			sort.Strings(list)
			t.Errorf("%d expressions are lowered %q, and at most %d may be: lower them at the kind the checker records:\n  %s",
				n, class, max, strings.Join(list, "\n  "))
		case n < max:
			t.Logf("%d expressions are lowered %q: lower its maxExprKindSites entry to %d", n, class, n)
		}
	}
	t.Logf("expression kinds in the programs' files: %s", program.summary())
	t.Logf("expression kinds in std files: %s", std.summary())
}

// summary spells a tally: its agreements, its classes and its sites with
// no record, each by name with its count, and the share of the recorded
// sites that agree.
func (t tally) summary() string {
	var agree, classes, noRecord []string
	agreed, disagreed := 0, 0
	for a, n := range t.agree {
		agree = append(agree, fmt.Sprintf("%s: %d", a, n))
		agreed += n
	}
	for c, sites := range t.classes {
		classes = append(classes, fmt.Sprintf("%s: %d", c, len(sites)))
		disagreed += len(sites)
	}
	for r, n := range t.noRecord {
		noRecord = append(noRecord, fmt.Sprintf("%s: %d", r, n))
	}
	sort.Strings(agree)
	sort.Strings(classes)
	sort.Strings(noRecord)
	rate := 0.0
	if agreed+disagreed > 0 {
		rate = 100 * float64(agreed) / float64(agreed+disagreed)
	}
	return fmt.Sprintf("agree (%.3f%% of recorded sites) {%s}; disagree {%s}; no record {%s}",
		rate, strings.Join(agree, ", "), strings.Join(classes, ", "), strings.Join(noRecord, ", "))
}

// An expression lowered at a kind its record disagrees with in a way no
// listed class covers fails the lowering, naming the expression's position
// and both answers. With the class listed, the same program lowers.
func TestVerifyExprKind_AnUnlistedDisagreementFails(t *testing.T) {
	path := filepath.Join(t.TempDir(), "main.nomi")
	src := `pub opaque struct Bag<T>
    items: List<T>
end

impl Bag<T>
    pub fn from(values: List<T>) -> Bag<T> where T: Comparable
        Iter.reduce(values, Bag{items: []}, Bag.add)
    end

    pub fn add(b: Bag<T>, x: T) -> Bag<T> where T: Comparable
        {items: [..b.items, x]}
    end

    pub fn items(b: Bag<T>) -> List<T>
        b.items
    end
end

fn main()
    dbg Bag.from([1, 2]) |> Bag.items()
end
`
	if err := os.WriteFile(path, []byte(src), 0o600); err != nil {
		t.Fatal(err)
	}
	p, err := Analyze(path)
	if err != nil {
		t.Fatalf("the front end rejects this, so the test checks nothing: %v", err)
	}
	lower := func() (failure string) {
		defer func() {
			if r := recover(); r != nil {
				failure = fmt.Sprint(r)
			}
		}()
		if _, _, err := GenerateIR(p); err != nil {
			return err.Error()
		}
		return ""
	}
	if failure := lower(); failure != "" {
		t.Fatalf("the program does not lower with every class listed: %s", failure)
	}
	cause := knownExprKindClasses[exprKindBoundFuncValue]
	delete(knownExprKindClasses, exprKindBoundFuncValue)
	defer func() { knownExprKindClasses[exprKindBoundFuncValue] = cause }()
	want := "main.nomi:7:48: the builder lowers this FieldAccess at (Bag, Int) -> Bag, and the checker records it as (Bag<T>, T) -> Bag<T> (an unsupported type)"
	if failure := lower(); !strings.Contains(failure, want) {
		t.Fatalf("lowering with the class unlisted failed with %q, want it to name %q", failure, want)
	}
}
