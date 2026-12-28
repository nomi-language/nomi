package main

import (
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"testing"

	"github.com/nomi-language/nomi/vmrunner"
)

// standInEnv, set in a child's environment, makes the test binary stand in
// for nomi-engine: it takes the same command line and runs what it is given
// on the Go VM. A test then needs no Rust, and holds what `nomi` hands the
// engine to what the program does in process.
const standInEnv = "NOMI_TEST_STAND_IN_FOR_THE_ENGINE"

func standInForTheEngine(args []string) int {
	if len(args) < 2 || args[0] != "run" {
		fmt.Fprintln(os.Stderr, "stand-in engine: unexpected arguments", args)
		return 2
	}
	image, err := os.ReadFile(args[1])
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		return 2
	}
	return vmrunner.Run(image, os.Stdout, os.Stderr, os.Stdin, args[2:], true)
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

func TestRustEngine_RefusesInOneLine(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "main.nomi"), "fn main()\n  ()\nend\n")
	env := engineEnv(t)
	for _, tc := range []struct {
		env  []string
		args []string
		want string
	}{
		{nil, []string{"run", "--watch", "main.nomi"}, "nomi run: the Rust engine does not support --watch; unset NOMI_ENGINE to use it"},
		{nil, []string{"run", "--port=1", "main.nomi"}, "nomi run: the Rust engine does not support --port; unset NOMI_ENGINE to use it"},
		{nil, []string{"run", "--profile", "main.nomi"}, "nomi run: the Rust engine does not support --profile; unset NOMI_ENGINE to use it"},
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
