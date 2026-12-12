//go:build !(js && wasm)

package main

import (
	"os"
	"os/exec"
	"strings"
	"testing"
)

// The drawing runner is small because it links no front end: the page's
// compiler compiles a program and hands this module its image, so the heap
// the collector marks while a picture plays is the program's own. A change
// that imports the front end into it, through vmrunner, the VM or an
// adapter, puts the compiler's code back in it and fails here.
func TestTheDrawingRunnerLinksNoFrontEnd(t *testing.T) {
	cmd := exec.Command("go", "list", "-deps", ".")
	cmd.Env = append(os.Environ(), "GOOS=js", "GOARCH=wasm")
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("GOOS=js go list -deps: %v\n%s", err, out)
	}
	deps := map[string]bool{}
	for _, line := range strings.Fields(string(out)) {
		deps[line] = true
	}
	const nomi = "github.com/nomi-language/nomi/"
	for _, need := range []string{"vmrunner", "internal/vm", "internal/stdcanvas"} {
		if !deps[nomi+need] {
			t.Fatalf("go list did not report %s, which the runner runs programs with; this test is checking nothing", need)
		}
	}
	for _, pkg := range []string{"internal/frontend", "internal/analysis", "internal/irbuild", "internal/parser", "internal/lexer", "internal/ast", "vmhost", "std"} {
		if deps[nomi+pkg] {
			t.Errorf("the drawing runner imports %s, part of the compiler it is kept apart from", pkg)
		}
	}
}
