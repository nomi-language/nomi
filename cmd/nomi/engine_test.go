package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/rustengine"
	"github.com/nomi-language/nomi/internal/stdio"
	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/rt"
	"github.com/nomi-language/nomi/vmhost"
	"github.com/nomi-language/nomi/vmrunner"
)

// standInEnv, set in a child's environment, makes the test binary stand in
// for nomi-engine: it takes the same command line and runs what it is given
// on the Go VM. A test then needs no Rust, and holds what `nomi` hands the
// engine to what the program does in process.
const standInEnv = "NOMI_TEST_STAND_IN_FOR_THE_ENGINE"

func standInForTheEngine(args []string) int {
	status, err := 0, error(nil)
	switch {
	case len(args) >= 2 && args[0] == "run":
		var image []byte
		if image, err = os.ReadFile(args[1]); err == nil {
			return vmrunner.Run(image, os.Stdout, os.Stderr, os.Stdin, args[2:], true)
		}
	case len(args) == 2 && args[0] == "test":
		status, err = standInTests(args[1])
	default:
		err = fmt.Errorf("unexpected arguments %q", args)
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, "stand-in engine:", err)
		return 2
	}
	return status
}

// standInTests is `nomi-engine test dir`.
func standInTests(dir string) (int, error) {
	text, err := os.ReadFile(filepath.Join(dir, "manifest.json"))
	if err != nil {
		return 0, err
	}
	var manifest struct {
		Images []rustengine.Image `json:"images"`
		Limit  int64              `json:"case_limit_ms"`
	}
	if err := json.Unmarshal(text, &manifest); err != nil {
		return 0, err
	}
	rep := vmhost.NewTestReport(os.Stdout)
	for _, listed := range manifest.Images {
		data, err := os.ReadFile(filepath.Join(dir, listed.File))
		if err != nil {
			return 0, err
		}
		if listed.Failed {
			_, _ = os.Stdout.Write(data)
			rep.Add(0, 1)
			continue
		}
		im, err := ir.DecodeImage(data)
		if err != nil {
			return 0, err
		}
		entry := im.EntryModule()
		m := vm.NewProgram(entry, im.Modules, os.Stdout).WithFiles(stdio.OSAt(listed.Cwd))
		failures, outputs, _, rows := m.WithCaseLimit(time.Duration(manifest.Limit) * time.Millisecond).RunCases(entry.Tests())
		for i, c := range entry.Tests() {
			rep.Result(listed.Label+" :: "+c.Name(), failures[i], outputs[i], rt.CountCases(rows[i], failures[i]))
		}
	}
	if rep.Summary() {
		return 1, nil
	}
	return 0, nil
}

// engineEnv is the environment of a `nomi` that runs programs on the stand-in.
func engineEnv(t *testing.T) []string {
	return append(buildEnv(t.TempDir()), standInEnv+"=1", "NOMI_ENGINE=rust", "NOMI_ENGINE_BIN="+testBin)
}

const engineProgram = `import
  std::io
  std::process.Exit
end

struct App
  first: String
end

fn boot(startup: Startup) -> Result<App, Exit>
  Ok(App{first: Startup.args(startup) |> List.first() |> Option.with_default("none")})
end

fn main() -> Result<Unit, Exit>
  name = io.read_line()
  io.print("${App.first} ${name}")
  io.eprint("warning")
  Err(Exit{code: 7, message: "bye"})
end
`

func TestRustEngine_RunsWhatNomiRunRuns(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "main.nomi"), engineProgram)
	mustWrite(t, filepath.Join(dir, "wrong.nomi"), "fn main()\n  nothing()\nend\n")
	mustWrite(t, filepath.Join(dir, "library.nomi"), "pub fn f() -> Int\n  1\nend\n")
	for _, args := range [][]string{{"main.nomi", "one", "--two"}, {"main.nomi"}, {"wrong.nomi"}, {"library.nomi"}, {"missing.nomi"}} {
		args = append([]string{"run"}, args...)
		want := runProcess(t, buildEnv(t.TempDir()), dir, "Ada\n", nomiBin, args...)
		got := runProcess(t, engineEnv(t), dir, "Ada\n", nomiBin, args...)
		if got != want {
			t.Errorf("nomi %v on the engine:\n%+v\nwant\n%+v", args, got, want)
		}
	}
	got := runProcess(t, engineEnv(t), dir, "Ada\n", nomiBin, "main.nomi", "one")
	if want := (observedRun{"one Ok(Some(Ada))\n", "warning\nbye\n", 7}); got != want {
		t.Errorf("nomi main.nomi one on the engine: %+v, want %+v", got, want)
	}
}

func TestRustEngine_RunsWhatNomiTestRuns(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "nomi.toml"), "[package]\nname = \"p\"\n")
	mustWrite(t, filepath.Join(dir, "data.txt"), "held")
	mustWrite(t, filepath.Join(dir, "a_test.nomi"), `import std::io

test "adds"
  io.print("adding")
  assert 1 + 1 == 2
end

test "differs"
  text = "a"
  assert text == "b"
end
`)
	mustWrite(t, filepath.Join(dir, "sub", "b_test.nomi"), `import std::fs

test "reads under its package"
  assert try fs.read_text("data.txt") == "held"
end

test "has no other file"
  refute fs.read_text("missing.txt")
end
`)
	mustWrite(t, filepath.Join(dir, "none.nomi"), "pub fn f() -> Int\n  1\nend\n")
	mustWrite(t, filepath.Join(dir, "mixed", "a_test.nomi"), "test \"t\"\n  assert nothing()\nend\n")
	mustWrite(t, filepath.Join(dir, "mixed", "b_test.nomi"), "test \"t\"\n  assert True\nend\n")
	for _, tc := range []struct {
		path, summary string
	}{
		{".", "test result: FAILED. 4 passed, 2 failed\n"},
		{"sub", "test result: ok. 2 passed, 0 failed\n"},
		{"none.nomi", "test result: ok. 0 passed, 0 failed\n"},
		{"mixed", "test result: FAILED. 1 passed, 1 failed\n"},
		{"mixed/a_test.nomi", "test result: FAILED. 0 passed, 1 failed\n"},
	} {
		want := runProcess(t, buildEnv(t.TempDir()), dir, "", nomiBin, "test", tc.path)
		got := runProcess(t, engineEnv(t), dir, "", nomiBin, "test", tc.path)
		if got != want || !strings.HasSuffix(got.stdout, tc.summary) {
			t.Errorf("nomi test %s on the engine:\n%+v\nwant, ending %q,\n%+v", tc.path, got, tc.summary, want)
		}
	}
}

// nomi-vm stands in for the engine, since both read the trailer of an
// executable. The program reaches no optional family, so `nomi build` appends
// it to the lean nomi-vm by itself too, and the executables are one. The one
// that uses std::compiler goes to the binary beside the engine that has it.
func TestRustEngine_BuildsWhatNomiBuildBuilds(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; builds a runner; -short")
	}
	dir := filepath.Dir(writeEmbedProject(t))
	mustWrite(t, filepath.Join(dir, "wrong.nomi"), "fn main()\n  nothing()\nend\n")
	plain := buildEnv(t.TempDir())
	alone := t.TempDir()
	mustWrite(t, filepath.Join(alone, "compiles.nomi"), compilingProgram)
	engines := t.TempDir()
	vm := filepath.Join(engines, exe("lean-vm"))
	for out, variant := range map[string]string{vm: "--no-network", filepath.Join(engines, exe("nomi-engine-compiler")): "--compiler"} {
		if b := runProcess(t, plain, dir, "", nomiBin, "build-vm", variant, "-o", out); b.exit != 0 {
			t.Fatalf("nomi build-vm %s: %+v", variant, b)
		}
	}
	env := append(plain, "NOMI_ENGINE=rust", "NOMI_ENGINE_BIN="+vm)
	build := func(env []string, dir, source, out string) []byte {
		t.Helper()
		if b := runProcess(t, env, dir, "", nomiBin, "build", source, "-o", out); b.exit != 0 {
			t.Fatalf("nomi build %s -o %s: %+v", source, out, b)
		}
		data, err := os.ReadFile(filepath.Join(dir, out))
		if err != nil {
			t.Fatal(err)
		}
		return data
	}
	for _, of := range [][2]string{{dir, "main.nomi"}, {alone, "compiles.nomi"}} {
		if !bytes.Equal(build(env, of[0], of[1], exe("on")), build(plain, of[0], of[1], exe("off"))) {
			t.Errorf("with NOMI_ENGINE_BIN naming nomi-vm, `nomi build %s` does not write the executable it writes by itself", of[1])
		}
	}
	want := runProcess(t, plain, dir, "", nomiBin, "build", "wrong.nomi")
	if got := runProcess(t, env, dir, "", nomiBin, "build", "wrong.nomi"); got != want || got.exit != 1 {
		t.Errorf("nomi build wrong.nomi on the engine: %+v, want %+v", got, want)
	}
}

const compilingProgram = "import std::compiler\n\nfn main()\n  _ = compiler.check(\"\")\nend\n"

func TestRustEngine_RefusesInOneLine(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "main.nomi"), "fn main()\n  ()\nend\n")
	mustWrite(t, filepath.Join(dir, "compiles.nomi"), compilingProgram)
	env := engineEnv(t)
	for _, tc := range []struct {
		env  []string
		args []string
		want string
	}{
		{nil, []string{"run", "--watch", "main.nomi"}, "nomi run: the Rust engine does not support --watch; unset NOMI_ENGINE to use it"},
		{nil, []string{"run", "--port=1", "main.nomi"}, "nomi run: the Rust engine does not support --port; unset NOMI_ENGINE to use it"},
		{nil, []string{"run", "--profile", "main.nomi"}, "nomi run: the Rust engine does not support --profile; unset NOMI_ENGINE to use it"},
		{nil, []string{"test", "--watch"}, "nomi test: the Rust engine does not support --watch; unset NOMI_ENGINE to use it"},
		{nil, []string{"test", "main.nomi", "--line", "3"}, "nomi test: the Rust engine does not support --line; unset NOMI_ENGINE to use it"},
		{nil, []string{"test", "--run", "a"}, "nomi test: the Rust engine does not support --run; unset NOMI_ENGINE to use it"},
		{nil, []string{"test", "--reaching", "main.nomi:1"}, "nomi test: the Rust engine does not support --reaching; unset NOMI_ENGINE to use it"},
		{nil, []string{"test", "--format", "json"}, "nomi test: the Rust engine does not support --format json; unset NOMI_ENGINE to use it"},
		{nil, []string{"test", "--changed"}, "nomi test: the Rust engine does not support --changed; unset NOMI_ENGINE to use it"},
		{nil, []string{"build", "main.nomi", "--web"}, "nomi build: the Rust engine does not support --web; unset NOMI_ENGINE to use it"},
		{nil, []string{"build", "main.nomi", "--no-vm"}, "nomi build: the Rust engine does not support --no-vm; unset NOMI_ENGINE to use it"},
		{nil, []string{"build", "main.nomi", "--target", "wasip1/wasm"}, "nomi build: the Rust engine does not support --target wasip1/wasm; unset NOMI_ENGINE to use it"},
		{nil, []string{"build", "compiles.nomi"}, "nomi build: no " + exe("nomi-engine-compiler") + " in " + filepath.Dir(testBin) + ", which a program that uses std::compiler needs"},
		{nil, []string{"build-vm"}, "nomi build-vm: the Rust engine does not support a runner with no program; unset NOMI_ENGINE to use it"},
		{[]string{"NOMI_ENGINE=go"}, []string{"run", "main.nomi"}, "nomi run: NOMI_ENGINE=go names no engine; use NOMI_ENGINE=rust, or leave it unset"},
		{[]string{"NOMI_ENGINE_BIN=nomi-no-such-engine"}, []string{"run", "main.nomi"}, "nomi run: NOMI_ENGINE_BIN=nomi-no-such-engine: " + exec.ErrNotFound.Error()},
		{[]string{"NOMI_ENGINE_BIN=", "PATH="}, []string{"run", "main.nomi"}, "nomi run: NOMI_ENGINE=rust: no " + exe("nomi-engine") + " beside nomi or on PATH; NOMI_ENGINE_BIN can name it"},
	} {
		got := runProcess(t, append(env[:len(env):len(env)], tc.env...), dir, "", nomiBin, tc.args...)
		if want := (observedRun{"", tc.want + "\n", 1}); got != want {
			t.Errorf("%v nomi %v: %+v, want %+v", tc.env, tc.args, got, want)
		}
	}
}
