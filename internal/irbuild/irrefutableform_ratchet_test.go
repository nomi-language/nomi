package irbuild

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// maxIrrefutableSites is how many distinct source sites of each class of
// the builder's own answer to whether a pattern can fail that is not the
// record's (noteIrrefutable, irrefutableClasses) the programs
// TestIRGolden_RecordsMatchTheVM runs reach. Each count only goes down.
// The counts were the same with the artifact cache empty, warm and off.
// Over `nomi test tests` and `nomi test std` the classes had 58 sites
// where caseArmTest tests a pattern that always matches (`User{name:}`,
// `Id(x)`, `.L(n) or .R(n) when n > 0`), 3 patterns with no record (the
// Debug the builder writes for a type a body declares), 6 nested tuples
// of names tupleCaseIrrefutable tests, 2 `assert P = v` and 1 binding
// payload (`Ok(Unit) = r else ...`) that always match, and one binding
// that leaves where its `else` could fall back. No site leaves out a test
// the record says can fail.
var maxIrrefutableSites = map[string]int{
	"caseArmTest: tests a pattern the record says always matches":                      21,
	"caseArmTest: a pattern with no record":                                            4,
	"tupleCaseIrrefutable: tests a pattern the record says always matches":             0,
	"tupleCaseIrrefutable: a pattern with no record":                                   0,
	"irSingletonPattern: tests a pattern the record says always matches":               0,
	"irSingletonPattern: a pattern with no record":                                     0,
	"irPatternAlwaysMatches: tests a pattern the record says always matches":           0,
	"irPatternAlwaysMatches: a pattern with no record":                                 0,
	"irBlockTargeted in patternAssert: tests a pattern the record says always matches": 0,
	"irBlockTargeted in patternAssert: a pattern with no record":                       0,
	"irBlockTargeted in orPatternTest: tests a pattern the record says always matches": 0,
	"irBlockTargeted in orPatternTest: a pattern with no record":                       0,
	"elseFallback: leaves where the record has a payload":                              0,
}

// irrefutableRatchet holds the irrefutable pattern census to
// maxIrrefutableSites: every class irrefutableClasses holds.
func irrefutableRatchet() censusRatchet {
	r := censusRatchet{what: "pattern refutability sites", held: map[string]bool{}, max: maxIrrefutableSites,
		fix: "read the checker's record of whether the pattern always matches"}
	for class, held := range irrefutableClasses {
		if held {
			r.held[class] = true
		}
	}
	return r
}

// A decision about whether a pattern can fail that irrefutableClasses
// does not list fails the lowering, naming the site and the class. With
// every class listed, the same program lowers.
func TestNoteIrrefutable_AnUnlistedClassFails(t *testing.T) {
	path := filepath.Join(t.TempDir(), "main.nomi")
	src := `import std::io

fn main()
    pair = (1, 2)
    case pair
        (a, b) -> io.print("${a + b}")
    end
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
	class := irrefutableClass(irrefutableAtArm, irrefutableAgrees)
	held := irrefutableClasses[class]
	delete(irrefutableClasses, class)
	defer func() { irrefutableClasses[class] = held }()
	want := `main.nomi:6:9: whether a pattern always matches is decided "caseArmTest: agrees with the record", which no class lists`
	if failure := lower(); !strings.Contains(failure, want) {
		t.Fatalf("lowering with the class unlisted failed with %q, want it to name %q", failure, want)
	}
}
