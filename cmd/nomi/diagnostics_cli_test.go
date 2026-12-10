package main

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// Front-end diagnostics print each error with its source line and its span
// underlined, then its hints and related locations, with the path relative to
// the working directory. They name the file each error is in: an error in an
// imported file names that file. `nomi check --format short` and
// NOMI_DIAGNOSTICS=short print the one-line `path:line:col: message` form.
func TestDiagnostics_NameTheirFile(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	env := append(os.Environ(), "NOMI_RUNNER_CACHE_ROOT="+t.TempDir(), "NOMI_COLOR=never", "NOMI_DIAGNOSTICS=")
	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "main.nomi"),
		"import std::io\nimport other\n\nfn main()\n  x: Int = \"s\"\n  io.print(other.f())\nend\n")
	mustWrite(t, filepath.Join(dir, "other.nomi"), "pub fn f() -> String\n  1\nend\n")

	want := `error: binding 'x' is never read
 --> main.nomi:5:3
  |
5 |   x: Int = "s"
  |   ^
  = help: prefix it with '_' if the value is intentionally ignored

error: type mismatch: expected Int, got String
 --> main.nomi:5:12
  |
5 |   x: Int = "s"
  |            ^^^

error: return type mismatch: expected String, got Int
 --> other.nomi:2:3
  |
2 |   1
  |   ^
  = note: the return type is declared here: other.nomi:1:15
`
	for _, cmd := range []string{"run", "check", "build"} {
		o := runProcess(t, env, dir, "", nomiBin, cmd, "main.nomi")
		if o.exit != 1 || o.stdout != "" || o.stderr != want {
			t.Errorf("nomi %s: exit %d\nstdout:\n%s\nstderr:\n%s\nwant stderr:\n%s", cmd, o.exit, o.stdout, o.stderr, want)
		}
	}

	wantShort := "main.nomi:5:3: binding 'x' is never read\n" +
		"main.nomi:5:3: help: prefix it with '_' if the value is intentionally ignored\n" +
		"main.nomi:5:12: type mismatch: expected Int, got String\n" +
		"other.nomi:2:3: return type mismatch: expected String, got Int\n" +
		"other.nomi:1:15: note: the return type is declared here\n"
	for _, args := range [][]string{{"check", "--format", "short", "main.nomi"}, {"check", "--format=short", "main.nomi"}} {
		o := runProcess(t, env, dir, "", nomiBin, args...)
		if o.exit != 1 || o.stderr != wantShort {
			t.Errorf("nomi %v: exit %d\nstderr:\n%s\nwant stderr:\n%s", args, o.exit, o.stderr, wantShort)
		}
	}
	shortEnv := append(append([]string(nil), env...), "NOMI_DIAGNOSTICS=short")
	if o := runProcess(t, shortEnv, dir, "", nomiBin, "run", "main.nomi"); o.exit != 1 || o.stderr != wantShort {
		t.Errorf("NOMI_DIAGNOSTICS=short nomi run: exit %d\nstderr:\n%s\nwant stderr:\n%s", o.exit, o.stderr, wantShort)
	}
	if o := runProcess(t, env, dir, "", nomiBin, "check", "--format", "long", "main.nomi"); o.exit != 1 || !strings.Contains(o.stderr, `unknown format "long"`) {
		t.Errorf("nomi check --format long: exit %d\nstderr:\n%s", o.exit, o.stderr)
	}

	// On a terminal, or with NOMI_COLOR=always, the labels, gutter and
	// underline are colored.
	colorEnv := append(append([]string(nil), env...), "NOMI_COLOR=always")
	o := runProcess(t, colorEnv, dir, "", nomiBin, "check", "main.nomi")
	for _, frag := range []string{"\x1b[1m\x1b[31merror:\x1b[0m", "\x1b[36m-->\x1b[0m main.nomi:5:12", "\x1b[1m\x1b[31m^^^\x1b[0m"} {
		if !strings.Contains(o.stderr, frag) {
			t.Errorf("NOMI_COLOR=always nomi check lacks %q:\n%q", frag, o.stderr)
		}
	}

	// `nomi test` names the file that failed to load, then its diagnostics.
	mustWrite(t, filepath.Join(dir, "main_test.nomi"), "import other\n\ntest \"f\"\n  assert other.f() == \"x\"\nend\n")
	o = runProcess(t, env, dir, "", nomiBin, "test", "main_test.nomi")
	wantTest := "FAIL main_test.nomi\n" + `error: return type mismatch: expected String, got Int
 --> other.nomi:2:3
  |
2 |   1
  |   ^
  = note: the return type is declared here: other.nomi:1:15
` + "test result: FAILED. 0 passed, 1 failed\n"
	if o.exit != 1 || o.stdout != wantTest {
		t.Errorf("nomi test: exit %d\nstdout:\n%s\nwant:\n%s\nstderr:\n%s", o.exit, o.stdout, wantTest, o.stderr)
	}
}

func TestDiagnostics_ImportedFileBuildErrors(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	// The short form, which names each file on each line.
	env := append(os.Environ(), "NOMI_RUNNER_CACHE_ROOT="+t.TempDir(), "NOMI_DIAGNOSTICS=short")
	const manifest = "[package]\nname = \"app\"\nentry_points = [\"main\"]\n"
	const main = "import std::io\nimport helper\n\nfn main()\n  io.print(helper.greet())\nend\n"
	const test = "import helper\n\ntest \"greet\"\n  assert helper.greet() == \"hi\"\nend\n"
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  string
	}{
		{
			name: "unused import",
			files: map[string]string{
				"helper.nomi": "import std::regex\n\npub fn greet() -> String\n  \"hi\"\nend\n",
			},
			want: "helper.nomi:1:13: imported module 'regex' is unused — remove the import\n",
		},
		{
			name: "struct and enum of one name",
			files: map[string]string{
				"helper.nomi": "struct A\n  x: Int\nend\n\nenum A\n  One\nend\n\npub fn greet() -> String\n  \"hi\"\nend\n",
			},
			want: "helper.nomi:5:6: 'A' is already defined in this scope as a type\n" +
				"helper.nomi:5:6: help: pick a different name\n" +
				"helper.nomi:1:8: note: 'A' is first defined here\n",
		},
		{
			name: "a file two files import",
			files: map[string]string{
				"helper.nomi": "import left\nimport right\n\npub fn greet() -> String\n  \"${left.f()}${right.f()}\"\nend\n",
				"left.nomi":   "import shared\n\npub fn f() -> String\n  shared.s()\nend\n",
				"right.nomi":  "import shared\n\npub fn f() -> String\n  shared.s()\nend\n",
				"shared.nomi": "import std::regex\n\npub fn s() -> String\n  \"h\"\nend\n",
			},
			want: "shared.nomi:1:13: imported module 'regex' is unused — remove the import\n",
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			mustWrite(t, filepath.Join(dir, "nomi.toml"), manifest)
			mustWrite(t, filepath.Join(dir, "main.nomi"), main)
			for name, src := range tc.files {
				mustWrite(t, filepath.Join(dir, name), src)
			}
			for _, cmd := range []string{"run", "check"} {
				o := runProcess(t, env, dir, "", nomiBin, cmd, "main.nomi")
				if o.exit != 1 || o.stdout != "" || o.stderr != tc.want {
					t.Errorf("nomi %s: exit %d\nstdout:\n%s\nstderr:\n%s\nwant stderr:\n%s", cmd, o.exit, o.stdout, o.stderr, tc.want)
				}
			}
			mustWrite(t, filepath.Join(dir, "main_test.nomi"), test)
			o := runProcess(t, env, dir, "", nomiBin, "test", "main_test.nomi")
			wantTest := "FAIL main_test.nomi\n" + tc.want + "test result: FAILED. 0 passed, 1 failed\n"
			if o.exit != 1 || o.stdout != wantTest {
				t.Errorf("nomi test: exit %d\nstdout:\n%s\nwant:\n%s\nstderr:\n%s", o.exit, o.stdout, wantTest, o.stderr)
			}
		})
	}
}

// An import of a file that does not exist is a front-end error at the import
// line, in the entry, in an imported file and in a test file. `nomi check`
// once passed it and `nomi run` stopped at a BLOCKED line from the lowering.
func TestDiagnostics_MissingImportIsAnErrorAtTheImport(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	env := append(os.Environ(), "NOMI_RUNNER_CACHE_ROOT="+t.TempDir(), "NOMI_COLOR=never", "NOMI_DIAGNOSTICS=")
	const lib = `error: no module ` + "`lib`" + `: no file lib.nomi in this file's directory
 --> main.nomi:1:8
  |
1 | import lib
  |        ^^^
`
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  string
	}{
		{
			name:  "entry",
			files: map[string]string{"main.nomi": "import lib\n\nfn main()\n  lib.greet()\nend\n"},
			want:  lib,
		},
		{
			name: "project, imported file, misspelled",
			files: map[string]string{
				"nomi.toml":          "[package]\nname = \"app\"\nentry_points = [\"main\"]\n",
				"main.nomi":          "import std::io\nimport shared::helper\n\nfn main()\n  io.print(helper.greet())\nend\n",
				"shared/helper.nomi": "import app::utlis\n\npub fn greet() -> String\n  utlis.name()\nend\n",
				"utils.nomi":         "pub fn name() -> String\n  \"hi\"\nend\n",
			},
			want: `error: no module ` + "`app::utlis`" + `: no file utlis.nomi in ../
 --> shared/helper.nomi:1:8
  |
1 | import app::utlis
  |        ^^^^^^^^^^
  = help: did you mean 'app::utils'?
`,
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			for name, src := range tc.files {
				if err := os.MkdirAll(filepath.Dir(filepath.Join(dir, name)), 0o755); err != nil {
					t.Fatal(err)
				}
				mustWrite(t, filepath.Join(dir, name), src)
			}
			for _, cmd := range []string{"run", "check"} {
				o := runProcess(t, env, dir, "", nomiBin, cmd, "main.nomi")
				if o.exit != 1 || o.stdout != "" || o.stderr != tc.want || strings.Contains(o.stderr, "BLOCKED") {
					t.Errorf("nomi %s: exit %d\nstdout:\n%s\nstderr:\n%s\nwant stderr:\n%s", cmd, o.exit, o.stdout, o.stderr, tc.want)
				}
			}
		})
	}

	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "main_test.nomi"), "import lib\n\ntest \"greet\"\n  assert lib.greet() == 1\nend\n")
	o := runProcess(t, env, dir, "", nomiBin, "test", "main_test.nomi")
	want := "FAIL main_test.nomi\n" + strings.ReplaceAll(lib, "main.nomi", "main_test.nomi") + "test result: FAILED. 0 passed, 1 failed\n"
	if o.exit != 1 || o.stdout != want {
		t.Errorf("nomi test: exit %d\nstdout:\n%s\nwant:\n%s\nstderr:\n%s", o.exit, o.stdout, want, o.stderr)
	}
}

// Braces right after a `/` in an import are a syntax error at the `{`, whose
// hint is the import block to write, indented under its first line.
func TestDiagnostics_GroupedImportPath(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	env := append(os.Environ(), "NOMI_RUNNER_CACHE_ROOT="+t.TempDir(), "NOMI_COLOR=never", "NOMI_DIAGNOSTICS=")
	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "main.nomi"), "import std::{io, regex.Regex}\n\nfn main()\n  io.print(\"x\")\nend\n")
	want := "error: braces select names from one file, as in `std::regex.{Regex, Match}`\n" +
		" --> main.nomi:1:13\n" +
		"  |\n" +
		"1 | import std::{io, regex.Regex}\n" +
		"  |             ^\n" +
		"  = help: to import several files, list each in an import block:\n" +
		"          import\n" +
		"              std::io\n" +
		"              std::regex.Regex\n" +
		"          end\n"
	for _, cmd := range []string{"run", "check"} {
		o := runProcess(t, env, dir, "", nomiBin, cmd, "main.nomi")
		if o.exit != 1 || o.stdout != "" || o.stderr != want {
			t.Errorf("nomi %s: exit %d\nstdout:\n%s\nstderr:\n%s\nwant stderr:\n%s", cmd, o.exit, o.stdout, o.stderr, want)
		}
	}

	// The short form keeps one line per diagnostic and per hint: the
	// block collapses inline.
	wantShort := "main.nomi:1:13: braces select names from one file, as in `std::regex.{Regex, Match}`\n" +
		"main.nomi:1:13: help: to import several files, list each in an import block: import; std::io; std::regex.Regex; end\n"
	shortEnv := append(append([]string(nil), env...), "NOMI_DIAGNOSTICS=short")
	for _, run := range []struct {
		env  []string
		args []string
	}{
		{env, []string{"check", "--format", "short", "main.nomi"}},
		{shortEnv, []string{"run", "main.nomi"}},
		{env, []string{"fmt", "main.nomi"}},
	} {
		o := runProcess(t, run.env, dir, "", nomiBin, run.args...)
		if o.exit != 1 || o.stderr != wantShort {
			t.Errorf("nomi %v: exit %d\nstderr:\n%s\nwant stderr:\n%s", run.args, o.exit, o.stderr, wantShort)
		}
	}
}

// A path a command cannot use is reported as the path the user typed, not as
// the Go error of the call that failed on it.
func TestCommands_ReportAnUnusablePathPlainly(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	env := append(os.Environ(), "NOMI_RUNNER_CACHE_ROOT="+t.TempDir())
	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "notes.txt"), "hello\n")
	mustWrite(t, filepath.Join(dir, "bad.nomi"), "fn f( {\n")
	if err := os.Mkdir(filepath.Join(dir, "empty"), 0o755); err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		args []string
		exit int
		out  string
	}{
		{[]string{"run", "missing.nomi"}, 1, "nomi run: missing.nomi: no such file or directory\n"},
		{[]string{"run", "empty"}, 1, "nomi run: empty is not a package (it has no nomi.toml), so it has no entry point to run\n" + runUsage + "\n"},
		{[]string{"run", "notes.txt"}, 1, "nomi run: notes.txt is not a .nomi file and does not start with a #! line\n"},
		{[]string{"build", "missing.nomi"}, 1, "nomi build: missing.nomi: no such file or directory\n"},
		{[]string{"check", "missing.nomi"}, 1, "nomi check: missing.nomi: no such file or directory\n"},
		{[]string{"test", "missing"}, 1, "nomi test: missing: no such file or directory\n"},
		{[]string{"test", "empty"}, 0, "no test files found in empty\n"},
		{[]string{"fmt", "missing.nomi"}, 1, "nomi fmt: missing.nomi: no such file or directory\n"},
		// A file fmt cannot parse is reported once, as a diagnostic.
		{[]string{"fmt", "bad.nomi"}, 1, "bad.nomi:1:1: expected '}' in struct pattern\n"},
	} {
		o := runProcess(t, env, dir, "", nomiBin, tc.args...)
		if got := o.stdout + o.stderr; o.exit != tc.exit || got != tc.out {
			t.Errorf("nomi %v: exit %d, output:\n%s\nwant exit %d, output:\n%s", tc.args, o.exit, got, tc.exit, tc.out)
		}
	}
}

// A syntax error in an imported file is reported against that file. A loader
// that recovers past it silently leaves the program to fail later with a
// confusing BLOCKED line or a check that passes.
func TestDiagnostics_ASyntaxErrorInAnImportedFileNamesIt(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	env := append(os.Environ(), "NOMI_RUNNER_CACHE_ROOT="+t.TempDir(), "NOMI_DIAGNOSTICS=short")
	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "main.nomi"),
		"import std::io\nimport other\n\nfn main()\n  io.print(other.f())\nend\n")
	mustWrite(t, filepath.Join(dir, "other.nomi"), "pub fn f() -> String ->\n  \"x\"\n")

	want := "other.nomi:1:22: unexpected `->`: a function's body starts on the line after its header and ends at `end`\n"
	for _, cmd := range []string{"run", "check"} {
		o := runProcess(t, env, dir, "", nomiBin, cmd, "main.nomi")
		if o.exit != 1 || o.stderr != want {
			t.Errorf("nomi %s: exit %d\nstdout:\n%s\nstderr:\n%s\nwant stderr:\n%s", cmd, o.exit, o.stdout, o.stderr, want)
		}
	}
}

// The program's own errors (orphan and duplicate impls, duplicate type-owned
// functions, an `impl` of a type, one of another file's type) are
// found while the entry is checked, and each is printed at the file its
// position is in, with that file's source line: here child.nomi and
// other.nomi, imported by main.nomi. They were printed with main.nomi's path at child.nomi's line.
func TestDiagnostics_ProgramErrorsNameTheirFile(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	env := append(os.Environ(), "NOMI_RUNNER_CACHE_ROOT="+t.TempDir(), "NOMI_COLOR=never", "NOMI_DIAGNOSTICS=")
	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "nomi.toml"), "[package]\nname = \"shop\"\n")
	mustWrite(t, filepath.Join(dir, "main.nomi"), `import
    std::io
    child.Box
    other.Thing
end

fn main()
    io.inspect(Box{n: 1})
    io.inspect(Thing{n: 1})
end

test "boxes"
    assert Box{n: 1} == Box{n: 1}
end
`)
	mustWrite(t, filepath.Join(dir, "child.nomi"), `import other.Thing

pub struct Box
    n: Int

    pub fn a(b: Box) -> Int
        b.n
    end

    pub fn a(b: Box) -> Int
        b.n
    end
end

impl Display for Bool
    fn to_string(_b: Bool) -> String
        "b"
    end
end

impl Box
    pub fn c(b: Box) -> Int
        b.n
    end
end

impl Thing
    pub fn zz(t: Thing) -> Int
        t.n
    end
end

pub interface Shout
    fn shout(v: self) -> String
end

impl Shout for Box
    fn shout(_v: Box) -> String
        "a"
    end
end
`)
	mustWrite(t, filepath.Join(dir, "other.nomi"), `import child.{Box, Shout}

pub struct Thing
    n: Int
end

impl Shout for Box
    fn shout(_v: Box) -> String
        "b"
    end
end
`)
	wantShort := "child.nomi:15:1: duplicate impl: `Display` is implemented for `bool.Bool` by modules child, std/bool; a type implements an interface once at each set of type arguments\n" +
		"other.nomi:7:1: duplicate impl: `Shout` is implemented for `child.Box` by modules child, other; a type implements an interface once at each set of type arguments\n" +
		"child.nomi:37:1: note: the other impl is here\n" +
		"child.nomi:6:12: duplicate type-owned function: `Box.a` is defined 2 times — a type may define each function at most once\n" +
		"child.nomi:16:8: orphan impl: `Display` (declared in package \"std\") for `Bool` (declared in package \"std\") cannot be implemented in package \"shop\" (function `to_string`): the interface, the implementing type, or a type heading a type argument the interface's functions take must be declared in the implementing package\n" +
		"child.nomi:27:1: orphan impl: `impl Thing` in file \"child\" names `Thing`, which another file declares — `impl Name` gives an interface its own functions in the file that declares it, and a type's functions are written in its declaration\n" +
		"child.nomi:21:1: `Box` is a type, and `impl Box` takes an interface: write these functions in the body of `Box`'s declaration, before its `end`\n"
	if o := runProcess(t, env, dir, "", nomiBin, "check", "--format", "short", "main.nomi"); o.exit != 1 || o.stderr != wantShort {
		t.Errorf("nomi check --format short: exit %d\nstderr:\n%s\nwant stderr:\n%s", o.exit, o.stderr, wantShort)
	}
	// Each long diagnostic shows child.nomi's own source line.
	excerpts := []string{
		"  --> child.nomi:16:8\n   |\n16 |     fn to_string(_b: Bool) -> String\n",
		"  --> child.nomi:15:1\n   |\n15 | impl Display for Bool\n",
		" --> other.nomi:7:1\n  |\n7 | impl Shout for Box\n",
		" --> child.nomi:6:12\n  |\n6 |     pub fn a(b: Box) -> Int\n",
		"  --> child.nomi:21:1\n   |\n21 | impl Box\n",
		"  --> child.nomi:27:1\n   |\n27 | impl Thing\n",
	}
	for _, cmd := range []string{"run", "check", "test"} {
		o := runProcess(t, env, dir, "", nomiBin, cmd, "main.nomi")
		out := o.stdout + o.stderr
		if o.exit != 1 || strings.Contains(out, "--> main.nomi:") {
			t.Errorf("nomi %s: exit %d, an error at main.nomi:\n%s", cmd, o.exit, out)
		}
		for _, want := range excerpts {
			if !strings.Contains(out, want) {
				t.Errorf("nomi %s lacks\n%s\nin\n%s", cmd, want, out)
			}
		}
	}
}

// An orphan impl in another module's file, which the entry's module
// imports, is printed at that file.
func TestDiagnostics_AnOrphanImplInAnotherModuleNamesItsFile(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	env := append(os.Environ(), "NOMI_RUNNER_CACHE_ROOT="+t.TempDir(), "NOMI_DIAGNOSTICS=short")
	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "app", "nomi.toml"), "[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[dependencies]\nfx = { dir = \"../fx\" }\n")
	mustWrite(t, filepath.Join(dir, "app", "main.nomi"), "import\n    std::io\n    fx::rate.Rate\nend\n\nfn main()\n    io.inspect(Rate{per_unit: 4})\nend\n")
	mustWrite(t, filepath.Join(dir, "fx", "nomi.toml"), "[package]\nname = \"fx\"\n")
	mustWrite(t, filepath.Join(dir, "fx", "rate.nomi"), "pub struct Rate\n    per_unit: Int\nend\n\nimpl Display for Bool\n    fn to_string(_b: Bool) -> String\n        \"b\"\n    end\nend\n")

	// The file is printed as a path of the system, the module by its name.
	file := filepath.Join("fx", "rate.nomi")
	want := file + ":5:1: duplicate impl: `Display` is implemented for `bool.Bool` by modules fx/rate, std/bool; a type implements an interface once at each set of type arguments\n" +
		file + ":6:8: orphan impl: `Display` (declared in package \"std\") for `Bool` (declared in package \"std\") cannot be implemented in package \"fx\" (function `to_string`): the interface, the implementing type, or a type heading a type argument the interface's functions take must be declared in the implementing package\n"
	// A path outside the working directory is printed whole. On macOS the
	// temporary directory is printed resolved (/private/var/...); on Windows
	// as the test spells it, whose short names (RUNNER~1) EvalSymlinks
	// expands.
	real, err := filepath.EvalSymlinks(dir)
	if err != nil {
		t.Fatal(err)
	}
	for _, cmd := range []string{"run", "check"} {
		o := runProcess(t, env, filepath.Join(dir, "app"), "", nomiBin, cmd, "main.nomi")
		got := strings.ReplaceAll(o.stderr, real+string(filepath.Separator), "")
		got = strings.ReplaceAll(got, dir+string(filepath.Separator), "")
		if o.exit != 1 || got != want {
			t.Errorf("nomi %s: exit %d\nstdout:\n%s\nstderr:\n%s\nwant stderr (under the temporary directory):\n%s", cmd, o.exit, o.stdout, o.stderr, want)
		}
	}
}
