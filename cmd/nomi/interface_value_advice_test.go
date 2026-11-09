package main

import (
	"path/filepath"
	"strings"
	"testing"
)

const adviceProgram = `import std::io

interface Named {
    fn name(value: self) -> String
}

struct Box {
    n: Int
}

impl Named for Box {
    fn name(value: Box) -> String {
        "box ${value.n}"
    }
}

fn label<T>(value: T) -> String where T: Named {
    "a ${T.name(value)}"
}

fn main() {
    io.print(label(Box{n: 1}))
}
`

// `nomi check` reports a type parameter that can be an interface value as
// a warning with its help, and passes the file; `--format json` writes it
// with its code and fix. `nomi run` says nothing of it, and the program is
// not kept, so a check after a run reports it again.
func TestInterfaceValueAdvice_CheckWarnsRunDoesNot(t *testing.T) {
	dir := t.TempDir()
	cache := t.TempDir()
	entry := filepath.Join(dir, "main.nomi")
	mustWrite(t, entry, adviceProgram)
	const warning = "warning: `T` is used only as the type of `value`, under one bound: write `value: Named`"
	const help = "= help: a parameter of type Named takes a value of any implementor, as `T` does; keep `T` when the caller's type matters past the call"

	run := runNomiIn(t, dir, cache, "run", entry)
	if run.exit != 0 || run.stdout != "a box 1\n" || run.stderr != "" {
		t.Fatalf("nomi run: exit %d\nstdout:\n%s\nstderr:\n%s", run.exit, run.stdout, run.stderr)
	}
	if run.kept() {
		t.Fatalf("a program with advice was kept: %v", run.report)
	}

	check := runNomiIn(t, dir, cache, "check", entry)
	if check.exit != 0 || !strings.Contains(check.stderr, warning) || !strings.Contains(check.stderr, "main.nomi:17:10") || !strings.Contains(check.stderr, help) {
		t.Fatalf("nomi check: exit %d\nstdout:\n%s\nstderr:\n%s", check.exit, check.stdout, check.stderr)
	}

	jsonCheck := runNomiIn(t, dir, cache, "check", "--format", "json", entry)
	if jsonCheck.exit != 0 || !strings.Contains(jsonCheck.stdout, `"severity":"warning","code":"interface-value-parameter"`) ||
		!strings.Contains(jsonCheck.stdout, "Write `value: Named`") || !strings.Contains(jsonCheck.stdout, `"status":"ok"`) {
		t.Fatalf("nomi check --format json: exit %d\nstdout:\n%s\nstderr:\n%s", jsonCheck.exit, jsonCheck.stdout, jsonCheck.stderr)
	}
}
