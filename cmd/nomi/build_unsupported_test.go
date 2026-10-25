package main

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// `nomi build` for a target that lacks a capability class the program
// reaches (files on js/wasm) refuses, names each call site and writes
// nothing; `--allow-unsupported <class>` builds anyway.

const filesProgram = `import std/io

fn save(text: String) -> Result<Unit, io.Error> {
    io.write_file("notes.txt", text)
}

fn main() -> Result<Unit, io.Error> {
    text = try io.read_file("notes.txt")
    try save(text + "!")
    io.print("saved")
    Ok(Unit)
}
`

func TestBuildCommand_JsWasmRefusesAProgramThatReachesFiles(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	env := buildEnv(t.TempDir())
	dir := t.TempDir()
	entry := filepath.Join(dir, "notes.nomi")
	mustWrite(t, entry, filesProgram)
	out := filepath.Join(t.TempDir(), "notes.wasm")
	got := runProcess(t, env, dir, "", nomiBin, "build", entry, "--target", "js/wasm", "-o", out)
	want := "nomi build --target js/wasm: this program reads or writes files, which a js/wasm module cannot do:\n" +
		"  notes.nomi:4:18: `io.write_file` (reached from fn main through save)\n" +
		"  notes.nomi:8:28: `io.read_file` (reached from fn main)\n" +
		"hint: build for your platform without --target, or pass --allow-unsupported files\n" +
		"      to build anyway; the calls then answer Err(.Unsupported{...})\n"
	if got.exit != 1 || got.stderr != want {
		t.Fatalf("nomi build --target js/wasm: exit %d, stderr:\n%s\nwant exit 1, stderr:\n%s", got.exit, got.stderr, want)
	}
	if _, err := os.Stat(out); !os.IsNotExist(err) {
		t.Fatalf("a refused build wrote %s (stat: %v)", out, err)
	}

	web := filepath.Join(t.TempDir(), "notes-web")
	got = runProcess(t, env, dir, "", nomiBin, "build", entry, "--web", "-o", web)
	if got.exit != 1 || !strings.HasPrefix(got.stderr, "nomi build --web: this program reads or writes files") ||
		!strings.Contains(got.stderr, "hint: pass --allow-unsupported files to build anyway") {
		t.Fatalf("nomi build --web: exit %d, stderr:\n%s", got.exit, got.stderr)
	}

	// wasip1 has files, so it builds.
	if got := runProcess(t, env, dir, "", nomiBin, "build", entry, "--target", "wasip1/wasm", "-o",
		filepath.Join(t.TempDir(), "notes.wasm")); got.exit != 0 {
		t.Fatalf("nomi build --target wasip1/wasm: exit %d\n%s", got.exit, got.transcript())
	}
}

func TestBuildCommand_AllowUnsupportedBuildsAnyway(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; builds a js/wasm runner; -short")
	}
	env := buildEnv(t.TempDir())
	dir := t.TempDir()
	entry := filepath.Join(dir, "notes.nomi")
	mustWrite(t, entry, filesProgram)
	out := filepath.Join(t.TempDir(), "notes.wasm")
	got := runProcess(t, env, dir, "", nomiBin, "build", entry, "--target", "js/wasm", "--allow-unsupported", "files", "-o", out)
	if got.exit != 0 || got.stderr != "" {
		t.Fatalf("nomi build --allow-unsupported files: exit %d\n%s", got.exit, got.transcript())
	}
	if _, err := os.Stat(out); err != nil {
		t.Fatalf("the build wrote no module: %v", err)
	}
	got = runProcess(t, env, dir, "", nomiBin, "build", entry, "--target", "js/wasm", "--allow-unsupported", "sockets")
	if got.exit != 1 || !strings.Contains(got.stderr, `--allow-unsupported takes a capability class (files); got "sockets"`) {
		t.Fatalf("an unknown class: exit %d\n%s", got.exit, got.transcript())
	}
}
