package irbuild

import (
	"strings"
	"testing"
)

// An entry boot takes one Startup. The runtime builds a program's, and a
// group's `boot` line builds each of its cases' with `Startup.new`.

// A program whose boot leaves its Startup unread boots and publishes its app.
func TestIRBootStartup_ABootThatLeavesItsStartupUnreadRunsMain(t *testing.T) {
	verifyDeferProgram(t, `import std::io

struct App
  port: Int
end

fn boot(_startup: Startup) -> Result<App, String>
  Ok(App{port: 8080})
end

fn main()
  io.print("listening on :${App.port}")
end
`, "listening on :8080\n", "boot", "main")
}

// The entry file a group's `boot` line calls: a boot that prints the
// arguments and the variable it received.
const irBootStartupServer = `import std::io

pub struct App
  first: String
end

pub fn boot(startup: Startup) -> Result<App, String>
  io.print("boot ${Startup.args(startup)} ${Startup.env(startup)}")
  Ok(App{first: Iter.first(Startup.args(startup)) |> Option.with_default("none")})
end

fn main() end
`

// A group's `boot` line that writes `Startup.new()` boots with no arguments
// and no variables, and one that passes some boots with those.
func TestIRBootStartup_AGroupBootsWithTheStartupItsLineBuilds(t *testing.T) {
	run := irTestGroupVMFiles(t, `import
  server.{self, App}
end

group "empty"
  boot server.boot(Startup.new())

  test "reads none"
    assert App.first == "none"
  end
end

group "given"
  boot server.boot(Startup.new(env: {"A" => "b"}, args: ["given"]))

  test "reads the argument"
    assert App.first == "given"
  end
end
`, map[string]string{"server.nomi": irBootStartupServer}, 2)
	for _, c := range run.module.Tests() {
		if c.Group().Boot == nil || c.Group().Startup == nil {
			t.Errorf("%s names boot %v and startup %v; want both", c.Name(), c.Group().Boot, c.Group().Startup)
		}
	}
	for _, line := range []string{"boot [] {}\n", "boot [given] {\"A\" => \"b\"}\n", "2 passed"} {
		if !strings.Contains(run.vm.stdout, line) {
			t.Errorf("the VM report lacks %q:\n%s", line, run.vm.stdout)
		}
	}
}
