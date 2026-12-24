package vmhost

import (
	"bytes"
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/virtualproject"
)

// heldBlock is a block with tests in four files: the entry, two files it
// imports (shapes.nomi and sizes.nomi), and one it does not (loose.nomi),
// between them in block order. A case of each kind is there: one that
// prints, one that fails, a group with a setup, an attached test, and a
// name the entry uses too.
const heldBlock = "// FILE: main.nomi\n" + `import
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

test "same"
    assert sizes.double(0) == 0
end
` + "// FILE: shapes.nomi\n" + `import std::io

//! assert area(3) == 9
pub fn area(side: Int) -> Int
    side * side
end

test "area"
    io.print("measuring")
    assert area(2) == 4
end

test "wrong"
    assert area(2) == 5
end

group "sides"
    setup [1, 2, 3]

    test "squares", sides
        assert Iter.to_list(Iter.map(sides, area)) == [1, 4, 9]
    end
end
` + "// FILE: loose.nomi\n" + `test "loose"
    assert 1 + 1 == 2
end
` + "// FILE: sizes.nomi\n" + `pub fn double(n: Int) -> Int
    n * 2
end

test "same"
    assert double(2) == 4
end
`

// A block's test files that its entry's program holds run their cases in
// that program, which was checked and lowered once: LoadTests and Cases
// parse no file again, the entry's lowering builds the held files' tests,
// and each case answers as it does when its file is loaded entered at it.
// So it is for a block loaded from memory and for one written as files (a
// [dependencies] table).
func TestLoadMarked_HeldTestFilesRunInTheEntrysProgram(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"memory", heldBlock},
		{"files", heldBlock + "// FILE: nomi.toml\n[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[dependencies]\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			p, hasTests, err := LoadMarked(tc.src, dir)
			if err != nil {
				t.Fatalf("LoadMarked: %v", err)
			}
			if !hasTests {
				t.Fatal("the block's tests are not found")
			}
			b := p.blockTests
			if b == nil || strings.Join(b.names, " ") != "shapes.nomi loose.nomi sizes.nomi" {
				t.Fatalf("the block's test files are not recorded: %+v", b)
			}
			parsed := frontend.FilesParsed()
			if err := p.LoadTests(); err != nil {
				t.Fatalf("LoadTests: %v", err)
			}
			got := p.Cases(&bytes.Buffer{}, TestOptions{})
			if n := frontend.FilesParsed() - parsed; n != 0 {
				t.Errorf("LoadTests and Cases parsed %d files; the entry's program was checked with every file it holds", n)
			}
			for i, name := range b.names {
				runsInEntry := b.modules[i] > 0
				if want := name != "loose.nomi"; runsInEntry != want {
					t.Errorf("%s runs in the entry's program: %v, want %v", name, runsInEntry, want)
				}
				if runsInEntry && b.progs[i] != nil {
					t.Errorf("%s has a program of its own", name)
				}
			}
			want := enteredOnTheirOwn(t, tc.src, dir)
			if g, w := caseLines(got), caseLines(want); g != w {
				t.Fatalf("the cases answer\n%s\nentered at each file they answer\n%s", g, w)
			}
			if g, w := CaseReport(got), CaseReport(want); g != w {
				t.Fatalf("the report is\n%s\nentered at each file it is\n%s", g, w)
			}
			if !strings.Contains(caseLines(got), "wrong|") || !strings.Contains(caseLines(got), "measuring") {
				t.Fatalf("a held file's failing or printing case is missing:\n%s", caseLines(got))
			}
		})
	}
}

// A block whose program declares `fn boot` runs each held test file's
// cases in a program of the file's own, entered at it, loaded on its first
// use, as a block with [effects] lists does
// (TestLoadMarked_ImportedTestFilesLoadOnFirstUse): a test that calls a
// boot sees the boot the file entered on its own sees.
func TestLoadMarked_HeldTestFilesOfABootedBlockLoadOnTheirOwn(t *testing.T) {
	src := "// FILE: main.nomi\n" + `import
    std::io
    shapes
end

pub struct App
    size: Int
end

pub fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{size: 3})
end

fn main()
    io.print(Int.to_string(shapes.area(App.size)))
end
` + "// FILE: shapes.nomi\n" + `import main

pub fn area(side: Int) -> Int
    side * side
end

test "area"
    assert area(2) == 4
end

group "booted"
    boot main.boot(Startup.new())

    test "the app's size"
        assert area(main.App.size) == 9
    end
end
`
	dir := t.TempDir()
	p, _, err := LoadMarked(src, dir)
	if err != nil {
		t.Fatalf("LoadMarked: %v", err)
	}
	b := p.blockTests
	if b == nil || len(b.names) != 1 || b.modules[0] != 0 || b.progs[0] != nil {
		t.Fatalf("shapes.nomi is not left to load on its first use: %+v", b)
	}
	got := p.Cases(&bytes.Buffer{}, TestOptions{})
	if b.progs[0] == nil {
		t.Fatal("shapes.nomi is not loaded after Cases")
	}
	if g, w := caseLines(got), caseLines(enteredOnTheirOwn(t, src, dir)); g != w {
		t.Fatalf("the cases answer\n%s\nentered at each file they answer\n%s", g, w)
	}
	if lines := caseLines(got); strings.Count(lines, "|<nil>|") != 2 {
		t.Fatalf("the cases do not pass:\n%s", lines)
	}
}

// enteredOnTheirOwn is the cases of src's entry and then of each other
// test file, each file's loaded entered at it, as LoadMarked loaded every
// test file before the entry's program ran the ones it holds.
func enteredOnTheirOwn(t *testing.T, src, dir string) []CaseResult {
	t.Helper()
	project, err := virtualproject.FromMarkedSource(src)
	if err != nil {
		t.Fatal(err)
	}
	var cases []CaseResult
	root := ""
	for _, name := range append([]string{""}, project.TestFiles...) {
		at := project
		if name != "" {
			if at, err = virtualproject.FromMarkedSourceAt(src, name); err != nil {
				t.Fatal(err)
			}
		}
		p, r, err := loadMarkedProject(at, dir, root, nil, nil)
		p, err = heldUnder(r, p, err)
		if err != nil {
			t.Fatalf("%s entered on its own: %v", name, err)
		}
		root = r
		cases = append(cases, p.entryCases(&bytes.Buffer{}, TestOptions{}, nil)...)
	}
	return cases
}

// caseLines is each case's result, a line each.
func caseLines(cases []CaseResult) string {
	var b strings.Builder
	for _, c := range cases {
		fmt.Fprintf(&b, "%s|%d|%d|%v|%d|%d|%v|%q|%q|%s:%d\n", c.Name, c.Line, c.EndLine, c.Err, c.Cases, c.FailedCases, c.Subtests, c.Output, c.Blocked, c.BlockedPath, c.BlockedLine)
	}
	return b.String()
}
