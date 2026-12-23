package main

import (
	"path/filepath"
	"regexp"
	"testing"
	"time"
)

// deadlockProgram's spawned task calls an actor whose value never suits
// the call, and the actor waits for its next message.
const deadlockProgram = `import
  std::actors.Actor
  std::actors.Change
  std::actors.Turn.{self, Wait}
  std::io
  std::tasks.Task
end

fn main()
  got =
    concurrent scope
      silent = Actor.new(scope, Unit)
      t = Task.spawn(scope, fn -> Actor.wait(silent, fn _ -> Wait as Turn<Change<Int, Unit>>))
      Task.await(t)
    end
  io.print("${got}")
end
`

// stdLine is a line of std's source a report names, which moves as std is
// edited, with the directory std was read from.
var stdLine = regexp.MustCompile(`[^ ]*std[/\\]concurrency\.nomi:\d+`)

// A built program whose every task waits on another stops with exit
// status 1 and the report on stderr, as `nomi run` does, instead of
// hanging. A run that hung would be killed at the limit and fail.
func TestBuildCommand_ADeadlockedProgramReportsAndExitsOne(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; builds a runner; -short")
	}
	dir := t.TempDir()
	if resolved, err := filepath.EvalSymlinks(dir); err == nil {
		dir = resolved
	}
	env := buildEnv(t.TempDir())
	entry := filepath.Join(dir, "deadlock.nomi")
	mustWrite(t, entry, deadlockProgram)
	bin := exe(filepath.Join(t.TempDir(), "app"))
	if b := runProcess(t, env, dir, "", nomiBin, "build", entry, "-o", bin); b.exit != 0 {
		t.Fatalf("nomi build: exit %d\n%s", b.exit, b.transcript())
	}
	got := runFor(t, 2*time.Minute, env, dir, "", bin)
	got.stderr = stdLine.ReplaceAllString(got.stderr, "std/concurrency.nomi:N")
	want := "line 14: every task is waiting, so none can run again:\n" +
		"  main waits for a task to end at deadlock.nomi:14\n" +
		"  the task spawned at std/concurrency.nomi:N waits for a message to its actor\n" +
		"  the task spawned at deadlock.nomi:13 waits for an actor to answer a call\n"
	if got.exit != 1 || got.stdout != "" || got.stderr != want {
		t.Errorf("the built program exited %d\n--- stdout ---\n%s\n--- stderr ---\n%s\nwant exit 1 and stderr\n%s",
			got.exit, got.stdout, got.stderr, want)
	}
}

const deadlockFixture = `import
  std::actors.Actor
  std::actors.Change
  std::actors.Turn.{self, Wait}
end

test "waits on itself"
  got =
    concurrent scope
      silent = Actor.new(scope, Unit)
      Actor.wait(silent, fn _ -> Wait as Turn<Change<Int, Unit>>)
    end
  assert got == Ok(1)
end

test "passes"
  assert 1 == 1
end
`

// A deadlocked case fails at once with the report, not at its time limit,
// and the next case runs.
func TestTestCommand_ADeadlockedCaseFailsAtOnce(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	dir := t.TempDir()
	if resolved, err := filepath.EvalSymlinks(dir); err == nil {
		dir = resolved
	}
	mustWrite(t, filepath.Join(dir, "deadlock_test.nomi"), deadlockFixture)
	got := runFor(t, 2*time.Minute, buildEnv(t.TempDir()), dir, "", nomiBin, "test", "deadlock_test.nomi", "--timeout", "1h")
	got.stdout = stdLine.ReplaceAllString(got.stdout, "std/concurrency.nomi:N")
	want := "FAIL deadlock_test.nomi :: waits on itself\n" +
		"  line 11: every task is waiting, so none can run again:\n" +
		"    the test waits for an actor to answer a call\n" +
		"    the task spawned at std/concurrency.nomi:N waits for a message to its actor\n" +
		"ok deadlock_test.nomi :: passes\n" +
		"test result: FAILED. 1 passed, 1 failed\n"
	if got.exit != 1 || got.stdout != want {
		t.Errorf("nomi test exited %d\n--- stdout ---\n%s\n--- stderr ---\n%s\nwant exit 1 and\n%s",
			got.exit, got.stdout, got.stderr, want)
	}
}
