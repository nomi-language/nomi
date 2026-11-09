package std

import (
	"os"
	"os/exec"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/internal/analysis"
)

// inFreshProcess runs the test named in a child process whose stdlib is
// made from the artifact this process makes, with env added, and reports
// whether the caller is that child. The stdlib's state is written only by a
// process whose own build of the base modules came first
// (analysis.EncodeStdState).
func inFreshProcess(t *testing.T, name string, env ...string) bool {
	if os.Getenv("NOMI_STD_STATE_CHILD") == "1" {
		return true
	}
	Shared()
	cmd := exec.Command(os.Args[0], "-test.run=^"+name+"$", "-test.count=1", "-test.v")
	cmd.Env = append(append(os.Environ(), "NOMI_STD_STATE_CHILD=1"), env...)
	out, err := cmd.CombinedOutput()
	if err != nil || !strings.Contains(string(out), "--- PASS: "+name) {
		t.Errorf("the child failed: %v\n%s", err, out)
	}
	return false
}

// TestStdState_AProcessReadsIt holds a process's stdlib to the state an
// earlier one wrote: the child writes it if no process has, and the
// grandchild reads it.
func TestStdState_AProcessReadsIt(t *testing.T) {
	if !inFreshProcess(t, "TestStdState_AProcessReadsIt") {
		return
	}
	if os.Getenv("NOMI_STD_STATE_GRANDCHILD") == "1" {
		if !sharedCore().fromStateFile {
			t.Fatal("the base modules were built, not read from their state")
		}
		return
	}
	if Shared() == nil {
		t.Fatal("no stdlib")
	}
	name := "TestStdState_AProcessReadsIt"
	cmd := exec.Command(os.Args[0], "-test.run=^"+name+"$", "-test.count=1", "-test.v")
	cmd.Env = append(os.Environ(), "NOMI_STD_STATE_GRANDCHILD=1")
	out, err := cmd.CombinedOutput()
	if err != nil || !strings.Contains(string(out), "--- PASS: "+name) {
		t.Errorf("the grandchild failed: %v\n%s", err, out)
	}
}

// TestStdState_ReadsBackAsTheBuild holds the stdlib's state, written and
// read back under another directory, to the base modules' build it was
// written from: every field of every object reachable from it
// (analysis.CheckStdStateRoundTrip).
func TestStdState_ReadsBackAsTheBuild(t *testing.T) {
	if !inFreshProcess(t, "TestStdState_ReadsBackAsTheBuild", "NOMI_STD_STATE=off") {
		return
	}
	lib := Shared()
	if sharedCore().fromStateFile {
		t.Fatal("the base modules were read from their state, not built")
	}
	st, dir := lib.state()
	start := time.Now()
	data, err := analysis.EncodeStdState(st, dir)
	if err != nil {
		t.Fatal(err)
	}
	t.Logf("%d modules, %d bytes, encoded in %v", len(st.Files), len(data), time.Since(start))
	for range 3 {
		start = time.Now()
		if _, err := analysis.DecodeStdState(data, dir, nil); err != nil {
			t.Fatal(err)
		}
		t.Logf("decoded in %v", time.Since(start))
	}
	if err := analysis.CheckStdStateRoundTrip(st, dir, "/elsewhere/std"); err != nil {
		t.Fatal(err)
	}
}
