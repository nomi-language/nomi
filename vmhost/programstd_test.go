package vmhost

import (
	"context"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/fileuri"
	"github.com/nomi-language/nomi/std"
)

// A reference editor of a std module lowered with its program runs in the
// module's scope, typed literal included, and with the module's own names
// imported in its context, as a module page's editors are.
func TestProgramStd_AReferenceEditorRuns(t *testing.T) {
	for _, c := range []struct{ name, context string }{
		{"in the module's scope", ""},
		{"with the module imported", "import std::uuid.{self, Uuid}"},
	} {
		t.Run(c.name, func(t *testing.T) {
			var out strings.Builder
			body := "id = Uuid\"0190A0B2-7F3C-7C3E-8A1B-1F2E3D4C5B6A\"\n" +
				"assert Uuid.parse(\"0190a0b2-7f3c-7c3e-8a1b-1f2e3d4c5b6a\") == Ok(id)\n" +
				"assert Uuid.version(id) == 7\n" +
				"io.print(Debug.inspect(id))\n"
			cases, err := StdlibReference("uuid", "import std::io\n"+body, c.context, &out)
			if err != nil {
				t.Fatal(err)
			}
			if len(cases) != 1 || cases[0].Err != nil || len(cases[0].Blocked) > 0 {
				t.Fatalf("cases %+v\n%s", cases, out.String())
			}
			if want := "Uuid\"0190a0b2-7f3c-7c3e-8a1b-1f2e3d4c5b6a\"\n"; cases[0].Output != want {
				t.Errorf("output %q, want %q", cases[0].Output, want)
			}
		})
	}
}

// A std module's reference editor calls the module's own functions through
// its file alias, as a program does: `testing.conformance(...)`, generic, in
// a binding and in an assertion subject, and `testing.rules()` and
// `testing.conformance_answer(...)`, plain and piped. Each lowers as the
// bare call does (irbuild's ownModuleCall).
func TestProgramStd_AModuleCallsItsOwnFunctionsQualified(t *testing.T) {
	body := "import std::sql.Sql\n" +
		"concurrent scope\n" +
		"    failures = testing.conformance(fn -> Ok(Fake.new(scope, answer: conformance_answer)))\n" +
		"    assert failures == []\n" +
		"    assert testing.conformance(fn -> Ok(Fake.new(scope, answer: conformance_answer))) == []\n" +
		"    rules = testing.rules()\n" +
		"    answered = Sql\"SELECT 1\" |> testing.conformance_answer([])\n" +
		"    assert answered == Ok([])\n" +
		"    io.print(\"${Iter.count(rules)} ${failures}\")\n" +
		"    Ok(Unit)\n" +
		"end\n"
	var out strings.Builder
	cases, err := StdlibReference("sql/testing", "import std::io\n"+body, "", &out)
	if err != nil {
		t.Fatalf("the front end rejects the editor, so nothing below is tested: %v", err)
	}
	if len(cases) != 1 || cases[0].Err != nil || len(cases[0].Blocked) > 0 {
		t.Fatalf("cases %+v\n%s", cases, out.String())
	}
	if want := "23 []\n"; cases[0].Output != want {
		t.Errorf("output %q, want %q", cases[0].Output, want)
	}
}

// A std module's `//!` prompt or reference editor that imports another module
// lowered with its program only in its own body runs: std/sql's editor
// importing std/sql/testing's Fake, whose type names sql's Dialect. The prompt's
// import is the only way std/sql reaches std/sql/testing, so it must bring the
// module into the program (irbuild's withProgramStd) and join the two
// modules' types into one build (typeDeclEdges, nomiImportGraph), or the call
// to Fake.new is not supported. LoadStdlib is `nomi test std/sql.nomi`.
func TestProgramStd_APromptImportsAnotherProgramStdModule(t *testing.T) {
	body := "import std::sql::testing.Fake\n" +
		"concurrent scope\n" +
		"    fake = Fake.new(scope)\n" +
		"    assert Conn.transaction(fake, fn tx -> Conn.exec(tx, Sql\"DELETE FROM t\")) == Ok(0)\n" +
		"    sql.close_quietly(fake)\n" +
		"    assert Fake.closed?(fake)\n" +
		"    io.print(\"${Fake.log(fake)}\")\n" +
		"    Ok(Unit)\n" +
		"end\n"
	var out strings.Builder
	cases, err := StdlibReference("sql", "import std::io\n"+body, "", &out)
	if err != nil {
		t.Fatal(err)
	}
	if len(cases) != 1 || cases[0].Err != nil || len(cases[0].Blocked) > 0 {
		t.Fatalf("cases %+v\n%s", cases, out.String())
	}
	if want := "[BEGIN, DELETE FROM t, COMMIT, CLOSE]\n"; cases[0].Output != want {
		t.Errorf("output %q, want %q", cases[0].Output, want)
	}

	p, err := LoadStdlib(fileuri.ToPath(std.Load().FileURI("sql")))
	if err != nil {
		t.Fatal(err)
	}
	sawPrompt := false
	for _, c := range p.Cases(io.Discard, TestOptions{}) {
		if c.Err != nil || len(c.Blocked) > 0 {
			t.Errorf("std/sql: %s: %v %v", c.Name, c.Err, c.Blocked)
		}
		sawPrompt = sawPrompt || strings.Contains(c.Name, "close_quietly")
	}
	if !sawPrompt {
		t.Errorf("std/sql has no close_quietly prompt, which imports std/sql/testing")
	}
}

// A reference editor of a std module checked from edited source imports a
// module lowered with its program whose bodies call the edited module's own
// file-level functions: std/storage's editor using std/storage/testing's
// Memory, whose put calls storage.check_key. std::storage::testing was checked
// against the shared analysis, so its qualifier names the shared copy's
// scope, which must resolve to the edited unit (irbuild's
// indexEditedStdTwins). It was blocked: "qualified call, file.fn:
// storage.check_key". A refused key fails the second assertion, so the
// case ran.
func TestProgramStd_AnEditorsImportCallsTheEditedModulesFunctions(t *testing.T) {
	body := "import std::storage::testing.Memory\n" +
		"concurrent scope\n" +
		"    store = Memory.new(scope)\n" +
		"    assert Store.put(store, \"a/b.txt\", String.to_bytes(\"x\"), \"text/plain\") == Ok(Unit)\n" +
		"    assert Store.put(store, \"../b\", String.to_bytes(\"x\"), \"text/plain\") is Err(.InvalidKey{..})\n" +
		"    io.print(\"${Memory.keys(store)}\")\n" +
		"    Ok(Unit)\n" +
		"end\n"
	var out strings.Builder
	cases, err := StdlibReference("storage", "import std::io\n"+body, "", &out)
	if err != nil {
		t.Fatalf("the front end rejects the editor, so nothing below is tested: %v", err)
	}
	if len(cases) != 1 || cases[0].Err != nil || len(cases[0].Blocked) > 0 {
		t.Fatalf("cases %+v\n%s", cases, out.String())
	}
	if want := "[a/b.txt]\n"; cases[0].Output != want {
		t.Errorf("output %q, want %q", cases[0].Output, want)
	}
}

// A reference editor of a std module lowered once for the process imports a
// module lowered with its program and runs: std/io's editor calling
// path.join, and building a Sandbox for std::fs::testing.run over fs.read_text;
// std/strings' editor calling Uuid.nil. A shared module never imports a
// listed module itself, so the editor's import is the only way in, and the
// listed modules are lowered with the editor as a program's files are
// (irbuild's generateStdlibTestIRWithProgramStd). Each was blocked: "qualified
// call, file.fn: path.join", "a struct literal: Sandbox", "qualified call,
// Type.method: Uuid.nil". A false assertion over path.join fails, so the
// case ran.
func TestProgramStd_ASharedModulesEditorImportsAListedModule(t *testing.T) {
	for _, c := range []struct{ module, body, want string }{
		{"io", "import std::path\nprint(path.join(\"data\", \"log.txt\"))\nassert path.join(\"a/\", \"/b\") == \"a/b\"\n", "data/log.txt\n"},
		{"io", "import std::fs\nimport std::fs::testing.{self, Sandbox}\n" +
			"ran = testing.run(Sandbox{files: {\"a.txt\" => \"x\"}}, fn -> fs.read_text(\"a.txt\"))\n" +
			"assert ran.value == Result.Ok(\"x\")\n" +
			"print(testing.text(ran, \"/work/a.txt\"))\n", "Some(x)\n"},
		{"strings", "import std::io\nimport std::uuid.Uuid\nio.print(Uuid.nil())\nassert Uuid.version(Uuid.nil()) == 0\n", "00000000-0000-0000-0000-000000000000\n"},
	} {
		var out strings.Builder
		cases, err := StdlibReference(c.module, c.body, "", &out)
		if err != nil {
			t.Errorf("std/%s: the front end rejects the editor, so nothing is tested: %v\n%s", c.module, err, c.body)
			continue
		}
		if len(cases) != 1 || cases[0].Err != nil || len(cases[0].Blocked) > 0 {
			t.Errorf("std/%s: want one passing case, got %+v\n%s", c.module, cases, c.body)
			continue
		}
		if cases[0].Output != c.want {
			t.Errorf("std/%s: output %q, want %q", c.module, cases[0].Output, c.want)
		}
	}
	cases, err := StdlibReference("io", "import std::path\nassert path.join(\"a\", \"b\") == \"a/c\"\n", "", io.Discard)
	if err != nil {
		t.Fatalf("the front end rejects the failing editor: %v", err)
	}
	if len(cases) != 1 || cases[0].Err == nil || len(cases[0].Blocked) > 0 {
		t.Errorf("a false assertion over path.join: want one failing case, got %+v", cases)
	}
}

// A std interface used as a value, implemented by the program, runs: std's
// test-only std/_fixtures/conn declares Conn and FromValue and a Pool that
// holds a Conn and a function, and is lowered with the program
// (irbuild's programstd.go), so none of it has an rt type or a row. The
// program's Memory is boxed as a Conn and dispatched from std's body, std's
// generic Pool.column decodes through std's and the program's FromValue,
// std's enums cross both ways, Debug renders a Pool holding std's Closed
// or the program's Memory, and std's functions over an Iter, generic or
// not, are called with their default left out.
//
// The fixture is in the stdlib only for a test binary run with
// NOMI_STD_FIXTURES=1, so the test runs itself again in a child process with
// it set.
func TestProgramStd_AStdInterfaceValueWithAProgramImplRuns(t *testing.T) {
	if !std.FixturesLoaded() {
		cmd := exec.Command(os.Args[0], "-test.run=^TestProgramStd_AStdInterfaceValueWithAProgramImplRuns$", "-test.count=1", "-test.v")
		cmd.Env = append(os.Environ(), "NOMI_STD_FIXTURES=1")
		out, err := cmd.CombinedOutput()
		if err != nil || !strings.Contains(string(out), "--- PASS: TestProgramStd_AStdInterfaceValueWithAProgramImplRuns") {
			t.Fatalf("the child with std's fixtures failed: %v\n%s", err, out)
		}
		return
	}
	const src = `import std::io
import std::_fixtures::conn
import std::_fixtures::conn.{Closed, Conn, FromValue, Pool, Value}

struct Memory
    label: String
    rows: List<List<Value>>
end

impl Conn for Memory
    fn query(conn: Memory, sql: String) -> Result<List<List<Value>>, conn.Error>
        if sql == "refuse" then
            Err(conn.Error.Refused{reason: "closed"})
        else
            Ok(conn.rows)
        end
    end

    fn name(conn: Memory) -> String
        conn.label
    end
end

struct Celsius
    degrees: Int
end

impl FromValue for Celsius
    fn from_value(value: Value, column: Int) -> Result<Celsius, conn.Error>
        case value
            Value.Number(n) -> Ok(Celsius{degrees: n})
            _ -> Err(conn.Error.Refused{reason: "column ${column} is not a temperature"})
        end
    end
end

fn main()
    memory = Memory{label: "memory", rows: [[Value.Number(1)], [Value.Number(2)]]}
    pool = Pool{conn: memory, log: fn x -> "conn " + x}
    io.print(Pool.describe(pool))
    ints: Result<List<Int>, conn.Error> = Pool.column(pool, "select")
    io.print(Debug.inspect(ints))
    temps: Result<List<Celsius>, conn.Error> = Pool.column(pool, "select")
    io.print(Debug.inspect(temps))
    texts: Result<List<String>, conn.Error> = Pool.column(pool, "select")
    io.print(Debug.inspect(texts))
    refused: Result<List<Int>, conn.Error> = Pool.column(pool, "refuse")
    io.print(Debug.inspect(refused))
    conns: List<Conn> = [memory, Closed{name: "closed"}]
    io.print(Debug.inspect(Pool{conn: Closed{name: "shut"}, log: fn x -> x}))
    io.print(Debug.inspect(pool))
    shut: Result<List<Int>, conn.Error> = Pool.column(Pool{conn: Closed{name: "shut"}, log: fn x -> x}, "select")
    io.print(Debug.inspect(shut))
    io.print(conn.names(conns))
    io.print(conn.names(conns, " | "))
    io.print(conn.shown([1, 2, 3]))
    io.print(conn.shown(Set["x"], "/"))
end
`
	p, err := LoadSource("main", src)
	if err != nil {
		t.Fatalf("the front end rejects the program: %v", err)
	}
	if err := p.Unsupported(); err != nil {
		t.Fatalf("the program does not lower: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v\n%s", err, out.String())
	}
	want := "conn memory\n" +
		"Ok([1, 2])\n" +
		"Ok([Celsius{degrees: 1}, Celsius{degrees: 2}])\n" +
		"Err(Decode{column: 0, found: Number})\n" +
		"Err(Refused{reason: \"closed\"})\n" +
		"Pool{conn: Closed{name: \"shut\"}, log: <function>}\n" +
		"Pool{conn: Memory{label: \"memory\", rows: [[Number(1)], [Number(2)]]}, log: <function>}\n" +
		"Err(Refused{reason: \"shut is closed to select\"})\n" +
		"memory, closed\n" +
		"memory | closed\n" +
		"1, 2, 3\n" +
		"x\n"
	if out.String() != want {
		t.Errorf("output:\n%s\nwant:\n%s", out.String(), want)
	}
}

// A struct's field may hold another file's generic type at a type that
// holds this file's interface: std/_fixtures/actors' `Counter` holds an
// `Actor<(Named, Int)>`, whose instance std/actors builds while the
// fixture's types are being built, over the fixture's `Named`, which the
// program implements. So does a program's own struct over its own
// interface. The instance's gen takes a mirror of the interface that gets
// its methods once the declaring file's are resolved (internal/irbuild's
// typecycle.go), where it took one refused as a type cycle, and every body
// that held the struct declined.
//
// The fixture is in the stdlib only for a test binary run with
// NOMI_STD_FIXTURES=1, so the test runs itself again in a child process with
// it set.
func TestProgramStd_AStructHoldsAnActorOverItsFilesInterface(t *testing.T) {
	const name = "TestProgramStd_AStructHoldsAnActorOverItsFilesInterface"
	if !std.FixturesLoaded() {
		cmd := exec.Command(os.Args[0], "-test.run=^"+name+"$", "-test.count=1", "-test.v")
		cmd.Env = append(os.Environ(), "NOMI_STD_FIXTURES=1")
		out, err := cmd.CombinedOutput()
		if err != nil || !strings.Contains(string(out), "--- PASS: "+name) {
			t.Fatalf("the child with std's fixtures failed: %v\n%s", err, out)
		}
		return
	}
	const src = `import
    std::actors.Actor
    std::actors.Turn.Ready
    std::io
    std::_fixtures::actors.{self, Named}
end

struct Ada
    n: Int
end

impl Named for Ada
    fn name(ada: Ada) -> String
        "ada ${ada.n}"
    end
end

interface Labeled
    fn label(labeled: self) -> String
end

impl Labeled for Ada
    fn label(ada: Ada) -> String
        "label ${ada.n}"
    end
end

struct Holder
    actor: Actor<(Labeled, Int)>
end

fn held(labeled: Labeled) -> String
    got =
        concurrent scope
            holder = Holder{actor: Actor.new(scope, (labeled, 2))}
            Actor.get(holder.actor, fn pair -> Ready(pair))
            |> Result.map(fn pair -> "${Labeled.label(pair.first)} ${pair.second}")
        end

    case got
        Ok(text) -> text
        Err(_)   -> "stopped"
    end
end

fn main()
    io.print(actors.count(Ada{n: 1}, 3))
    io.print(held(Ada{n: 2}))
end
`
	p, err := LoadSource("main", src)
	if err != nil {
		t.Fatalf("the front end rejects the program: %v", err)
	}
	if err := p.Unsupported(); err != nil {
		t.Fatalf("the program does not lower: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v\n%s", err, out.String())
	}
	if want := "ada 1 3\nlabel 2 2\n"; out.String() != want {
		t.Errorf("output:\n%s\nwant:\n%s", out.String(), want)
	}
}

// A generic function of a std module lowered with the program fills a
// parameter default that is a function value over its own type parameter
// from the module that declares it, whether the call writes its arguments
// in order, names one after the defaulted slot, or overrides the default:
// a free function (`defaults.fold`), an owner function of a generic type
// (`Box.new`, as `Actor.new` is) and a function over that type's value
// (`Box.run`), whose defaults are a lambda, a named generic function and
// `None`. A named call is filled by the accessors of the instance the
// module builds at the call's type arguments, as a call in order is; the
// module's lambda, named function and `None` were lowered under the
// caller's names before, and declined.
//
// The fixture is in the stdlib only for a test binary run with
// NOMI_STD_FIXTURES=1, so the test runs itself again in a child process with
// it set.
func TestProgramStd_FunctionDefaultsOfGenericFunctionsFillFromTheirModule(t *testing.T) {
	const name = "TestProgramStd_FunctionDefaultsOfGenericFunctionsFillFromTheirModule"
	if !std.FixturesLoaded() {
		cmd := exec.Command(os.Args[0], "-test.run=^"+name+"$", "-test.count=1", "-test.v")
		cmd.Env = append(os.Environ(), "NOMI_STD_FIXTURES=1")
		out, err := cmd.CombinedOutput()
		if err != nil || !strings.Contains(string(out), "--- PASS: "+name) {
			t.Fatalf("the child with std's fixtures failed: %v\n%s", err, out)
		}
		return
	}
	const src = `import
    std::io
    std::_fixtures::defaults.{self, Box}
end

fn add(sum: Int, n: Int) -> Int
    sum + n
end

fn main()
    io.print(defaults.fold(1, add))
    io.print(defaults.fold(1, step: 2, handle: add))
    io.print(defaults.fold(1, step: 3, stopped: fn s -> io.print("fold saw ${s}"), handle: add))

    box = Box.new([1, 2, 3], 0, fn sum, n -> sum + n)
    _ = Box.new([1, 2, 3], 0, limit: 2, handle: add)
    _ = Box.new([1, 2, 3], 0, limit: 1, stopped: fn s -> io.print("new saw ${s}"), handle: add)

    io.print(Box.run(box, 0, fn sum, n -> sum + n))
    io.print(Box.run(box, 0, limit: 2, handle: add))
    io.print(Box.run(box, 0, limit: 1, noted: Some(fn s: Int -> io.print("run saw ${s}")), handle: add))
end
`
	p, err := LoadSource("main", src)
	if err != nil {
		t.Fatalf("the front end rejects the program: %v", err)
	}
	if err := p.Unsupported(); err != nil {
		t.Fatalf("the program does not lower: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v\n%s", err, out.String())
	}
	want := "fold stopped\n2\n" +
		"fold stopped\n3\n" +
		"fold saw 4\n4\n" +
		"new stopped\n" +
		"new stopped\n" +
		"new saw 1\n" +
		"run not noted\n6\n" +
		"run not noted\n3\n" +
		"run saw 1\n1\n"
	if out.String() != want {
		t.Errorf("output:\n%s\nwant:\n%s", out.String(), want)
	}
}

// A std module tested from edited source (`nomi test std/sql.nomi` of a
// file that differs from the embedded one, a reference editor) runs its
// cases as the embedded module does, wherever its code sits: as written,
// checked again, with every line moved down one, and with lines added in
// its middle. The edited module's impls are its own in the impl index
// (analysis.AttachEditedStdlibImpls). With the shared copy's there, a
// `ToSql.to_sql(Some(3))` prompt dispatched to the shared copy's impl
// function, which the builder does not lower, and a moved file typed each
// impl by whatever stood at the shared copy's line and column, so a typed
// literal's handler had no function type. std/sql holds both: a typed
// literal (`Sql"..."`) and impls of its own interfaces for a std container.
// std/regex is a module lowered once for the process, which an edit lowers
// again (irbuild.GenerateEditedStdlibTestIR).
func TestProgramStd_AnEditedModuleRunsWhereverItsCodeSits(t *testing.T) {
	for _, module := range []string{"sql", "uuid", "money", "regex"} {
		embedded, ok := std.ReadFile(module)
		if !ok {
			t.Fatalf("no std/%s", module)
		}
		want := passingCases(t, module+" embedded", func() (*Program, error) {
			return LoadStdlib(fileuri.ToPath(std.Load().FileURI(module)))
		})
		if want == 0 {
			t.Fatalf("std/%s has no passing case to compare", module)
		}
		src := string(embedded)
		lines := strings.SplitAfter(src, "\n")
		// The lines go in at the first blank line past the middle, so they
		// never split a doc comment or a `//!` prompt in two.
		at := len(lines) / 2
		for at < len(lines) && strings.TrimSpace(lines[at]) != "" {
			at++
		}
		middle := strings.Join(lines[:at], "") + "\n\n\n\n" + strings.Join(lines[at:], "")
		for name, edited := range map[string]string{
			"as written":      src,
			"moved down one":  "\n" + src,
			"lines in middle": middle,
		} {
			got := passingCases(t, module+" "+name, func() (*Program, error) {
				return LoadStdlibSource(module, edited)
			})
			if got != want {
				t.Errorf("std/%s %s: %d cases pass, the embedded module passes %d", module, name, got, want)
			}
		}
	}
}

// TestProgramStd_AnEditedModuleFillsItsOwnDefaults: a std module tested
// from edited source fills a parameter its `//!` prompt leaves out with the
// default the edited file declares. The prompt imports the module by its
// std path, so the checker's record of `compress.encode(Format.Gzip, data)`
// names the embedded declaration of `encode`, and the builder lowered that
// declaration's `level: Level = .Default` here, where nothing is recorded
// about it: every case calling `encode` without a level was blocked at the
// dot.
func TestProgramStd_AnEditedModuleFillsItsOwnDefaults(t *testing.T) {
	embedded, ok := std.ReadFile("compress")
	if !ok {
		t.Fatal("no std/compress")
	}
	src := string(embedded)
	for _, holds := range []string{
		"    level:   Level = .Default,\n",
		"//! packed = compress.encode(Format.Gzip, data)\n",
	} {
		if !strings.Contains(src, holds) {
			t.Fatalf("std/compress no longer holds %q, which this test exercises", holds)
		}
	}
	edited := strings.Replace(src, "/// A compressed format.", "/// A compressed data format.", 1)
	if edited == src {
		t.Fatal("std/compress no longer holds the doc comment this test edits")
	}
	want := passingCases(t, "compress embedded", func() (*Program, error) {
		return LoadStdlib(fileuri.ToPath(std.Load().FileURI("compress")))
	})
	got := passingCases(t, "compress edited", func() (*Program, error) {
		return LoadStdlibSource("compress", edited)
	})
	if want == 0 || got != want {
		t.Errorf("the edited std/compress passes %d cases, the embedded module %d", got, want)
	}
}

// TestProgramStd_AnEditedModuleRunsEveryCase: `nomi test` of a std
// module's file that differs from the embedded one by a word of a doc
// comment runs every case the embedded module runs. The file is under a
// standard library directory NOMI_STD_PATH names, so the edit touches no
// tracked file. Each row is a module that is not listed with each program,
// whose `//!` prompts name the shared copy's declarations (an import by
// its std path, a `once`, an interface default, an operator impl, a
// dispatch); each blocked cases when the edited module's lowering read
// those records as they stood.
func TestProgramStd_AnEditedModuleRunsEveryCase(t *testing.T) {
	stdPath := t.TempDir()
	t.Setenv("NOMI_STD_PATH", stdPath)
	for _, module := range []string{"io", "json", "decimal", "bytes", "comparable", "plural"} {
		t.Run(module, func(t *testing.T) {
			embedded, ok := std.ReadFile(module)
			if !ok {
				t.Fatalf("no std/%s", module)
			}
			src := string(embedded)
			at := strings.Index(src, "\n/// ")
			if at < 0 {
				t.Fatalf("std/%s has no doc comment to edit", module)
			}
			at += len("\n/// ")
			path := filepath.Join(stdPath, module+".nomi")
			if err := os.WriteFile(path, []byte(src[:at]+"edited "+src[at:]), 0o644); err != nil {
				t.Fatal(err)
			}
			want := passingCases(t, module+" embedded", func() (*Program, error) {
				return LoadEmbeddedStdlib(module)
			})
			got := passingCases(t, module+" edited", func() (*Program, error) {
				return LoadStdlib(path)
			})
			if want == 0 || got != want {
				t.Errorf("the edited std/%s passes %d cases, the embedded module %d", module, got, want)
			}
		})
	}
}

// passingCases runs every case of the program load answers and counts
// the passing ones, reporting each case that fails or is blocked.
func passingCases(t *testing.T, label string, load func() (*Program, error)) int {
	t.Helper()
	p, err := load()
	if err != nil {
		t.Errorf("%s: %v", label, err)
		return 0
	}
	passed := 0
	for _, c := range p.Cases(io.Discard, TestOptions{}) {
		if c.Err != nil || len(c.Blocked) > 0 {
			t.Errorf("%s: %s: %v %v", label, c.Name, c.Err, c.Blocked)
			continue
		}
		passed++
	}
	return passed
}
