package main

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

func TestStartupCLIInputs(t *testing.T) {
	dir := t.TempDir()
	source := filepath.Join(dir, "main.nomi")
	mustWrite(t, source, `import
 std::io
end
struct Settings
  name: String
end
fn boot(startup: Startup) -> Result<Settings, String>
 io.print(Map.get(Startup.env(startup), "NOMI_STARTUP_CLI_TEST"))
 io.print(Startup.args(startup))
 Ok(Settings{name: "app"})
end
fn main()
  Unit
end
`)
	cmd := exec.Command(nomiBin, "run", source, "first", "--literal", "two words")
	cmd.Env = append(os.Environ(), "NOMI_STARTUP_CLI_TEST=configured")
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("run: %v\n%s", err, out)
	}
	want := "Some(configured)\n[first, --literal, two words]\n"
	if string(out) != want {
		t.Fatalf("startup inputs: got %q, want %q", out, want)
	}
}

// A boot's background work runs on the program's scope: a task boot starts on
// `Startup.scope` keeps running after boot has returned, and the program waits
// for it as it shuts down.
func TestStartupScopeRunsWorkPastBoot(t *testing.T) {
	source := filepath.Join(t.TempDir(), "main.nomi")
	mustWrite(t, source, `import
    std::duration.Duration
    std::io
    std::tasks.Task
    std::timer
end

struct App
    name:  String
    scope: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    name = Map.get(Startup.env(startup), "NOMI_STARTUP_NAME") |> Option.with_default("none")
    _ = Task.spawn(Startup.scope(startup), fn -> greet_later(Startup.args(startup)))
    Ok(App{name:, scope: Startup.scope(startup)})
end

fn main()
    io.print("main ${App.name}")
end

fn greet_later(names: List<String>) -> Unit
    timer.sleep(Duration.milliseconds(50))
    io.print("later ${String.join(names, ", ")}")
end
`)
	cmd := exec.Command(nomiBin, "run", source, "ada", "grace")
	cmd.Env = append(os.Environ(), "NOMI_STARTUP_NAME=app")
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("run: %v\n%s", err, out)
	}
	if want := "main app\nlater ada, grace\n"; string(out) != want {
		t.Fatalf("got %q, want %q", out, want)
	}
}

// `nomi effects` names std::startup for a boot that reads the environment or
// the arguments, and not for one that takes a Startup only to keep its scope.
func TestStartupEffectsAreNamedWhereTheyAreRead(t *testing.T) {
	const program = `import std::io

struct App
    text:  String
    scope: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{text: TEXT, scope: Startup.scope(startup)})
end

fn main()
    io.print(App.text)
end
`
	for name, c := range map[string]struct{ text, want string }{
		"scope": {`"app"`, "std::io"},
		"env":   {`Map.get(Startup.env(startup), "NAME") |> Option.with_default("app")`, "std::io, std::startup"},
		"args":  {`List.first(Startup.args(startup)) |> Option.with_default("app")`, "std::io, std::startup"},
	} {
		t.Run(name, func(t *testing.T) {
			dir := t.TempDir()
			mustWrite(t, filepath.Join(dir, "main.nomi"), strings.Replace(program, "TEXT", c.text, 1))
			got := runNomiIn(t, dir, "off", "effects", "main.nomi")
			if got.exit != 0 || !strings.Contains(got.stdout, "  effects            "+c.want+"\n") {
				t.Errorf("nomi effects:\n%s\nwant the effects %s", got, c.want)
			}
		})
	}
}
