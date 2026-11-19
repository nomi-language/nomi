package irbuild

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// maxOperatorFormSites is how many distinct source sites of each known
// disagreement between an operator's record and the route the builder
// lowers it by (verifyOperatorForm, operatorPairs) the programs
// TestIRGolden_RecordsMatchTheVM runs reach. Each count only goes down,
// as the stage named removes the class:
//
//   - "written, structural": an `==` the builder writes to reuse compare
//     (structuralEqualCall, containerEqualCall). Stage 8a: the switch on
//     the record makes the detour unnecessary.
//
// An operator over a type parameter resolves at its instance's checker
// types (checkSubstCensus), so a per-instance record left unresolved is
// no listed pair and fails the run.
// Agreed pairs and pairs by design are counted and logged, not held: an
// impl called as its record names it, an impl the machine computes
// itself lowered by the route machineImpls gives it (Int's `+` natively,
// List's `+` as its concatenation, List's and a derived enum's Equatable
// by shape), and the Int arithmetic of tupleHashOf's hash mix.
var maxOperatorFormSites = map[string]int{
	"written, structural": 0,
}

// heldOperatorClasses are the classes maxOperatorFormSites holds: every
// pair of operatorPairs neither agreed nor by design.
func heldOperatorClasses() map[string]bool {
	held := map[string]bool{}
	for _, c := range operatorPairs {
		if !c.agreed && !c.byDesign {
			held[c.name] = true
		}
	}
	return held
}

// operatorRatchet holds the operator census to maxOperatorFormSites.
func operatorRatchet() censusRatchet {
	return censusRatchet{what: "operator sites", held: heldOperatorClasses(), max: maxOperatorFormSites,
		fix: "lower the operator as its record says"}
}

// An operator lowered by a route its record is not listed with fails the
// lowering, naming the operator's position and both answers. With the
// pair listed, the same program lowers.
func TestVerifyOperatorForm_AnUnlistedPairFails(t *testing.T) {
	path := filepath.Join(t.TempDir(), "main.nomi")
	src := `type Score Int

impl Add<Score, Score> for Score
  fn add(_lhs: Score, _rhs: Score) -> Score
    Score(1)
  end
end

fn main()
  dbg Score(2) + Score(3)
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
		t.Fatalf("the program does not lower with every pair listed: %s", failure)
	}
	pair := operatorPair{answerProgramImpl, routeImpl}
	class := operatorPairs[pair]
	delete(operatorPairs, pair)
	defer func() { operatorPairs[pair] = class }()
	want := "main.nomi:10:16: the builder lowers the operator through an impl, and the record answers it by the program's impl"
	if failure := lower(); !strings.Contains(failure, want) {
		t.Fatalf("lowering with the pair unlisted failed with %q, want it to name %q", failure, want)
	}
}
