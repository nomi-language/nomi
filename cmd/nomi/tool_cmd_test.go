package main

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// The generator fixture, from the repository root, where TestMain runs the
// tests: module csvdata ships tools, and module rates requires it.
var toolFixture = filepath.Join("testdata", "tools")

// `nomi tool <module> <name>` runs the module's tools/<name>.nomi in the
// current directory, with the access to files, the network and output that
// `nomi run` gives a program.
func TestToolCommand_RunsAModulesTool(t *testing.T) {
	rates, err := filepath.Abs(filepath.Join(toolFixture, "rates"))
	if err != nil {
		t.Fatal(err)
	}
	out, err := runNomiInDir(t, t.TempDir(), rates, "", "tool", "csvdata", "rows", "data/rates.csv", "data/names.csv")
	if err != nil {
		t.Fatalf("nomi tool: %v\n%s", err, out)
	}
	if want := "data/rates.csv: 3 rows\ndata/names.csv: 3 rows\n"; out != want {
		t.Errorf("nomi tool printed:\n%s\nwant:\n%s", out, want)
	}
	out, err = runNomiInDir(t, t.TempDir(), rates, "", "tool", "csvdata", "nope")
	if err == nil || !strings.Contains(out, "module csvdata has no tool nope: there is no tools/nope.nomi in") {
		t.Errorf("an unknown tool: %v\n%s", err, out)
	}
	out, err = runNomiInDir(t, t.TempDir(), rates, "", "tool", "nomodule", "rows")
	if err == nil || !strings.Contains(out, "no module nomodule: it is neither this module nor one its go.mod requires") {
		t.Errorf("an unknown module: %v\n%s", err, out)
	}
}

// A generator's --check finds the fixture's generated files current, so
// they are what the generator writes.
func TestToolCommand_TheFixturesGeneratedFilesAreCurrent(t *testing.T) {
	rates, err := filepath.Abs(filepath.Join(toolFixture, "rates"))
	if err != nil {
		t.Fatal(err)
	}
	out, err := runNomiInDir(t, t.TempDir(), rates, "", "tool", "csvdata", "generate", "--check")
	if err != nil || out != "up to date\n" {
		t.Errorf("nomi tool csvdata generate --check: %v\n%s", err, out)
	}
}

// A tool whose main returns an Err fails with the error after "error: " and,
// for the choices generator, writes nothing: a word that is not snake_case
// stops it before it writes enums.nomi.
func TestToolCommand_AToolsErrStopsIt(t *testing.T) {
	dir := t.TempDir()
	for _, module := range []string{"cafe", "choices"} {
		if err := os.CopyFS(filepath.Join(dir, module), os.DirFS(filepath.Join(toolFixture, module))); err != nil {
			t.Fatal(err)
		}
	}
	cafe := filepath.Join(dir, "cafe")
	if err := os.WriteFile(filepath.Join(cafe, "enums.choices"), []byte("Size: Small medium large\nRoast: light medium dark\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	enums := filepath.Join(cafe, "enums.nomi")
	before, err := os.ReadFile(enums)
	if err != nil {
		t.Fatal(err)
	}
	out, err := runNomiInDir(t, t.TempDir(), cafe, "", "tool", "choices", "generate")
	if code := exitCode(err); code != 1 {
		t.Errorf("nomi tool choices generate exited %d (%v), want 1\n%s", code, err, out)
	}
	if want := "error: enums.choices:1: `Small` is not a snake_case word\n"; out != want {
		t.Errorf("nomi tool printed:\n%s\nwant:\n%s", out, want)
	}
	after, err := os.ReadFile(enums)
	if err != nil {
		t.Fatal(err)
	}
	if string(after) != string(before) {
		t.Errorf("the tool wrote enums.nomi after its error:\n%s", after)
	}
}
