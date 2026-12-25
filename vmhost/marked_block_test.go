package vmhost

import (
	"bytes"
	"cmp"
	"context"
	"os"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/virtualproject"
)

// marksAlone is the calls of a block loaded for its marks and nothing
// else: its other files' tests are not built, so what the calls say cannot
// come from them.
func marksAlone(t *testing.T, src string) []ReachedCall {
	t.Helper()
	project, err := virtualproject.FromMarkedSource(src)
	if err != nil {
		t.Fatal(err)
	}
	project.TestFiles = nil
	calls, _ := (&MarkedBlock{src: src, dir: t.TempDir(), project: project}).Reached()
	return inPlaceOrder(calls)
}

// inPlaceOrder is calls sorted by place and text. The walks answer two
// functions at one place, a generic function's instances, in either order.
func inPlaceOrder(calls []ReachedCall) []ReachedCall {
	calls = slices.Clone(calls)
	slices.SortFunc(calls, func(a, b ReachedCall) int {
		return cmp.Or(cmp.Compare(a.Path, b.Path), cmp.Compare(a.Line, b.Line), cmp.Compare(a.Col, b.Col), cmp.Compare(a.Text, b.Text))
	})
	return calls
}

// blockAnswer is what a page shows of a block's program: why it does not
// load, or what its main and its tests print and answer.
func blockAnswer(p *Program, hasTests bool, err error) string {
	if err == nil {
		err = p.LoadTests()
	}
	if err != nil {
		return "does not load: " + err.Error()
	}
	var out bytes.Buffer
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		out.WriteString("stopped: " + FormatFailure(err) + "\n")
	}
	if hasTests {
		out.WriteString(caseLines(p.Cases(&out, TestOptions{})))
	}
	return out.String()
}

const (
	// asFiles makes a block a project of packages, which is written under
	// the block's directory and loaded from there.
	asFiles   = "// FILE: nomi.toml\n[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[dependencies]\n"
	overLists = "// FILE: nomi.toml\n[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[effects.self]\neffects = [\"std::fs\"]\n"
	printing  = "// FILE: main.nomi\nimport std::io\n\nfn main()\n    io.print(\"hi\")\nend\n"
)

// bootedBlock's imported test file has a group whose `boot` line prints,
// in a function the lowering makes for the group.
const bootedBlock = "// FILE: main.nomi\n" + `import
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
` + "// FILE: shapes.nomi\n" + `import
    std::io
    main
end

pub fn area(side: Int) -> Int
    side * side
end

fn arguments() -> List<String>
    io.print("starting")
    []
end

group "booted"
    boot main.boot(Startup.new(args: arguments()))

    test "the app's size"
        assert area(main.App.size) == 9
    end
end
`

// instancesBlock's imported test file calls a generic function at a type
// the program never does, whose implementation prints as another's does.
const instancesBlock = "// FILE: main.nomi\n" + `import
    std::io
    shapes
end

fn main()
    io.print(shapes.plain())
end
` + "// FILE: shapes.nomi\n" + `import std::io

pub interface Named
    fn name(value: self) -> String
end

pub struct Loud
    n: Int
end

impl Named for Loud
    fn name(_value: Loud) -> String
        io.print("loud")
        "loud"
    end
end

pub struct Zed
    n: Int
end

impl Named for Zed
    fn name(_value: Zed) -> String
        io.print("zed")
        "zed"
    end
end

pub fn plain() -> String
    "plain"
end

pub fn label<T>(x: T) -> String
    where T: Named
    Named.name(x)
end

test "zed"
    assert label(Zed{n: 1}) == "zed"
end
`

// refusedLiteralBlock's imported test file holds a literal its check
// refuses, in a test.
const refusedLiteralBlock = "// FILE: main.nomi\n" + `import
    std::io
    shapes
end

fn main()
    io.print(Int.to_string(shapes.area(3)))
end
` + "// FILE: shapes.nomi\n" + `import std::calendar.Date

pub fn area(side: Int) -> Int
    side * side
end

test "a day"
    assert Date"2026-13-04" == Date"2026-12-04"
end
`

// One load of a block answers both its marks, which are those of a load
// that builds no other file's tests, and its program, which loads, runs
// and tests as LoadMarked's does, or fails with the same text. So it is
// whichever is asked for first.
func TestMarkedBlock_OneLoadAnswersTheMarksAndTheProgram(t *testing.T) {
	if testing.Short() {
		t.Skip("lowers the stdlib; -short")
	}
	for _, tc := range []struct {
		name, src string
		// want is in the program's answer, so each block is the kind its
		// name says; marks is false for one that has no marks.
		want  string
		marks bool
	}{
		{"one that compiles", printing, "hi\n", true},
		{"one function does not check", effectErrorsBlock, "does not load: main.nomi:10:5: non-exhaustive case", true},
		{"it does not parse", "fn (\n", "does not load: ", false},
		{"over its lists", printing + overLists, "does not load: main.nomi:4:5: this package's own code has the effect std::io", true},
		{"over its lists, as files", printing + overLists + "\n[dependencies]\n", "does not load: main.nomi:4:5: this package's own code has the effect std::io", true},
		{"with test files", heldBlock, "11\n", true},
		{"with test files, as files", heldBlock + asFiles, "11\n", true},
		{"with test files loaded on their first use", laterBlock(laterToml), "11\n", true},
		{"with a test file that boots", bootedBlock, "the app's size|", true},
		{"with a generic function its tests alone call", instancesBlock, "plain\nzed|", true},
		{"with a literal a test file's check refuses", refusedLiteralBlock, "month out of range: 13", true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			marks := marksAlone(t, tc.src)
			if (len(marks) > 0) != tc.marks {
				t.Fatalf("the block has %d marks, want some: %v", len(marks), tc.marks)
			}
			answer := blockAnswer(LoadMarked(tc.src, t.TempDir()))
			if !strings.Contains(answer, tc.want) {
				t.Fatalf("the block answers\n%s\nwant %q in it", answer, tc.want)
			}
			check := func(first string, calls []ReachedCall, got string) {
				t.Helper()
				if calls = inPlaceOrder(calls); !slices.Equal(calls, marks) {
					t.Errorf("%s first, the marks are\n%+v\nwant\n%+v", first, calls, marks)
				}
				if got != answer {
					t.Errorf("%s first, the program answers\n%s\nwant\n%s", first, got, answer)
				}
			}
			b := OpenMarked(tc.src, t.TempDir())
			calls, _ := b.Reached()
			check("marks", calls, blockAnswer(b.Program()))
			b = OpenMarked(tc.src, t.TempDir())
			got := blockAnswer(b.Program())
			calls, _ = b.Reached()
			check("program", calls, got)
		})
	}
}

// What only a test file's tests made is no root of the marks' walks: the
// line at a generic function they alone instantiate names an
// implementation from its abstract body, on every walk. The walks take
// functions at one place in either order, so it is asked many times.
func TestMarkedBlock_AnInstanceOnlyTestsMakeChangesNoMark(t *testing.T) {
	if testing.Short() {
		t.Skip("lowers the stdlib; -short")
	}
	want := marksAlone(t, instancesBlock)
	b := OpenMarked(instancesBlock, t.TempDir())
	if _, err := b.Reached(); err != nil {
		t.Fatal(err)
	}
	instances := 0
	for _, m := range b.p.res.IR {
		for _, f := range m.Funcs() {
			if f.Name() == "label" {
				instances++
			}
		}
	}
	if instances != 1 || len(b.p.madeByTests()) != 1 {
		t.Fatalf("the lowering holds %d instances of label, %d of them the tests' alone; want 1 and 1", instances, len(b.p.madeByTests()))
	}
	for range 30 {
		if calls, _ := b.Reached(); !slices.Equal(inPlaceOrder(calls), want) {
			t.Fatalf("the marks are\n%+v\nwant\n%+v", inPlaceOrder(calls), want)
		}
	}
}

// A page asks for a block's marks and then builds its picture's image. One
// opened block lowers its program once for the two, where a load for each
// lowers it twice, and the images are the same bytes.
func TestOpenMarked_MarksThenBuildLowersOnce(t *testing.T) {
	if testing.Short() {
		t.Skip("lowers the stdlib; -short")
	}
	dir := t.TempDir()
	image := func(p *Program, _ bool, err error) []byte {
		t.Helper()
		if err != nil {
			t.Fatal(err)
		}
		data, _, err := p.RunImage()
		if err != nil {
			t.Fatal(err)
		}
		return data
	}
	for _, src := range []string{printing, heldBlock, heldBlock + asFiles} {
		// The entry's program, and loose.nomi's, which the entry does not
		// hold and the build loads.
		loose := int64(strings.Count(src, "FILE: loose.nomi"))
		before := programsLowered.Load()
		if _, err := ReachedMarked(src, dir); err != nil {
			t.Fatal(err)
		}
		apart := image(LoadMarked(src, dir))
		if n := programsLowered.Load() - before; n != 2+loose {
			t.Fatalf("a load for the marks and one for the build lower %d programs, want %d", n, 2+loose)
		}
		before = programsLowered.Load()
		b := OpenMarked(src, dir)
		if _, err := b.Reached(); err != nil {
			t.Fatal(err)
		}
		if n := programsLowered.Load() - before; n != 1 {
			t.Errorf("the marks lower %d programs, want 1", n)
		}
		shared := image(b.Program())
		if n := programsLowered.Load() - before; n != 1+loose {
			t.Errorf("the marks and then the build of one opened block lower %d programs, want %d", n, 1+loose)
		}
		if !bytes.Equal(shared, apart) {
			t.Errorf("the image after the marks is %d bytes, not the %d of a load of its own", len(shared), len(apart))
		}
	}
}

// A run's output and screen are given when its program is asked for, after
// the load the marks made: the program and a test file's own program both
// write their standard error there.
func TestMarkedBlock_TheRunsOptionsReachALoadedProgram(t *testing.T) {
	if testing.Short() {
		t.Skip("lowers the stdlib; -short")
	}
	src := "// FILE: main.nomi\n" + `import
    std::canvas
    std::io
    std::picture
end

fn main()
    io.eprint("drawing")
    canvas.show(picture.circle(5))
end
` + "// FILE: loose.nomi\n" + `test "loose"
    assert 1 == 1
end
`
	b := OpenMarked(src, t.TempDir())
	if _, err := b.Reached(); err != nil {
		t.Fatal(err)
	}
	var errOut bytes.Buffer
	screen := NewRecordingDisplay()
	p, _, err := b.Program(WithErrorOutput(&errOut), WithDisplay(screen))
	if err != nil {
		t.Fatal(err)
	}
	if err := p.Run(context.Background(), &bytes.Buffer{}, nil, false); err != nil {
		t.Fatal(err)
	}
	if errOut.String() != "drawing\n" || len(screen.Frames()) != 1 {
		t.Errorf("the run wrote %q to its standard error and drew %d frames, want \"drawing\" and 1", errOut.String(), len(screen.Frames()))
	}
	for _, tp := range p.blockTests.progs {
		if tp == nil || tp.errOut != &errOut || tp.cfg.display != screen {
			t.Error("a test file's program does not have the run's output and screen")
		}
	}
}

// A block written as files is read again as it runs (an `embed`), so its
// program puts them back when another block was written in the directory
// since the marks loaded it.
func TestMarkedBlock_ItsFilesAreThereWhenItRuns(t *testing.T) {
	if testing.Short() {
		t.Skip("lowers the stdlib; -short")
	}
	src := "// FILE: main.nomi\n" + `import
    std::embed
    std::io
end

embed notes ` + "`notes.txt`" + `

fn main()
    io.print(Debug.inspect(embed.Files.read_text(notes, "notes.txt")))
end
` + "// FILE: notes.txt\nremember\n" + asFiles
	dir := t.TempDir()
	b := OpenMarked(src, dir)
	if _, err := b.Reached(); err != nil {
		t.Fatal(err)
	}
	if _, _, err := LoadMarked(printing+asFiles, dir); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(dir + "/notes.txt"); err == nil {
		t.Fatal("the other block left notes.txt in the directory, so this test holds nothing")
	}
	if got := blockAnswer(b.Program()); !strings.Contains(got, "remember") {
		t.Fatalf("the run answers\n%s", got)
	}
}
