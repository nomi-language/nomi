package expectation_test

import (
	"fmt"
	"os"
	"path/filepath"
	"testing"

	"github.com/nomi-language/nomi/internal/doctest"
	"github.com/nomi-language/nomi/internal/expectation"
	"github.com/nomi-language/nomi/internal/irbuild"
	"github.com/nomi-language/nomi/internal/tourgo"
)

// TestObjectsLinkToTheSameProgram runs the corpus, the tour's blocks and the
// deliberately-red fixtures with every lowering linked through objects
// (internal/irbuild's objects.go): each module of the program, the std
// modules it links and its std instances are encoded apart with
// ir.EncodeObject, decoded with one ir.Linker and linked by linkage name, so
// no pointer of the lowering survives into the run. Each transcript must be
// byte-identical to its committed record. Before encoding, ir.CheckLinkage
// requires every symbol two modules name to carry a linkage name, no two
// symbols to share one unless both are the same code, and a failure there
// fails the lowering, so a missing or colliding name shows here as a
// program that did not run.
//
// The corpus and the tour run a sample of every eighth program (about 20
// seconds); NOMI_OBJECTS_LINK=full runs all of them, as `make check-full`
// does, beside the irbuild fixtures under NOMI_LINK_OBJECTS=1. A program
// run through a generated FFI wrapper lowers in the wrapper's process,
// which sees only NOMI_LINK_OBJECTS.
func TestObjectsLinkToTheSameProgram(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; runs a sample of every population linked through objects; -short")
	}
	pinRecorderEnv(t)
	defer irbuild.LinkThroughObjects()()
	wtRoot, err := expectation.Root()
	if err != nil {
		t.Fatal(err)
	}
	every := 8
	if os.Getenv("NOMI_OBJECTS_LINK") == "full" {
		every = 1
	}
	compare := func(population string, id string, o observed) {
		t.Helper()
		set := committedSet(t, population)
		rec, ok := set.Lookup(id)
		if !ok {
			t.Errorf("%s: %s has no committed record", population, id)
			return
		}
		got := expectation.Normalize(o.transcript(), wtRoot)
		if got != rec.Transcript || o.exit != rec.Exit {
			t.Errorf("%s: %s linked through objects differs from its record (exit %d, want %d):\n%s",
				population, id, o.exit, rec.Exit, expectation.LineDiff(rec.Transcript, got))
		}
	}
	ran := 0
	root := filepath.Join(repoRoot(t), "tests")
	for i, rel := range nomiFilesUnder(t, root) {
		if i%every != 0 {
			continue
		}
		o, _ := runCommand(t, filepath.Join(root, rel))
		compare("corpus", rel, o)
		ran++
	}
	tourRoot, chapters := tourChapters(t)
	block := 0
	for _, chapter := range chapters {
		data, err := os.ReadFile(chapter)
		if err != nil {
			t.Fatal(err)
		}
		rel, err := filepath.Rel(tourRoot, chapter)
		if err != nil {
			t.Fatal(err)
		}
		for _, b := range doctest.ExtractBlocks(string(data), "nomi-run") {
			// A block that imports a module only the browser links has
			// no record (TestExpectation_Tour).
			if !b.Runs() || len(tourgo.Unlinked(b.Code)) > 0 {
				continue
			}
			block++
			if block%every != 0 {
				continue
			}
			o, _ := runTourBlock(b)
			compare("tour", fmt.Sprintf("%s:L%d", filepath.ToSlash(rel), b.Line), o)
			ran++
		}
	}
	fixtures := filepath.Join(repoRoot(t), "internal", "irbuild", "testdata")
	for _, rel := range failureFixtures {
		o, _ := runCommand(t, filepath.Join(fixtures, rel))
		compare("failure", rel, o)
		ran++
	}
	if ran < 100 {
		t.Fatalf("ran %d programs linked through objects; the enumeration is wrong", ran)
	}
	t.Logf("%d programs linked through objects ran as their records say", ran)
}
