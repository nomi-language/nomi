//go:build darwin || linux

package stdsystem

import (
	"os"
	"os/exec"
	"strconv"
	"strings"
	"testing"
)

// memory is what ps prints for the process, give or take what the process
// takes and returns between the two readings, which is less than all it has.
func TestSystem_MemoryIsWhatPsPrints(t *testing.T) {
	ps, err := exec.LookPath("ps")
	if err != nil {
		t.Skip("no ps here")
	}
	before := Memory()
	out, err := exec.Command(ps, "-o", "rss=", "-p", strconv.Itoa(os.Getpid())).Output()
	if err != nil {
		t.Fatalf("ps: %v", err)
	}
	after := Memory()
	kib, err := strconv.ParseInt(strings.TrimSpace(string(out)), 10, 64)
	if err != nil {
		t.Fatalf("ps printed %q", out)
	}
	const slack = 4 << 20
	if said := kib << 10; said < min(before, after)-slack || said > max(before, after)+slack {
		t.Errorf("ps prints %d bytes, memory is %d before and %d after", said, before, after)
	}
}
