package vmhost_test

import (
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/irbuild"
	"github.com/nomi-language/nomi/vmhost"
)

// A listed std body the kept lowering declined (internal/irbuild's
// programstdlink.go) is reported at its own declaration, found by its
// linkage name, and not at the first declaration of the program or of std
// that has its bare name. The program declares its own `note` and calls
// std::pitch's `Pitch.note`, whose body declines at a planted call to
// `from_semitones`.
//
// The plant must be in place when the process makes its one kept lowering
// of the listed modules, so the test runs itself again in a child process
// with an artifact cache of its own, which holds no kept lowering yet.
func TestCheck_ALinkedStdDeclineIsPlacedAtItsDeclaration(t *testing.T) {
	const name = "TestCheck_ALinkedStdDeclineIsPlacedAtItsDeclaration"
	if os.Getenv("NOMI_TEST_LINKED_DECLINE_CHILD") == "" {
		cmd := exec.Command(os.Args[0], "-test.run=^"+name+"$", "-test.count=1", "-test.v")
		cmd.Env = append(os.Environ(), "NOMI_TEST_LINKED_DECLINE_CHILD=1", "NOMI_ARTIFACT_CACHE="+t.TempDir())
		out, err := cmd.CombinedOutput()
		if err != nil || !strings.Contains(string(out), "--- PASS: "+name) {
			t.Fatalf("the child with the planted decline failed: %v\n%s", err, out)
		}
		return
	}
	restore := irbuild.PlantDeclineForTest("from_semitones", "a planted decline")
	defer restore()
	path := writeProgram(t, `import std::io
import std::pitch.Pitch

struct Scale
    root: Int

    fn note(scale: Scale, step: Int) -> Int
        scale.root + step
    end
end

fn main()
    io.print(Scale.note(Scale{root: 1}, 2))
    io.print(Pitch.as_hertz(Pitch.note(.A, 4)))
end
`)
	err := vmhost.Check(path)
	var ds frontend.Diagnostics
	if !errors.As(err, &ds) {
		t.Fatalf("Check answered %v; want the diagnostic for `Pitch.note`", err)
	}
	if len(ds) != 1 {
		t.Fatalf("got %d diagnostics, want 1:\n%v", len(ds), err)
	}
	d := ds[0]
	const message = "the body of `fn note` is not supported yet, so `fn Pitch.note` cannot run"
	if filepath.Base(d.Path) != "pitch.nomi" || d.Message != message {
		t.Errorf("diagnostic = %s:%d:%d %q; want std/pitch.nomi's `Pitch.note` and %q", d.Path, d.Line, d.Col, d.Message, message)
	}
	src, readErr := os.ReadFile(d.Path)
	if readErr != nil {
		t.Fatalf("reading %s: %v", d.Path, readErr)
	}
	lines := strings.Split(string(src), "\n")
	if d.Line < 1 || d.Line > len(lines) || !strings.Contains(lines[d.Line-1], "pub fn note(note: Note, octave: Int) -> Pitch") {
		t.Errorf("diagnostic at %s:%d:%d, which is not `Pitch.note`'s declaration", d.Path, d.Line, d.Col)
	}
}
