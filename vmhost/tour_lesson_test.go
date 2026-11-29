package vmhost_test

import (
	"bytes"
	"context"
	"io"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/doctest"
	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/internal/tourpackages"
	"github.com/nomi-language/nomi/vmhost"
)

// checkTourLesson holds a ```nomi-run lesson block, a First Steps task, to
// its purpose. The block is one file, followed by a ```nomi-solution fence
// holding the same file solved, and the lesson is one of two kinds, by
// whether its starter holds a `test` block:
//
//   - A lesson with tests: the starter compiles and fails at least one of
//     its tests, the solution passes every test, and the two hold the same
//     tests, so the reader's checks are the ones the solution was proved
//     against. A lesson followed by a ```nomi-bug fence is one where the
//     reader writes the tests: the fence is the lesson's code with a
//     mistake planted in it, and Check runs the reader's tests on the
//     lesson's code and then on the bug in its place (tour-client.mjs,
//     lessonOf). It is held by checkTestWritingLesson.
//   - A goal lesson, with none: the starter and the solution each compile
//     and draw, and their first frames differ. The solution's first frame
//     is the goal, which the page shows beside the reader's picture and
//     Check compares the reader's first frame with (stdcanvas.Compare). It
//     has no ```nomi-bug fence. It is held by goalLesson.
//
// It answers what the lesson's <!-- expect --> block holds (lessonRecord):
// the page shows no output until the reader presses Check, so a lesson has
// none, unless its starter draws. It answers too what the solution's
// <!-- expect --> block holds: for a goal lesson the goal's frame section,
// and for a lesson with tests nothing. page is the lesson's page, as
// tourpackages.Source reads it.
func checkTourLesson(t *testing.T, page string, b doctest.Block, solution, bug *doctest.Block) (record, goal string) {
	t.Helper()
	if strings.Contains(b.Code, "// FILE:") {
		t.Fatalf("a lesson block is one file, the reader's code and any tests:\n%s", b.Code)
	}
	if solution == nil {
		t.Fatalf("a lesson block is followed by a ```nomi-solution fence, its starter solved:\n%s", b.Code)
	}
	if lessonTests(b.Code) == "" {
		goal, refusal := goalLesson(t, page, b, solution, bug)
		if refusal != "" {
			t.Fatalf("%s:\n%s", refusal, b.Code)
		}
		return lessonRecord(t, page, b), goal
	}
	if bug != nil {
		checkTestWritingLesson(t, page, b, solution, bug)
		return lessonRecord(t, page, b), ""
	}
	if got, want := lessonTests(solution.Code), lessonTests(b.Code); got != want {
		t.Fatalf("a lesson's solution holds the starter's tests unchanged; the starter's tests:\n%s\n\nthe solution's:\n%s", want, got)
	}
	failed, total, msg := lessonRun(t, page, b.Code)
	if msg != "" {
		t.Fatalf("a lesson's starter compiles, so the reader's first Check shows a test failing, not an error:\n%s\n\nerror:\n%s", b.Code, msg)
	}
	if failed == 0 {
		t.Fatalf("a lesson's starter fails at least one of its %d tests, or the lesson is already done:\n%s", total, b.Code)
	}
	failed, total, msg = lessonRun(t, page, solution.Code)
	if msg != "" {
		t.Fatalf("a lesson's solution compiles:\n%s\n\nerror:\n%s", solution.Code, msg)
	}
	if failed != 0 {
		t.Fatalf("a lesson's solution passes all its tests; %d of %d failed:\n%s", failed, total, solution.Code)
	}
	return lessonRecord(t, page, b), ""
}

// goalLesson holds a goal lesson (checkTourLesson) and answers its goal,
// the frame section its solution's <!-- expect --> block holds, or why the
// lesson is refused.
func goalLesson(t *testing.T, page string, b doctest.Block, solution, bug *doctest.Block) (goal, refusal string) {
	t.Helper()
	if bug != nil {
		return "", "a goal lesson, one with no test block, compares pictures and runs no tests, so it has no ```nomi-bug fence"
	}
	if lessonTests(solution.Code) != "" {
		return "", "a goal lesson's solution is its starter solved, with no test block either"
	}
	starter, msg := lessonFrame(t, page, b.Code)
	if msg != "" {
		return "", "a goal lesson's starter compiles and draws, and this one " + msg
	}
	want, msg := lessonFrame(t, page, solution.Code)
	if msg != "" {
		return "", "a goal lesson's solution compiles and draws its goal, and this one " + msg
	}
	if same, _ := stdcanvas.Compare(want, starter); same {
		return "", "a goal lesson's starter already draws the goal, so the lesson is done before the reader starts"
	}
	return doctest.WithFrame("", want.Text()), ""
}

// lessonFrame runs a goal lesson's file as its Check runs it (cmd/nomi-wasm's
// nomiRun, mode "frame"), its main on a screen that closes at once, and
// answers the first frame it drew, or what keeps it from drawing one.
func lessonFrame(t *testing.T, page, code string) (frame stdcanvas.Frame, msg string) {
	t.Helper()
	screen := vmhost.NewRecordingDisplay()
	src, err := tourpackages.Source(page, code)
	if err != nil {
		return stdcanvas.Frame{}, "is not loaded by the tour:\n" + err.Error()
	}
	p, _, err := vmhost.LoadMarked(src, t.TempDir(), vmhost.WithErrorOutput(io.Discard), vmhost.WithDisplay(screen))
	if err != nil {
		return stdcanvas.Frame{}, "does not compile:\n" + err.Error()
	}
	if err := p.Run(context.Background(), io.Discard, nil, false); err != nil {
		return stdcanvas.Frame{}, "stops: " + vmhost.FormatFailure(err)
	}
	frames := screen.Frames()
	if len(frames) == 0 {
		return stdcanvas.Frame{}, "draws nothing"
	}
	return frames[0], ""
}

// lessonRecord is what a lesson's <!-- expect --> block holds: nothing, or
// for a lesson whose starter draws, the starter's frame section
// (withTourFrame), which the page draws as the lesson's picture until the
// reader presses its Run.
func lessonRecord(t *testing.T, page string, b doctest.Block) string {
	t.Helper()
	screen := tourpackages.Screen()
	src, err := tourpackages.Source(page, b.Code)
	if err != nil {
		t.Fatalf("the tour does not load a lesson's starter:\n%s\n\nerror:\n%s", b.Code, err)
	}
	p, _, err := vmhost.LoadMarked(src, t.TempDir(), vmhost.WithErrorOutput(io.Discard), vmhost.WithDisplay(screen))
	if err != nil {
		t.Fatalf("a lesson's starter compiles:\n%s\n\nerror:\n%s", b.Code, err)
	}
	if !p.Uses(vmhost.ClassDisplay, false) {
		return ""
	}
	if err := p.Run(context.Background(), io.Discard, nil, false); err != nil {
		t.Fatalf("a lesson's starter that draws runs on its picture's Run, and this one stops:\n%s\n\nerror: %s", b.Code, vmhost.FormatFailure(err))
	}
	return withTourFrame(t, b, p, screen, "")
}

// checkTestWritingLesson holds a lesson whose reader writes the tests. The
// starter and the solution share the code before the first `test` line, the
// part the reader leaves alone. The starter's tests pass on that code and on
// the bug alike, so a first Check is not already done; the solution's pass
// on the code and fail on the bug, so Check accepts them.
func checkTestWritingLesson(t *testing.T, page string, b doctest.Block, solution, bug *doctest.Block) {
	t.Helper()
	if solution == nil {
		t.Fatalf("a lesson block is followed by a ```nomi-solution fence, its starter solved:\n%s", b.Code)
	}
	if lessonTests(bug.Code) != "" {
		t.Fatalf("a ```nomi-bug fence holds the lesson's code with a mistake, and no tests; the reader's take their place:\n%s", bug.Code)
	}
	code := lessonCode(b.Code)
	if got := lessonCode(solution.Code); got != code {
		t.Fatalf("in a lesson whose reader writes the tests, the solution keeps the starter's code before the first test; the starter's:\n%s\n\nthe solution's:\n%s", code, got)
	}
	for _, c := range []struct {
		what, tests string
		failOnBug   bool
	}{
		{"starter", lessonTests(b.Code), false},
		{"solution", lessonTests(solution.Code), true},
	} {
		if c.tests == "" {
			t.Fatalf("the %s holds at least one test, the shape the reader's take:\n%s", c.what, b.Code)
		}
		failed, total, msg := lessonRun(t, page, code+c.tests)
		if msg != "" || failed != 0 {
			t.Fatalf("the %s's tests pass on the lesson's code; %d of %d failed:\n%s%s\n\n%s", c.what, failed, total, code, c.tests, msg)
		}
		failed, total, msg = lessonRun(t, page, bug.Code+"\n\n"+c.tests)
		if msg != "" {
			t.Fatalf("the %s's tests compile against the bug:\n%s\n\nerror:\n%s", c.what, bug.Code, msg)
		}
		if c.failOnBug && failed == 0 {
			t.Fatalf("the solution's tests catch the bug, failing at least one of %d on it:\n%s", total, bug.Code)
		}
		if !c.failOnBug && failed != 0 {
			t.Fatalf("the starter's tests pass on the bug, or the lesson is done before the reader writes a test; %d of %d failed on it", failed, total)
		}
	}
}

// A lesson whose starter is a game is checked by its tests alone, as the
// page's Check runs it, and records the starter's first frame, which the
// page draws as its picture until the reader presses Run.
func TestTourDoctest_ADrawingLessonRecordsItsFirstFrame(t *testing.T) {
	game := func(update string) string {
		return "import play.{self, Input, Picture}\n\nstruct Ship\n    x: Int\nend\n\n" +
			update + "end\n\n" +
			"fn view(ship: Ship) -> Picture\n    play.text(\"🚀\") |> play.move(ship.x, -100)\nend\n\n" +
			"fn main()\n    play.game(Ship{x: 0}, update, view)\nend\n\n" +
			"test \"holding the right arrow moves the ship right\"\n    assert update(Ship{x: 0}, {..play.idle, right: True}).x == 4\nend"
	}
	page := "```nomi-run lesson\n" + game("fn update(ship: Ship, Input) -> Ship\n    ship\n") + "\n```\n\n" +
		"```nomi-solution\n" + game("fn update(ship: Ship, input: Input) -> Ship\n    if input.right then {..ship, x: ship.x + 4} else ship\n") + "\n```\n"
	blocks := doctest.ExtractBlocks(page, "nomi-run")
	if len(blocks) != 1 {
		t.Fatalf("%d blocks", len(blocks))
	}
	// A lesson is one file, so one that imports play is on a page of the
	// beginners' book, whose blocks get the packages they import.
	got, goal := checkTourLesson(t, bookLessonPage, blocks[0], lessonSolution(page, blocks[0]), lessonBug(page, blocks[0]))
	want := doctest.WithFrame("", `Save
Move{x: 0, y: -100}
Text{words: "🚀", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Restore
`)
	if got != want || goal != "" {
		t.Errorf("the lesson records\n%s\nand its solution\n%s\nwant\n%s\nand nothing", got, goal, want)
	}
}

// bookLessonPage is the page the lessons these tests make are on: one of
// the beginners' book, whose one-file blocks get the packages they import
// (tourpackages.Source).
const bookLessonPage = "book/a-lesson.md"

// goalPage is a page holding a goal lesson whose starter draws a circle of
// starter and whose solution draws one of solution, and after them more.
func goalPage(starter, solution, more string) string {
	file := func(radius string) string {
		return "import play\n\nfn main()\n    play.circle(" + radius + ") |> play.show()\nend"
	}
	return "```nomi-run lesson\n" + file(starter) + "\n```\n\n```nomi-solution\n" + file(solution) + "\n```\n" + more
}

// A goal lesson, one with no test block, records its starter's first frame
// as a lesson that draws does, and its solution's as the goal.
func TestTourDoctest_AGoalLessonRecordsItsGoal(t *testing.T) {
	page := goalPage("30", "100", "")
	blocks := doctest.ExtractBlocks(page, "nomi-run")
	if len(blocks) != 1 {
		t.Fatalf("%d blocks", len(blocks))
	}
	record, goal := checkTourLesson(t, bookLessonPage, blocks[0], lessonSolution(page, blocks[0]), lessonBug(page, blocks[0]))
	circle := func(r string) string {
		return "Circle{radius: " + r + ", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}\n"
	}
	if want := doctest.WithFrame("", circle("30")); record != want {
		t.Errorf("the lesson records\n%s\nwant\n%s", record, want)
	}
	if want := doctest.WithFrame("", circle("100")); goal != want {
		t.Errorf("the lesson's goal is\n%s\nwant\n%s", goal, want)
	}
}

// A goal lesson is refused when its starter already draws the goal, when
// it has a ```nomi-bug fence, whose tests it would have none of, and when
// its solution draws nothing or does not compile, so has no goal.
func TestTourDoctest_AGoalLessonIsRefused(t *testing.T) {
	for _, c := range []struct {
		name, page, want string
	}{
		{"its starter already matches", goalPage("30", "30", ""),
			"a goal lesson's starter already draws the goal, so the lesson is done before the reader starts"},
		{"it has a planted bug", goalPage("30", "100", "\n```nomi-bug\nimport play\n```\n"),
			"a goal lesson, one with no test block, compares pictures and runs no tests, so it has no ```nomi-bug fence"},
		{"its solution draws nothing", "```nomi-run lesson\nimport play\n\nfn main()\n    play.circle(30) |> play.show()\nend\n```\n\n" +
			"```nomi-solution\nimport play\n\nfn main()\n    _ = play.circle(30)\nend\n```\n",
			"a goal lesson's solution compiles and draws its goal, and this one draws nothing"},
		{"its solution does not compile", goalPage("30", "\"big\"", ""),
			"a goal lesson's solution compiles and draws its goal, and this one does not compile:\n"},
	} {
		blocks := doctest.ExtractBlocks(c.page, "nomi-run")
		if len(blocks) != 1 {
			t.Fatalf("%s: %d blocks", c.name, len(blocks))
		}
		b := blocks[0]
		_, refusal := goalLesson(t, bookLessonPage, b, lessonSolution(c.page, b), lessonBug(c.page, b))
		if refusal == "" {
			t.Errorf("%s: the lesson is admitted", c.name)
		} else if !strings.HasPrefix(refusal, c.want) {
			t.Errorf("%s: refused with %q, want %q", c.name, refusal, c.want)
		}
	}
}

// lessonCode is the part of a lesson's file before its first `test` block.
func lessonCode(code string) string {
	return strings.TrimSuffix(code, lessonTests(code))
}

// lessonTests is the part of a lesson's file from its first `test` block
// on.
func lessonTests(code string) string {
	lines := strings.Split(code, "\n")
	for i, line := range lines {
		if strings.HasPrefix(line, "test ") {
			return strings.Join(lines[i:], "\n")
		}
	}
	return ""
}

// lessonRun loads a lesson's file and runs it as the page's Check does, its
// main and then its tests, answering how many cases failed and how many
// ran, or the compile error. A file that draws runs its tests alone, as
// Check runs it (cmd/nomi-wasm's nomiRun, tests only).
func lessonRun(t *testing.T, page, code string) (failed, total int, msg string) {
	t.Helper()
	var errOut bytes.Buffer
	// The packages the tour links that it names, attached as the page
	// attaches them (tourpackages.Source).
	src, err := tourpackages.Source(page, code)
	if err != nil {
		return 0, 0, err.Error()
	}
	p, hasTests, err := vmhost.LoadMarked(src, t.TempDir(), vmhost.WithErrorOutput(&errOut))
	if err != nil {
		return 0, 0, err.Error()
	}
	if !hasTests {
		return 0, 0, "the file declares no tests"
	}
	if !p.Uses(vmhost.ClassDisplay, false) {
		if err := p.Run(context.Background(), &errOut, nil, false); err != nil {
			return 0, 0, vmhost.FormatFailure(err)
		}
	}
	var out bytes.Buffer
	for _, c := range p.Cases(&out, vmhost.TestOptions{}) {
		if c.Blocked != nil {
			t.Fatalf("a lesson's test %q is blocked on the VM:\n%s", c.Name, strings.Join(c.Blocked, "\n"))
		}
		total += c.Cases
		failed += c.FailedCases
	}
	return failed, total, ""
}

// lessonSolution is the ```nomi-solution fence that follows a lesson block
// in its page: the first one after the block's line.
func lessonSolution(page string, b doctest.Block) *doctest.Block {
	return lessonFence(page, b, "nomi-solution")
}

// lessonBug is the ```nomi-bug fence that follows a lesson block before the
// next lesson block, or nil.
func lessonBug(page string, b doctest.Block) *doctest.Block {
	bug := lessonFence(page, b, "nomi-bug")
	if bug == nil {
		return nil
	}
	for _, other := range doctest.ExtractBlocks(page, "nomi-run") {
		if other.HasInfo(doctest.InfoLesson) && other.Line > b.Line && other.Line < bug.Line {
			return nil
		}
	}
	return bug
}

func lessonFence(page string, b doctest.Block, lang string) *doctest.Block {
	for _, s := range doctest.ExtractBlocks(page, lang) {
		if s.Line > b.Line {
			return &s
		}
	}
	return nil
}
