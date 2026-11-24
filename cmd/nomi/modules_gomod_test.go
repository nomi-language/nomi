package main

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// `nomi new` writes the go.mod nomi keeps, and `nomi check` fails, naming
// `nomi fetch`, while that go.mod is missing or names another path.
func TestCheck_FailsOnAGoModNomiWouldWriteOtherwise(t *testing.T) {
	c := newModuleCLI(t)
	tmp := t.TempDir()
	nomi := c.run
	if out, stderr, err := nomi(tmp, "new", "example.com/checked"); err != nil || !strings.Contains(out, "checked/go.mod") {
		t.Fatalf("nomi new: %v\n%s\n%s", err, out, stderr)
	}
	dir := filepath.Join(tmp, "checked")
	goMod := filepath.Join(dir, "go.mod")
	passes := func(why string) {
		t.Helper()
		if out, stderr, err := nomi(dir, "check", "."); err != nil {
			t.Fatalf("nomi check %s: %v\n%s\n%s", why, err, out, stderr)
		}
	}
	fails := func(why, want string) {
		t.Helper()
		out, stderr, err := nomi(dir, "check", ".")
		if err == nil || !strings.Contains(stderr, "FAIL go.mod: "+want) || !strings.Contains(stderr, "run `nomi fetch` to write it") {
			t.Fatalf("nomi check %s: %v, want a failure saying %q and naming `nomi fetch`:\n%s\n%s", why, err, want, out, stderr)
		}
		out, _, err = nomi(dir, "check", "--format", "json", ".")
		if err == nil || !strings.Contains(out, `go.mod","status":"failed"`) {
			t.Fatalf("nomi check --format json %s: %v, want go.mod failed:\n%s", why, err, out)
		}
	}
	passes("after nomi new")

	manifest := filepath.Join(dir, "nomi.toml")
	data, err := os.ReadFile(manifest)
	if err != nil {
		t.Fatal(err)
	}
	mustWrite(t, manifest, strings.Replace(string(data), "example.com/checked", "example.com/checked/v2", 1))
	fails("after the path changed", "not the file nomi writes for [module].path example.com/checked/v2")
	if out, stderr, err := nomi(dir, "fetch"); err != nil {
		t.Fatalf("nomi fetch: %v\n%s\n%s", err, out, stderr)
	}
	passes("after nomi fetch")

	if err := os.Remove(goMod); err != nil {
		t.Fatal(err)
	}
	fails("with no go.mod", "missing")

	// A go.mod that says more than its module line is nomi's while the
	// directory holds no Go code, and a Go module's once it does: check
	// leaves that one alone.
	mustWrite(t, goMod, "module example.com/checked/v2\n\ngo 1.27.0\n")
	fails("with a go line and no Go code", "not the file nomi writes for [module].path example.com/checked/v2")
	mustWrite(t, filepath.Join(dir, "cmd", "host", "main.go"), "package main\n\nfunc main() {}\n")
	passes("with a go.mod of Go code")
}

// A go.mod and go.sum beside a nomi.toml in a directory with no Go code are
// read by nothing, and the commands say so in one line, once, without
// deleting them: both files when nomi.toml has no [module].path, and go.sum
// beside the go.mod nomi rewrites for one with a path. A directory with Go
// code keeps both for the go command, and nothing is said.
func TestModules_SaysWhichGoFilesNothingReads(t *testing.T) {
	c := newModuleCLI(t)
	work := t.TempDir()
	oldGoMod := "module example.com/app\n\ngo 1.24\n\nrequire example.com/kit v1.0.0\n\nreplace example.com/kit => ../kit\n"
	goSum := "example.com/kit v1.0.0 h1:x=\n"
	notes := func(stderr string) []string {
		var out []string
		for _, line := range strings.Split(stderr, "\n") {
			if strings.HasPrefix(line, "note: ") {
				out = append(out, line)
			}
		}
		return out
	}
	says := func(dir, want string, args ...string) {
		t.Helper()
		out, stderr, err := c.run(dir, args...)
		if err != nil {
			t.Fatalf("nomi %s: %v\n%s\n%s", strings.Join(args, " "), err, out, stderr)
		}
		if got := notes(stderr); want == "" && len(got) != 0 || want != "" && (len(got) != 1 || got[0] != want) {
			t.Errorf("nomi %s noted %q, want %q", strings.Join(args, " "), got, want)
		}
	}

	app := filepath.Join(work, "app")
	mustWrite(t, filepath.Join(app, "nomi.toml"), "[module]\nname = \"app\"\nentry_points = [\"main\"]\n")
	mustWrite(t, filepath.Join(app, "main.nomi"), "fn main()\nend\n")
	mustWrite(t, filepath.Join(app, "go.mod"), oldGoMod)
	mustWrite(t, filepath.Join(app, "go.sum"), goSum)
	both := "note: go.mod and go.sum are not read: nomi.toml and nomi.lock hold this module's dependencies, and it has no Go code, so they can be deleted"
	says(app, both, "check", ".")
	says(app, both, "check", "main.nomi")
	says(app, both, "fetch")
	if got := mustRead(t, filepath.Join(app, "go.mod")); got != oldGoMod {
		t.Errorf("go.mod of a module with no [module].path was changed:\n%s", got)
	}
	if got := mustRead(t, filepath.Join(app, "go.sum")); got != goSum {
		t.Errorf("go.sum was changed:\n%s", got)
	}
	mustWrite(t, filepath.Join(app, "cmd", "host", "main.go"), "package main\n\nfunc main() {}\n")
	says(app, "", "check", ".")

	published := filepath.Join(work, "published")
	mustWrite(t, filepath.Join(published, "nomi.toml"), "[module]\nname = \"published\"\npath = \"example.com/published\"\nentry_points = [\"main\"]\n")
	mustWrite(t, filepath.Join(published, "main.nomi"), "fn main()\nend\n")
	mustWrite(t, filepath.Join(published, "go.mod"), oldGoMod)
	mustWrite(t, filepath.Join(published, "go.sum"), goSum)
	sum := "note: go.sum is not read: nomi.toml and nomi.lock hold this module's dependencies, and it has no Go code, so it can be deleted"
	says(published, sum, "fetch")
	if got, want := mustRead(t, filepath.Join(published, "go.mod")), "// Generated by nomi from nomi.toml's [module].path. Do not edit.\nmodule example.com/published\n"; got != want {
		t.Errorf("nomi fetch wrote go.mod\n%s\nwant\n%s", got, want)
	}
	if got := mustRead(t, filepath.Join(published, "go.sum")); got != goSum {
		t.Errorf("go.sum was changed:\n%s", got)
	}
	says(published, sum, "check", ".")
}
