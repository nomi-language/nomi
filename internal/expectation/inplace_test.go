package expectation_test

import (
	"os"
	"path/filepath"
	"regexp"
	"testing"

	"github.com/nomi-language/nomi/internal/expectation"
	"github.com/nomi-language/nomi/internal/vm"
)

// structUpdate matches a struct update's spread or a Struct.update call.
var structUpdate = regexp.MustCompile(`\{\s*\.\.|Struct\.update`)

// TestExpectation_InPlaceUpdatesRunAsCopying runs every corpus program that
// writes a struct update twice, once as `nomi run` and `nomi test` do, with
// updates whose base nothing reads again written in place
// (ir.InPlaceUpdates), and once with every update copying (vm.NoInPlaceEnv),
// and requires the two transcripts and exit statuses to be byte-identical
// and to match the committed record.
//
//	go test ./internal/expectation -run 'TestExpectation_InPlaceUpdatesRunAsCopying$' -count=1
func TestExpectation_InPlaceUpdatesRunAsCopying(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; runs every corpus program with a struct update twice; -short")
	}
	pinRecorderEnv(t)
	wtRoot, err := expectation.Root()
	if err != nil {
		t.Fatal(err)
	}
	root := filepath.Join(repoRoot(t), "tests")
	set := committedSet(t, "corpus")
	ran := 0
	for _, rel := range nomiFilesUnder(t, root) {
		path := filepath.Join(root, rel)
		src, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		if !structUpdate.Match(src) {
			continue
		}
		rec, recorded := set.Lookup(rel)
		if !recorded {
			// A helper file of a program, which runs as its entry.
			continue
		}
		t.Setenv(vm.NoInPlaceEnv, "")
		inPlace, _ := runCommand(t, path)
		t.Setenv(vm.NoInPlaceEnv, "1")
		copying, _ := runCommand(t, path)
		a := expectation.Normalize(inPlace.transcript(), wtRoot)
		b := expectation.Normalize(copying.transcript(), wtRoot)
		if a != b || inPlace.exit != copying.exit {
			t.Errorf("%s: in place differs from copying (exit %d, copying %d):\n%s",
				rel, inPlace.exit, copying.exit, expectation.LineDiff(b, a))
			continue
		}
		if a != rec.Transcript || inPlace.exit != rec.Exit {
			t.Errorf("%s differs from its record (exit %d, want %d):\n%s",
				rel, inPlace.exit, rec.Exit, expectation.LineDiff(rec.Transcript, a))
		}
		ran++
	}
	if ran < 20 {
		t.Fatalf("ran %d programs with struct updates; the enumeration is wrong", ran)
	}
	t.Logf("%d programs with struct updates ran alike in place and copying", ran)
}
