package irbuild

import (
	"strings"
	"testing"
)

// A generic owner function called where the checker left its own type
// argument open (`Box.flat(Box.Full(None))`, flat<T> over `Box<Maybe<T>>`)
// is instantiated at the holes filled by position, as a generic fn's call
// is (filledMethodInstance): from the declaring file's tests
// (genericMethodItem) and from another file (siblingMethodInstance).
// Before, the open parameter solved nothing and the call declined.
func TestOwnerFnOpenTypeArg_Instantiates(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	want := "True\nTrue\nSome(2)\n"
	got := vmReference(fixture("owner_fn_open_type_arg/main.nomi"))
	if got.stdout != want || got.stderr != "" || got.exit != 0 {
		t.Fatalf("VM run (exit %d):\n--- stdout ---\n%s--- stderr ---\n%s--- want ---\n%s",
			got.exit, got.stdout, got.stderr, want)
	}
	tests := vmReference(fixture("owner_fn_open_type_arg/boxes.nomi"))
	if tests.exit != 0 || !strings.Contains(tests.stdout, "2 passed, 0 failed") {
		t.Fatalf("VM test run (exit %d):\n--- stdout ---\n%s--- stderr ---\n%s", tests.exit, tests.stdout, tests.stderr)
	}
}
