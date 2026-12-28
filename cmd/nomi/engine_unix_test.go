//go:build unix

package main

import (
	"os/exec"
	"path/filepath"
	"syscall"
	"testing"
)

// Ctrl-C in a terminal sends SIGINT to every process of a command. The
// program has it once: a second would end it before its cleanup is over.
func TestRustEngine_CtrlCIsOneSignal(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "main.nomi"), `import
  std::duration.Duration
  std::io
  std::timer
end

struct App
  name: String
end

fn close()
  io.print("closing")
  timer.sleep(Duration.milliseconds(300))
  io.print("closed")
end

fn boot(_startup: Startup) -> Result<App, String>
  defer close()
  Ok(App{name: "app"})
end

fn main()
  io.print("ready")
  timer.sleep(Duration.seconds(60))
end
`)
	cmd := exec.Command(nomiBin, "run", filepath.Join(dir, "main.nomi"))
	cmd.Env = engineEnv(t)
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	cmd, next, stderr := watched(t, cmd)
	next("ready")
	if err := syscall.Kill(-cmd.Process.Pid, syscall.SIGINT); err != nil {
		t.Fatal(err)
	}
	next("closing")
	next("closed")
	exited(t, cmd, 128+int(syscall.SIGINT), stderr)
}
