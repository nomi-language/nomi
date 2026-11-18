package irbuild

import (
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"
)

// maxOperatorFormSites is how many distinct source sites of each known
// disagreement between an operator's record and the route the builder
// lowers it by (verifyOperatorForm, operatorPairs, operatorWriters) the
// programs TestIRGolden_RecordsMatchTheVM runs reach. Each count only
// goes down, as the stage named removes the class:
//
//   - "std impl, structural": std's Equatable for List, Map, Set, Vector,
//     Bytes, Byte, Unit, Dynamic or Regex, whose body is `a == b`, lowered
//     as an ir.Compare by shape. Stage 2: ByImpl of an impl the machine
//     implements is lowered from the record's identity.
//   - "derived impl, structural": a derived Equatable (Maybe, Result, an
//     enum, a distinct) lowered by shape. Stage 2, from the record's
//     Derived.
//   - "primitive, impl": an operator over a type parameter whose instance
//     the checker answers with no record (a primitive: Decimal or String
//     ordering, Bytes `==`, Byte `~~~`), or with none where several Add
//     blocks fit (`Day + Days`), which the builder lowers through an impl
//     chosen by kind. Stage 1: the checker answers an operator at an
//     instance block first, narrowed by the interface's arguments.
//   - "primitive, structural": `==` over a type parameter whose instance
//     is Unit, which the checker answers with no record and the builder
//     lowers by shape (the type operation grid's "unit × generic
//     equatable" reaches it; no golden program does). Stage 1.
//   - "structural, impl": a collection's `+` at an instance, which the
//     checker answers structurally and the builder lowers through std's
//     Add impl. Stage 1.
//   - "written, structural": an `==` the builder writes to reuse compare
//     (structuralEqualCall, containerEqualCall). Stage 8a: the switch on
//     the record makes the detour unnecessary.
//   - "unrecorded call by <writer>": an operator lowered through an
//     `ast.Call` the builder writes with no record (stdEquality,
//     stdRankedCompare, rankedCompare, comparableRankedCompare,
//     stdGenericOperatorCall, and binary's List `+`). Stage 3d: the call
//     carries the operator's record.
//
// Agreed pairs and pairs by design are counted and logged, not held:
// std's host fn for Int, Float and String operators and Bool's derived
// Equatable and Comparable, lowered natively, and the Int arithmetic of
// tupleHashOf's hash mix.
var maxOperatorFormSites = map[string]int{
	"std impl, structural":                         114,
	"derived impl, structural":                     269,
	"primitive, impl":                              2,
	"primitive, structural":                        0,
	"structural, impl":                             0,
	"written, structural":                          0,
	operatorWriterClass("stdEquality"):             95,
	operatorWriterClass("stdRankedCompare"):        9,
	operatorWriterClass("rankedCompare"):           0,
	operatorWriterClass("comparableRankedCompare"): 8,
	operatorWriterClass("stdGenericOperatorCall"):  0,
	operatorWriterClass("binary"):                  56,
}

// heldOperatorClasses are the classes maxOperatorFormSites holds: every
// pair of operatorPairs neither agreed nor by design, and every writer.
func heldOperatorClasses() map[string]bool {
	held := map[string]bool{}
	for _, c := range operatorPairs {
		if !c.agreed && !c.byDesign {
			held[c.name] = true
		}
	}
	for w := range operatorWriters {
		held[operatorWriterClass(w)] = true
	}
	return held
}

// checkOperatorCensus fails when a held class's sites rise past its
// maximum, naming them, and logs one that fell. A fall is logged, not
// failed, as checkSubstCensus does, so the check never depends on what
// else the process lowered or read from the artifact cache. The counts
// were the same with an empty artifact cache, with a warm one, and after
// the package's other ratchet tests ran first; lower a maximum from a run
// with NOMI_ARTIFACT_CACHE set to an empty directory.
func checkOperatorCensus(t *testing.T, sites map[string][]string) {
	t.Helper()
	held := heldOperatorClasses()
	for class := range maxOperatorFormSites {
		if !held[class] {
			t.Errorf("maxOperatorFormSites holds %q, which is no known disagreement of operatorPairs or operatorWriters: remove it", class)
		}
	}
	var lines []string
	for class := range sites {
		lines = append(lines, fmt.Sprintf("%s: %d", class, len(sites[class])))
	}
	for class := range held {
		n := len(sites[class])
		max, listed := maxOperatorFormSites[class]
		switch {
		case !listed:
			t.Errorf("%q is a known disagreement with no maxOperatorFormSites entry: add it at %d", class, n)
		case n > max:
			list := append([]string(nil), sites[class]...)
			sort.Strings(list)
			t.Errorf("%d operator sites are lowered as %q, and at most %d may: lower the operator as its record says:\n  %s",
				n, class, max, strings.Join(list, "\n  "))
		case n < max:
			t.Logf("%d operator sites are lowered as %q: lower its maxOperatorFormSites entry to %d", n, class, n)
		}
	}
	sort.Strings(lines)
	t.Logf("operator sites by class: %s", strings.Join(lines, ", "))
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
