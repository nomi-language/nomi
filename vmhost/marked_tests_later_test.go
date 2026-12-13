package vmhost

import (
	"bytes"
	"context"
	"strings"
	"testing"
)

// laterBlock is a block whose entry imports two files that declare tests,
// each with a test of its own, and whose nomi.toml is toml.
func laterBlock(toml string) string {
	return "// FILE: main.nomi\n" + `import
    std::io
    shapes
    sizes
end

fn main()
    io.print(Int.to_string(shapes.area(3) + sizes.double(1)))
end

test "main"
    assert shapes.area(1) == 1
end
` + "// FILE: shapes.nomi\n" + `pub fn area(side: Int) -> Int
    side * side
end

test "area"
    assert area(2) == 4
end
` + "// FILE: sizes.nomi\n" + `import std::fs

pub fn double(n: Int) -> Int
    n * 2
end

test "double"
    assert double(2) == 4
end

test "reads"
    text = case fs.read_text("notes.txt")
        Ok(t) -> t
        Err(_) -> ""
    end
    assert text == ""
end
` + "// FILE: nomi.toml\n" + toml
}

const laterToml = "[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[effects.self]\neffects = [\"std::io\"]\neffects_in_tests = [\"std::fs\"]\n"

// A block with [effects] lists loads the test files its entry imports on
// their first use, each entered at it, so each file's cases are held to
// the lists as that file's: LoadMarked builds the entry's program alone,
// which runs, and Cases then answers the entry's cases and each test
// file's, in block order. So it is for a block loaded from memory and for
// one written as files (a [dependencies] table).
func TestLoadMarked_ImportedTestFilesLoadOnFirstUse(t *testing.T) {
	for _, toml := range []string{laterToml, laterToml + "\n[dependencies]\n"} {
		t.Run(map[bool]string{true: "memory", false: "files"}[toml == laterToml], func(t *testing.T) { importedTestFilesLoadOnFirstUse(t, toml) })
	}
}

func importedTestFilesLoadOnFirstUse(t *testing.T, toml string) {
	p, hasTests, err := LoadMarked(laterBlock(toml), t.TempDir())
	if err != nil {
		t.Fatalf("LoadMarked: %v", err)
	}
	if !hasTests {
		t.Fatal("the block's tests are not found")
	}
	if p.blockTests == nil || len(p.blockTests.progs) != 2 {
		t.Fatalf("the block's two test files are not recorded: %+v", p.blockTests)
	}
	for i, t2 := range p.blockTests.progs {
		if t2 != nil {
			t.Errorf("%s is loaded with the entry", p.blockTests.names[i])
		}
	}
	if _, _, err := p.RunImage(); err != nil {
		t.Fatalf("RunImage: %v", err)
	}
	var out bytes.Buffer
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("Run: %v", err)
	}
	if got := out.String(); got != "11\n" {
		t.Fatalf("main printed %q", got)
	}
	var names []string
	for _, c := range p.Cases(&out, TestOptions{}) {
		if c.Err != nil || c.Blocked != nil {
			t.Errorf("%s does not pass: %v %v", c.Name, c.Err, c.Blocked)
		}
		names = append(names, c.Name)
	}
	if got, want := strings.Join(names, ", "), "main, area, double, reads"; got != want {
		t.Errorf("the cases are %s, want %s", got, want)
	}
	for i, t2 := range p.blockTests.progs {
		if t2 == nil {
			t.Errorf("%s is not loaded after Cases", p.blockTests.names[i])
		}
	}
}

// A test file the entry does not import is loaded with the entry, since
// nothing else checks it: one that does not compile fails LoadMarked.
func TestLoadMarked_ATestFileTheEntryDoesNotImportLoadsWithIt(t *testing.T) {
	src := laterBlock(laterToml) + "// FILE: loose.nomi\n" + `test "loose"
    assert 1 == "one"
end
`
	p, _, err := LoadMarked(src, t.TempDir())
	if err == nil {
		t.Fatalf("a block whose loose test file does not compile loads: %+v", p)
	}
	if msg := err.Error(); msg != "loose.nomi:2:14: equality type mismatch: Int vs String" {
		t.Fatalf("the error is not at loose.nomi's assert:\n%s", msg)
	}
}

// A deferred test file whose tests reach an effect the block's lists
// refuse answers, from LoadTests, the error LoadMarked answered when it
// loaded every test file, and Cases answers it as a failed case.
func TestLoadMarked_ADeferredTestFileOverItsListsFailsLoadTests(t *testing.T) {
	src := laterBlock(strings.Replace(laterToml, "effects_in_tests = [\"std::fs\"]\n", "", 1))
	p, _, err := LoadMarked(src, t.TempDir())
	if err != nil {
		t.Fatalf("LoadMarked refuses what only sizes.nomi's tests reach: %v", err)
	}
	// LoadMarked's error when it loaded every test file.
	const want = "sizes.nomi:12:17: this package's tests have the effect std::fs, and [effects.self] allows them only std::io\n" +
		"sizes.nomi:12:17: help: reached from test \"reads\"\n" +
		"sizes.nomi:12:17: help: add \"std::fs\" to effects_in_tests under [effects.self] in nomi.toml, or remove the call"
	err = p.LoadTests()
	if err == nil {
		t.Fatal("LoadTests loads sizes.nomi's tests over the lists")
	}
	if got := err.Error(); got != want {
		t.Fatalf("LoadTests answers\n%s\nwant\n%s", got, want)
	}
	if again := p.LoadTests(); again != err {
		t.Fatalf("a second LoadTests answers %v", again)
	}
	cases := p.Cases(&bytes.Buffer{}, TestOptions{})
	last := cases[len(cases)-1]
	if last.Name != "sizes.nomi" || last.Err != err || last.FailedCases != 1 {
		t.Fatalf("Cases answers %+v last, not sizes.nomi failed by its load", last)
	}
}
