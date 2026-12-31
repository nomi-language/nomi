// Package wasmsmoke checks that the front end and VM still work when built
// for the browser.
//
// It builds cmd/nomi-wasm in a temp directory and runs a program through it
// under Node, and is skipped when Node is absent. The tour runs another
// module, rust/nomi-web, which vmhost's TestTourWasm tests hold.
package wasmsmoke

import (
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/nodeenv"
)

// harness drives nomiRun the way the playground's worker does. Node needs
// a crypto polyfill that browsers provide natively; wasm_exec.js aborts
// at load without it.
const harness = `
import fs from 'node:fs';
import { webcrypto } from 'node:crypto';
if (!globalThis.crypto) globalThis.crypto = webcrypto;
await import('./wasm_exec.js');
const go = new globalThis.Go();
const { instance } = await WebAssembly.instantiate(
  fs.readFileSync(new URL('./nomi.wasm', import.meta.url)), go.importObject);
go.run(instance);
const res = globalThis.nomiRun(fs.readFileSync(process.argv[2], 'utf8'));
if (res.error) { console.error('ERROR: ' + res.error); process.exit(1); }
process.stdout.write(res.output || '');
process.exit(0);
`

// program exercises the pieces most likely to break under GOOS=js:
// goroutines, timers, cancellation, and the shutdown drain.
// Go's wasm target drives timers off the JS event loop, so a blocking
// sleep inside a synchronous nomiRun call is exactly the shape that
// could deadlock.
const program = `
import
  std::tasks.Task
  std::duration.Duration
  std::timer
end

struct Config
  work: ConcurrentScope
end

fn boot(startup: Startup) -> Result<Config, String>
  Ok(Config{
      work: Startup.scope(startup),
    })
end

fn slow() -> Int
  timer.sleep(Duration.seconds(30))
  1
end

fn quick(n: Int) -> Int
  timer.sleep(Duration.milliseconds(10))
  n * 2
end

fn main()
  total = concurrent scope
    a = Task.spawn(scope, fn -> quick(10))
    b = Task.spawn(scope, fn -> quick(20))
    doomed = Task.spawn(scope, fn -> slow())
    Task.cancel(doomed)
    _ = Task.outcome(doomed)
    Task.await(a) + Task.await(b)
  end
  _ = Task.spawn(Config.work, fn -> timer.sleep(Duration.milliseconds(10)))
  ConcurrentScope.flush(Config.work)
  dbg total
end
`

func TestWasmBuildRunsAConcurrentProgram(t *testing.T) {
	node, err := exec.LookPath("node")
	if err != nil {
		t.Skip("node not installed; skipping wasm smoke test")
	}
	dir := t.TempDir()

	build := exec.Command("go", "build", "-trimpath", "-buildvcs=false", "-o", filepath.Join(dir, "nomi.wasm"), "./cmd/nomi-wasm")
	build.Dir = "../.."
	build.Env = append(os.Environ(), "GOOS=js", "GOARCH=wasm")
	if out, err := build.CombinedOutput(); err != nil {
		t.Fatalf("building nomi.wasm: %v\n%s", err, out)
	}

	glue := filepath.Join(runtime.GOROOT(), "lib", "wasm", "wasm_exec.js")
	if _, err := os.Stat(glue); err != nil {
		glue = filepath.Join(runtime.GOROOT(), "misc", "wasm", "wasm_exec.js")
	}
	data, err := os.ReadFile(glue)
	if err != nil {
		t.Skipf("no wasm_exec.js in GOROOT (%v); skipping", err)
	}
	write := func(name, content string) string {
		p := filepath.Join(dir, name)
		if err := os.WriteFile(p, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
		return p
	}
	write("wasm_exec.js", string(data))
	runner := write("run.mjs", harness)
	src := write("main.nomi", program)

	cmd := exec.Command(node, runner, src)
	cmd.Dir = dir
	cmd.Env = nodeenv.Minimal(os.Environ())
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("running the program under wasm failed: %v\n%s", err, out)
	}
	got := strings.TrimSpace(string(out))
	if !strings.Contains(got, "total = 60") {
		t.Errorf("wasm run produced %q, want it to contain %q", got, "total = 60")
	}
}
