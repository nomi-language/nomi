package analysis_test

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/fileuri"
)

// An edit that makes a function in one file start a task in its caller's
// block rechecks the open file that calls it outside every block, and the
// edit that undoes it clears the error: the importer's check reads the
// program's graph as it is now (analysis.CheckBootScope).
func TestConcurrentScope_ACalleeThatStartsATaskRechecksItsCaller(t *testing.T) {
	main := `import lib

fn main()
    _ = lib.make()
end
`
	plain := `pub fn make() -> Int
    1
end
`
	spawning := `import std::tasks.Task

pub fn make() -> Int
    t = Task.spawn(fn -> 1)
    Task.await(t)
end
`
	dir := t.TempDir()
	for name, text := range map[string]string{"main.nomi": main, "lib.nomi": plain} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	mainURI := fileuri.FromPath(filepath.Join(dir, "main.nomi"))
	libURI := fileuri.FromPath(filepath.Join(dir, "lib.nomi"))
	dm := newManager()
	dm.Open(mainURI, main)
	dm.Open(libURI, plain)
	dm.UpdateImportEdges(mainURI)
	dm.UpdateImportEdges(libURI)
	if errs := startsTaskErrors(dm, mainURI); len(errs) != 0 {
		t.Fatalf("before the edit main reports %q", errs)
	}

	dm.Update(libURI, spawning)
	dm.PropagateChange(libURI)
	errs := startsTaskErrors(dm, mainURI)
	want := "4:17 " + startsTaskCall("make")
	if len(errs) != 1 || errs[0] != want {
		t.Fatalf("after the edit main reports %q; want %q", errs, want)
	}
	if errs := startsTaskErrors(dm, libURI); len(errs) != 0 {
		t.Fatalf("the function that spawns reports %q; declaring it is legal", errs)
	}

	dm.Update(libURI, plain)
	dm.PropagateChange(libURI)
	if errs := startsTaskErrors(dm, mainURI); len(errs) != 0 {
		t.Fatalf("after the edit is undone main reports %q", errs)
	}
}

// startsTaskErrors is the rule 1 diagnostics uri's installed analysis
// reports, each "line:col message".
func startsTaskErrors(dm *analysis.DocumentManager, uri string) []string {
	var out []string
	for _, e := range analysis.InstalledForTest(dm, uri).TypeErrors {
		if strings.Contains(e.Message, "starts a task in its caller's block") || strings.Contains(e.Message, "outside concurrent block") {
			out = append(out, fmtPos(e)+" "+e.Message)
		}
	}
	return out
}

func fmtPos(e analysis.TypeError) string {
	return fmt.Sprintf("%d:%d", e.Line, e.Col)
}

// The reduction over stored facts, from which a program opened from its
// record answers, reports rule 1 as the program's check does: a call of a
// function another file declares, of std's Agent.new, and a function named
// as a value.
func TestStoredReductions_RuleOneIsReportedByBoth(t *testing.T) {
	p := incrementalProject{name: "rule-one", entry: "main", texts: map[string]string{
		"lib": `import std::tasks.Task

pub fn make() -> Int
    t = Task.spawn(fn -> 1)
    Task.await(t)
end
`,
		"main": `import
    lib
    std::actors.Agent
end

fn main()
    _ = lib.make()
    counter = Agent.new(0)
    _ = Agent.cast(counter, fn n -> n + 1)
    f = lib.make
    _ = f()
end
`,
	}}
	if diff := storedDiff(p, p.texts); diff != "" {
		t.Fatal(diff)
	}
	dm := newManager()
	_, _, whole, stored := dm.StoredFactsForTest(dm.CheckProgram(p.root(), p.entry, p.texts))
	if stored == nil {
		t.Fatal("the program is not reduced over stored facts")
	}
	var got []string
	for _, e := range whole.Boot["main"] {
		got = append(got, fmtPos(e)+" "+e.Message)
	}
	want := []string{
		"7:17 " + startsTaskCall("make"),
		"8:24 " + startsTaskCall("Agent.new"),
		"10:13 " + startsTaskValue("make"),
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("the check reports:\n%s\nwant:\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// The reduction over stored facts reports an attached test's call of a
// function another file declares that starts a task, and a lambda that
// leaves its block, as the program's check does.
func TestStoredReductions_AttachedTestsAndEscapingLambdasAreReportedByBoth(t *testing.T) {
	p := incrementalProject{name: "rule-one-attached", entry: "main", texts: map[string]string{
		"lib": `import std::tasks.Task

pub fn make() -> Int
    t = Task.spawn(fn -> 1)
    Task.await(t)
end
`,
		"main": `import lib

//! assert lib.make() == 1
fn main()
    f =
        concurrent
            fn -> lib.make()
        end
    _ = f()
end
`,
	}}
	if diff := storedDiff(p, p.texts); diff != "" {
		t.Fatal(diff)
	}
	dm := newManager()
	_, _, whole, stored := dm.StoredFactsForTest(dm.CheckProgram(p.root(), p.entry, p.texts))
	if stored == nil {
		t.Fatal("the program is not reduced over stored facts")
	}
	var got []string
	for _, e := range whole.Boot["main"] {
		got = append(got, fmtPos(e)+" "+e.Message)
	}
	want := []string{
		"3:20 " + startsTaskCall("make"),
		escapeError("7:13"),
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("the check reports:\n%s\nwant:\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}
