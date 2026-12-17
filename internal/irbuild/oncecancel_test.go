package irbuild

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/vm"
)

// A `once` RHS runs under the FORCER's cancellation, and a canceled force
// leaves the cell unforced. The failure modes each row guards: an RHS run
// with no concurrent state, which a `Task.cancel` or a time limit cannot
// reach, so the program waits out a five-minute sleep; and an RHS frame built
// without its task, which reports `cancellation reached a frame with no task
// to unwind`. The last row checks a field read straight off a `once` (`p.x`).
func TestOnceCancellation_RunsOnTheVM(t *testing.T) {
	for _, tc := range []struct {
		name, src, stdout, stderr string
		exit                      int
	}{
		{"task canceled while forcing", `import
  std::duration.Duration
  std::tasks.Task
  std::timer
end

once slow: Int = begin
  timer.sleep(Duration.minutes(5))
  1
end

fn main()
  outcome = concurrent scope
    t = Task.spawn(scope, fn -> slow)
    timer.sleep(Duration.milliseconds(20))
    Task.cancel(t)
    Task.outcome(t)
  end
  dbg outcome
  Unit
end
`, "dbg line 19: outcome = Canceled\n", "", 0},
		{"a time limit runs out while forcing", `import
  std::duration.Duration
  std::io
  std::tasks.Task
  std::timer
end

once slow: Int = begin
  timer.sleep(Duration.minutes(5))
  1
end

fn main()
  io.print("entered")
  r = Task.with_timeout(Duration.milliseconds(50), fn -> slow)
  dbg r
  Unit
end
`, "entered\ndbg line 16: r = Err(TimedOut)\n", "", 0},
		{"a later force re-runs the RHS", `import
  std::actors.Actor
  std::actors.Turn.Ready
  std::duration.Duration
  std::io
  std::supervisors.Supervisor
  std::tasks.Task
  std::timer
end

struct App
  started: Actor<Bool>
  gate: Actor<Bool>
end

fn boot() -> Result<App, String>
  flags = Supervisor.new(max_running: 2)
  Ok(App{started: Actor.new(flags, False), gate: Actor.new(flags, False)})
end

fn wait_for(flag: Actor<Bool>) -> Unit
  Iter.loop(Unit, fn _ ->
    if Actor.get(flag, fn open -> Ready(open)) == Ok(True) then break Unit
    timer.sleep(Duration.milliseconds(1))
  end
  )
end

once slow: Int = begin
  io.print("forcing")
  _ = Actor.update(App.started, fn _ -> Ready(True))
  wait_for(App.gate)
  1
end

fn main()
  outcome = concurrent scope
    t = Task.spawn(scope, fn -> slow)
    wait_for(App.started)
    Task.cancel(t)
    Task.outcome(t)
  end
  dbg outcome
  _ = Actor.update(App.gate, fn _ -> Ready(True))
  dbg slow
  dbg slow
  Unit
end
`, "forcing\ndbg line 43: outcome = Canceled\nforcing\ndbg line 45: slow = 1\ndbg line 46: slow = 1\n", "", 0},
		{"a field read off a once", `struct P
  x: Int
end

once p: P = P{x: 1}

fn main()
  dbg p.x
  Unit
end
`, "dbg line 8: p.x = 1\n", "", 0},
	} {
		t.Run(tc.name, func(t *testing.T) {
			path := filepath.Join(t.TempDir(), "main.nomi")
			if err := os.WriteFile(path, []byte(tc.src), 0600); err != nil {
				t.Fatal(err)
			}
			p, err := Analyze(path)
			if err != nil {
				t.Fatal(err)
			}
			res, _, err := GenerateIR(p)
			if err != nil {
				t.Fatal(err)
			}
			for _, row := range []struct {
				via string
				got observation
			}{{"vm command", vmReference(path)}} {
				g := row.got
				if g.exit != tc.exit || g.stdout != tc.stdout || !strings.Contains(g.stderr, tc.stderr) ||
					(tc.stderr == "" && g.stderr != "") {
					t.Errorf("%s: %s; want exit %d, stdout %q, stderr containing %q", row.via, g, tc.exit, tc.stdout, tc.stderr)
				}
			}

			var entry *ir.Module
			for _, mod := range res.IR {
				for _, f := range mod.Funcs() {
					if f.Name() == "main" {
						entry = mod
					}
				}
			}
			if entry == nil {
				t.Fatal("main was not retained, so the VM cannot run this program")
			}
			var out bytes.Buffer
			booted, err := vm.NewProgram(entry, res.IRModules(), &out).Boot()
			if err != nil {
				t.Fatal(err)
			}
			_, err = booted.Run("main")
			if out.String() != tc.stdout {
				t.Errorf("VM output %q; want %q", out.String(), tc.stdout)
			}
			if tc.exit != 0 && (err == nil || !strings.Contains(err.Error(), tc.stderr)) {
				t.Errorf("VM: %v; want %q", err, tc.stderr)
			}
			if tc.exit == 0 && err != nil {
				t.Errorf("VM: %v", err)
			}
		})
	}
}
