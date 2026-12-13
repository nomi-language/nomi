package vmhost_test

import (
	"bytes"
	"context"
	"fmt"
	"io"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/doctest"
	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/internal/tourpackages"
	"github.com/nomi-language/nomi/internal/virtualproject"
	"github.com/nomi-language/nomi/vmhost"
)

// checkTourLesson holds a ```nomi-run lesson block, a task the reader
// finishes, to its purpose. The block is one file, or several in the
// `// FILE:` form, followed by a ```nomi-solution fence holding the same
// files solved (lessonRefusal), and the lesson is one of two kinds, by
// whether its starter holds a `test` block:
//
//   - A lesson with tests: the starter compiles and fails at least one of
//     its tests, the solution passes every test, and the solution changes
//     one side of the file that holds the tests (lessonTestFile): the code,
//     under the starter's tests, so the reader's checks are the ones the
//     solution was proved against, or the tests, over the starter's code,
//     in a lesson whose mistake is in a test. A
//     lesson followed by a ```nomi-bug fence is one where the reader writes
//     the tests: the fence is the lesson's files with a mistake planted in
//     their code, and Check runs the reader's tests on the lesson's code and
//     then on the bug in its place (tour-client.mjs, lessonOf). It is held
//     by checkTestWritingLesson.
//   - A goal lesson, with none: the starter and the solution each compile
//     and draw, and the starter does not already draw the goal. The
//     solution's first frame is the goal, which the page shows beside the
//     reader's picture, and when the solution's picture moves, its frame at
//     a later tick is part of the goal too (stdcanvas.Watch). The picture's
//     Run compares the reader's frames with them (stdcanvas.CompareSeen),
//     so the starter differs from the solution in its first frame or in
//     its later one. It has no ```nomi-bug fence. It is held by goalLesson.
//
// It answers what the lesson's <!-- expect --> block holds (lessonRecord):
// the page shows no output until the reader runs it, so a lesson has
// none, unless its starter draws. It answers too what the solution's
// <!-- expect --> block holds: for a goal lesson the goal's frame section,
// and for a lesson with tests nothing.
func checkTourLesson(t *testing.T, b doctest.Block, solution, bug *doctest.Block) (record, goal string) {
	t.Helper()
	if refusal := lessonRefusal(b, solution, bug); refusal != "" {
		t.Fatalf("%s:\n%s", refusal, b.Code)
	}
	if lessonTests(b.Code) == "" {
		goal, refusal := goalLesson(t, b, solution, bug)
		if refusal != "" {
			t.Fatalf("%s:\n%s", refusal, b.Code)
		}
		return lessonRecord(t, b), goal
	}
	if bug != nil {
		checkTestWritingLesson(t, b, solution, bug)
		return lessonRecord(t, b), ""
	}
	failed, total, msg := lessonRun(t, b.Code)
	if msg != "" {
		t.Fatalf("a lesson's starter compiles, so the reader's first Check shows a test failing, not an error:\n%s\n\nerror:\n%s", b.Code, msg)
	}
	if failed == 0 {
		t.Fatalf("a lesson's starter fails at least one of its %d tests, or the lesson is already done:\n%s", total, b.Code)
	}
	failed, total, msg = lessonRun(t, solution.Code)
	if msg != "" {
		t.Fatalf("a lesson's solution compiles:\n%s\n\nerror:\n%s", solution.Code, msg)
	}
	if failed != 0 {
		t.Fatalf("a lesson's solution passes all its tests; %d of %d failed:\n%s", failed, total, solution.Code)
	}
	return lessonRecord(t, b), ""
}

// lessonRefusal answers why a lesson block b, followed by its solution and
// its bug (nil for none), is refused before anything runs, or "". The
// solution holds the starter's files in the same order and differs from it
// only in its Nomi files, since the page shows it as tabs like the
// lesson's own; so does the bug, whose files the page runs the reader's
// tests in. In a lesson with tests and no bug, the solution holds the
// starter's tests unchanged, or other tests over the starter's code
// unchanged: the mistake the reader fixes is in the code or in a test.
func lessonRefusal(b doctest.Block, solution, bug *doctest.Block) string {
	if solution == nil {
		return "a lesson block is followed by a ```nomi-solution fence, its starter solved"
	}
	if refusal := sameLessonFiles(b.Code, solution.Code, "lesson", "```nomi-solution"); refusal != "" {
		return refusal
	}
	if bug != nil {
		if refusal := sameLessonFiles(b.Code, bug.Code, "lesson", "```nomi-bug"); refusal != "" {
			return refusal
		}
	}
	if tests := lessonTests(b.Code); tests != "" && bug == nil {
		if got := lessonTests(solution.Code); got != tests && lessonCode(solution.Code) != lessonCode(b.Code) {
			return "a lesson's solution changes the starter's code or its tests, not both; the starter's tests:\n" + tests + "\n\nthe solution's:\n" + got
		}
	}
	return ""
}

// sameLessonFiles answers why other, a fence after a block whose code is
// starter, does not hold the starter's files in the same order, differing
// from them only in Nomi files, or "". of names the block in the answer:
// "lesson", or "build block" for a step's fence.
func sameLessonFiles(starter, other, of, fence string) string {
	want, got := lessonFiles(starter), lessonFiles(other)
	if !slices.Equal(lessonFileNames(want), lessonFileNames(got)) {
		return "a " + of + "'s " + fence + " fence holds the " + of + "'s files in the same order; the " + of + " holds " +
			describeLessonFiles(want) + ", the fence " + describeLessonFiles(got)
	}
	for i, f := range want {
		if !f.isNomi() && f.body != got[i].body {
			return "a " + of + "'s " + fence + " fence differs from the " + of + " only in its Nomi files, and its " + f.name + " is another"
		}
	}
	return ""
}

// goalLesson holds a goal lesson (checkTourLesson) and answers its goal,
// the frame section its solution's <!-- expect --> block holds, or why the
// lesson is refused.
func goalLesson(t *testing.T, b doctest.Block, solution, bug *doctest.Block) (goal, refusal string) {
	t.Helper()
	if bug != nil {
		return "", "a goal lesson, one with no test block, compares pictures and runs no tests, so it has no ```nomi-bug fence"
	}
	if lessonTests(solution.Code) != "" {
		return "", "a goal lesson's solution is its starter solved, with no test block either"
	}
	starter, msg := lessonSeen(t, b.Code)
	if msg != "" {
		return "", "a goal lesson's starter compiles and draws, and this one " + msg
	}
	want, msg := lessonSeen(t, solution.Code)
	if msg != "" {
		return "", "a goal lesson's solution compiles and draws its goal, and this one " + msg
	}
	// The goal holds a later frame when the solution is still running at
	// that tick, whether or not its picture has changed by then: the page
	// lets the reader play such a goal, and a starter that starts there and
	// then goes wrong differs from it.
	later := ""
	if want.Later != nil {
		later = want.Later.Text()
	}
	if same, _, _ := stdcanvas.CompareSeen(want, starter); same {
		return "", "a goal lesson's starter already draws the goal, so the lesson is done before the reader starts"
	}
	return doctest.WithFrame("", want.First.Text(), later, "", false), ""
}

// lessonSeen runs a goal lesson's files as cmd/nomi-wasm's nomiRun runs
// them in mode "frame", its main on the screen of every recorded tour run
// (stdcanvas.TourScreen) watched to its last tick, and answers what it
// showed, which the page's Run compares, or what keeps it from drawing.
func lessonSeen(t *testing.T, code string) (seen stdcanvas.Seen, msg string) {
	t.Helper()
	screen := stdcanvas.NewWatch(stdcanvas.TourScreen(), stdcanvas.TourTicks)
	src, err := tourpackages.Source(code)
	if err != nil {
		return seen, "is not loaded by the tour:\n" + err.Error()
	}
	p, _, err := vmhost.LoadMarked(src, t.TempDir(), vmhost.WithErrorOutput(io.Discard), vmhost.WithDisplay(screen))
	if err == nil {
		err = p.LoadTests()
	}
	if err != nil {
		return seen, "does not compile:\n" + err.Error()
	}
	if err := p.Run(context.Background(), io.Discard, nil, false); err != nil {
		return seen, "stops: " + vmhost.FormatFailure(err)
	}
	seen, drew := screen.Seen()
	if !drew {
		return seen, "draws nothing"
	}
	return seen, ""
}

// lessonRecord is what a lesson's <!-- expect --> block holds: nothing, or
// for a lesson whose starter draws, the starter's frame section
// (withTourFrame), which the page draws as the lesson's picture until the
// reader presses its button.
func lessonRecord(t *testing.T, b doctest.Block) string {
	t.Helper()
	rec := stdcanvas.TourScreen()
	screen := stdcanvas.NewWatch(rec, stdcanvas.TourTicks)
	src, err := tourpackages.Source(b.Code)
	if err != nil {
		t.Fatalf("the tour does not load a lesson's starter:\n%s\n\nerror:\n%s", b.Code, err)
	}
	p, _, err := vmhost.LoadMarked(src, t.TempDir(), vmhost.WithErrorOutput(io.Discard), vmhost.WithDisplay(screen))
	if err == nil {
		err = p.LoadTests()
	}
	if err != nil {
		t.Fatalf("a lesson's starter compiles:\n%s\n\nerror:\n%s", b.Code, err)
	}
	if !p.Uses(vmhost.ClassDisplay, false) {
		return ""
	}
	if err := p.Run(context.Background(), io.Discard, nil, false); err != nil {
		t.Fatalf("a lesson's starter that draws runs on its picture's Run, and this one stops:\n%s\n\nerror: %s", b.Code, vmhost.FormatFailure(err))
	}
	return withTourFrame(t, b, p, rec, screen, "")
}

// checkTestWritingLesson holds a lesson whose reader writes the tests. The
// starter and the solution share everything but the tests, from the first
// `test` line of the file that holds them on: the code the reader leaves
// alone. The starter's tests pass on that code and on the bug alike, so a
// first Check is not already done; the solution's pass on the code and
// fail on the bug, so Check accepts them.
func checkTestWritingLesson(t *testing.T, b doctest.Block, solution, bug *doctest.Block) {
	t.Helper()
	if lessonTests(bug.Code) != "" {
		t.Fatalf("a ```nomi-bug fence holds the lesson's code with a mistake, and no tests; the reader's take their place:\n%s", bug.Code)
	}
	file := lessonTestFile(lessonFiles(b.Code))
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
		tested := withLessonTests(code, file, c.tests)
		failed, total, msg := lessonRun(t, tested)
		if msg != "" || failed != 0 {
			t.Fatalf("the %s's tests pass on the lesson's code; %d of %d failed:\n%s\n\n%s", c.what, failed, total, tested, msg)
		}
		failed, total, msg = lessonRun(t, withLessonTests(bug.Code, file, c.tests))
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

// lessonFile is one file of a lesson's block or fence: the line that
// opens its section ("" for a block of one file, which has none), its
// name, and its text without the blank lines around it.
type lessonFile struct {
	marker, name, body string
}

func (f lessonFile) isNomi() bool { return f.marker == "" || strings.HasSuffix(f.name, ".nomi") }

// lessonFiles is code's files in order.
func lessonFiles(code string) []lessonFile {
	var files []lessonFile
	cur := lessonFile{}
	var lines []string
	flush := func() {
		if cur.marker != "" || len(lines) > 0 {
			cur.body = strings.Trim(strings.Join(lines, "\n"), "\n")
			files = append(files, cur)
		}
	}
	for _, line := range strings.Split(code, "\n") {
		if name, _, ok := virtualproject.Marker(line); ok {
			flush()
			cur, lines = lessonFile{marker: line, name: name}, nil
			continue
		}
		lines = append(lines, line)
	}
	flush()
	return files
}

// stitchLesson is files as one block's source again.
func stitchLesson(files []lessonFile) string {
	if len(files) == 1 && files[0].marker == "" {
		return files[0].body
	}
	parts := make([]string, len(files))
	for i, f := range files {
		parts[i] = f.marker + "\n" + f.body
	}
	return strings.Join(parts, "\n\n")
}

func lessonFileNames(files []lessonFile) []string {
	names := make([]string, len(files))
	for i, f := range files {
		names[i] = f.name
	}
	return names
}

// describeLessonFiles names files for a refusal: "one file" for a block
// with no `// FILE:` line, else the files in order.
func describeLessonFiles(files []lessonFile) string {
	if len(files) == 1 && files[0].marker == "" {
		return "one file"
	}
	return strings.Join(lessonFileNames(files), ", ")
}

// lessonTestFile is the index of the file of files that holds a lesson's
// tests, its first Nomi file with a `test` line, or -1.
func lessonTestFile(files []lessonFile) int {
	return slices.IndexFunc(files, func(f lessonFile) bool { return f.isNomi() && testsOf(f.body) != "" })
}

// lessonTests is the tests of a lesson's file that holds them, from its
// first `test` line on, or "".
func lessonTests(code string) string {
	files := lessonFiles(code)
	if i := lessonTestFile(files); i >= 0 {
		return testsOf(files[i].body)
	}
	return ""
}

// lessonCode is a lesson's files with the tests of the file that holds
// them left out.
func lessonCode(code string) string {
	files := lessonFiles(code)
	if i := lessonTestFile(files); i >= 0 {
		files[i].body = strings.TrimRight(strings.TrimSuffix(files[i].body, testsOf(files[i].body)), "\n")
	}
	return stitchLesson(files)
}

// withLessonTests is code, a lesson's files, with tests after the code of
// its file at index file, as the page runs the reader's tests on the bug.
func withLessonTests(code string, file int, tests string) string {
	files := lessonFiles(code)
	files[file].body += "\n\n" + tests
	return stitchLesson(files)
}

// testsOf is the part of a file from its first `test` line on.
func testsOf(body string) string {
	lines := strings.Split(body, "\n")
	for i, line := range lines {
		if strings.HasPrefix(line, "test ") {
			return strings.Join(lines[i:], "\n")
		}
	}
	return ""
}

// lessonRun loads a lesson's files and runs them as the page's Check does,
// main and then the tests, answering how many cases failed and how many
// ran, or the compile error. A program that draws runs its tests alone, as
// Check runs it (cmd/nomi-wasm's nomiRun, tests only).
func lessonRun(t *testing.T, code string) (failed, total int, msg string) {
	t.Helper()
	var errOut bytes.Buffer
	// The packages the tour links that it names, attached as the page
	// attaches them (tourpackages.Source).
	src, err := tourpackages.Source(code)
	if err != nil {
		return 0, 0, err.Error()
	}
	p, hasTests, err := vmhost.LoadMarked(src, t.TempDir(), vmhost.WithErrorOutput(&errOut))
	if err == nil {
		err = p.LoadTests()
	}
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

// lessonHintRefusal answers why the ```nomi-hint fences of a lesson block
// b in its page, those after it and before the next lesson block, are
// refused, or "". A lesson has none, one or several, and the page shows
// them one at a time, in order (tour-client.mjs, lessonOf), so they are
// the fences right after the block, with no other fence among them and
// its ```nomi-solution after them, and none is empty.
func lessonHintRefusal(page string, b doctest.Block) string {
	leading := true
	for _, f := range doctest.Fences(page) {
		if f.Line <= b.Line {
			continue
		}
		if f.Lang == "nomi-run" && f.HasInfo(doctest.InfoLesson) {
			break
		}
		if f.Lang != "nomi-hint" {
			leading = false
			continue
		}
		if !leading {
			return fmt.Sprintf("a lesson's ```nomi-hint fences come together right after the lesson block, before its ```nomi-solution, and the one at line %d comes after another fence", f.Line)
		}
		if strings.TrimSpace(f.Code) == "" {
			return fmt.Sprintf("a lesson's ```nomi-hint fence holds a hint, and the one at line %d is empty", f.Line)
		}
	}
	return ""
}

func lessonFence(page string, b doctest.Block, lang string) *doctest.Block {
	for _, s := range doctest.ExtractBlocks(page, lang) {
		if s.Line > b.Line {
			return &s
		}
	}
	return nil
}

// playProject is main, a program, as a block whose nomi.toml names the
// play package: main.nomi, then nomi.toml.
func playProject(main string) string {
	return "// FILE: main.nomi\n" + main + "\n\n// FILE: nomi.toml\n" + playManifest
}

const playManifest = "[package]\nname = \"picture\"\nentry_points = [\"main\"]\n\n[dependencies]\nplay = { dir = \"tour_packages/play\" }"

// onlyLesson is the one lesson block of page, with its solution and bug.
func onlyLesson(t *testing.T, page string) (doctest.Block, *doctest.Block, *doctest.Block) {
	t.Helper()
	blocks := doctest.ExtractBlocks(page, "nomi-run")
	if len(blocks) != 1 {
		t.Fatalf("%d blocks in\n%s", len(blocks), page)
	}
	return blocks[0], lessonSolution(page, blocks[0]), lessonBug(page, blocks[0])
}

// A lesson whose starter is a game is checked by its tests alone, as the
// page's Check runs it, and records the starter's first frame, which the
// page draws as its picture until the reader presses Run. Its tests are in
// main.nomi, beside the nomi.toml that names play.
func TestTourDoctest_ADrawingLessonRecordsItsFirstFrame(t *testing.T) {
	game := func(update string) string {
		return playProject("import\n    std::picture.{self, Picture}\n    play.{self, Input}\nend\n\nstruct Ship\n    x: Float\nend\n\n" +
			update + "end\n\n" +
			"fn view(ship: Ship) -> Picture\n    picture.text(\"🚀\") |> picture.move(ship.x, -100)\nend\n\n" +
			"fn main()\n    play.game(Ship{x: 0}, update, view)\nend\n\n" +
			"test \"holding the right arrow moves the ship right\"\n    assert update(Ship{x: 0}, {..play.idle, right: True}).x == 4\nend")
	}
	page := "```nomi-run lesson\n" + game("fn update(ship: Ship, Input) -> Ship\n    ship\n") + "\n```\n\n" +
		"```nomi-solution\n" + game("fn update(ship: Ship, input: Input) -> Ship\n    if input.right then {..ship, x: ship.x + 4} else ship\n") + "\n```\n"
	b, solution, bug := onlyLesson(t, page)
	got, goal := checkTourLesson(t, b, solution, bug)
	// The game runs on, so its record holds its frame at the screen's last
	// tick too, the ship where it started with nothing held. play reads the
	// keys held, so the record says the program reads its input, though the
	// starter's own update ignores it.
	ship := `Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -100.0}
Text{words: "🚀", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
`
	want := doctest.WithFrame("", ship, ship, "", true)
	if got != want || goal != "" {
		t.Errorf("the lesson records\n%s\nand its solution\n%s\nwant\n%s\nand nothing", got, goal, want)
	}
}

// circleProgram is a program that draws a circle of radius.
func circleProgram(radius string) string {
	return "import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    picture.circle(" + radius + ") |> canvas.show()\nend"
}

// goalPage is a page holding a goal lesson whose starter draws a circle of
// starter and whose solution draws one of solution, each a single file,
// and after them more.
func goalPage(starter, solution, more string) string {
	return "```nomi-run lesson\n" + circleProgram(starter) + "\n```\n\n```nomi-solution\n" + circleProgram(solution) + "\n```\n" + more
}

// A goal lesson, one with no test block, records its starter's first frame
// as a lesson that draws does, and its solution's as the goal.
func TestTourDoctest_AGoalLessonRecordsItsGoal(t *testing.T) {
	b, solution, bug := onlyLesson(t, goalPage("30", "100", ""))
	record, goal := checkTourLesson(t, b, solution, bug)
	circle := func(r string) string {
		return "Stage{width: 400, height: 300}\nCircle{radius: " + r + ".0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\n"
	}
	if want := doctest.WithFrame("", circle("30"), "", "", false); record != want {
		t.Errorf("the lesson records\n%s\nwant\n%s", record, want)
	}
	if want := doctest.WithFrame("", circle("100"), "", "", false); goal != want {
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
		{"it has a planted bug", goalPage("30", "100", "\n```nomi-bug\n"+circleProgram("20")+"\n```\n"),
			"a goal lesson, one with no test block, compares pictures and runs no tests, so it has no ```nomi-bug fence"},
		{"its solution draws nothing", "```nomi-run lesson\n" + circleProgram("30") + "\n```\n\n" +
			"```nomi-solution\nimport std::picture\n\nfn main()\n    _ = picture.circle(30)\nend\n```\n",
			"a goal lesson's solution compiles and draws its goal, and this one draws nothing"},
		{"its solution does not compile", goalPage("30", "\"big\"", ""),
			"a goal lesson's solution compiles and draws its goal, and this one does not compile:\n"},
	} {
		b, solution, bug := onlyLesson(t, c.page)
		_, refusal := goalLesson(t, b, solution, bug)
		if refusal == "" {
			t.Errorf("%s: the lesson is admitted", c.name)
		} else if !strings.HasPrefix(refusal, c.want) {
			t.Errorf("%s: refused with %q, want %q", c.name, refusal, c.want)
		}
	}
}

// sliding is a goal lesson whose starter's circle moves right speed units
// a tick from x -100, and whose solution's moves solved units a tick.
func sliding(speed, solved string) string {
	program := func(speed string) string {
		return "import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) * " + speed + " - 100, 0))\nend"
	}
	return "```nomi-run lesson\n" + program(speed) + "\n```\n\n```nomi-solution\n" + program(solved) + "\n```\n"
}

// A block that draws records its first frame, and an animation, a program
// still running at the recording screen's last tick, its frame there too,
// which gives its picture a time control (rehype-shiki.mjs's
// data-nomi-animates). A program that draws and returns records no later
// frame.
func TestTourDoctest_AnAnimationRecordsItsLaterFrame(t *testing.T) {
	animation := "import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) * 2 - 100, 0))\nend"
	still := "Stage{width: 400, height: 300}\nCircle{radius: 30.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\n"
	for _, c := range []struct{ name, code, want string }{
		{"a still", circleProgram("30"), doctest.WithFrame("", still, "", "", false)},
		{"an animation", animation, doctest.WithFrame("", slidAt(-100), slidAt(2*stdcanvas.TourTicks-100), "", false)},
	} {
		blocks := doctest.ExtractBlocks("```nomi-run\n"+c.code+"\n```\n", "nomi-run")
		if len(blocks) != 1 {
			t.Fatalf("%s: %d blocks", c.name, len(blocks))
		}
		if got, failure := tourBlockShown(t, blocks[0], blocks[0].Code, ""); got != c.want || failure != "" {
			t.Errorf("%s records\n%s\nfailing %q; want\n%s", c.name, got, failure, c.want)
		}
	}
}

// soundingAnimation is a program that draws a still circle and sounds
// what sounds answers for each tick.
func soundingAnimation(sounds string) string {
	return "import\n    std::canvas\n    std::duration.Duration\n    std::picture\n    std::pitch.Pitch\n    std::sound\nend\n\n" +
		"fn main()\n    low = sound.tone(Pitch\"A4\", Duration\"100ms\")\n    high = sound.tone(Pitch\"A5\", Duration\"50ms\", .Square)\n\n" +
		"    canvas.animate_with_sound(\n        sound: " + sounds + ",\n        fn _ -> picture.circle(10),\n    )\nend"
}

// A block whose program sounds records, after its frames, each sound it
// started, in order, with the tick it started at. A sound that goes on
// sounding is recorded once.
func TestTourDoctest_ASoundingProgramRecordsTheSoundsItStarted(t *testing.T) {
	code := soundingAnimation("fn tick -> if tick < 10 then [sound.at(low, 0)] else [sound.at(low, 0), sound.at(high, 10)]")
	circle := "Stage{width: 400, height: 300}\nCircle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\n"
	sounds := "tick 0: Playing{began: 0, voices: [Voice{start: 0.0, length: 0.1, source: \"sine\", hertz: 440.0, slide_to: None, volume: 1.0, gains: []}]}\n" +
		"tick 10: Playing{began: 10, voices: [Voice{start: 0.0, length: 0.05, source: \"square\", hertz: 880.0, slide_to: None, volume: 1.0, gains: []}]}\n"
	want := doctest.WithFrame("", circle, circle, sounds, false)
	blocks := doctest.ExtractBlocks("```nomi-run\n"+code+"\n```\n", "nomi-run")
	if len(blocks) != 1 {
		t.Fatalf("%d blocks", len(blocks))
	}
	got, failure := tourBlockShown(t, blocks[0], blocks[0].Code, "")
	if got != want || failure != "" {
		t.Errorf("the program records\n%s\nfailing %q; want\n%s", got, failure, want)
	}
	if !strings.Contains(got, "\n"+doctest.SoundsHeading+"\n") {
		t.Errorf("its record holds no %q line:\n%s", doctest.SoundsHeading, got)
	}
}

// A block whose program starts no sound records no sounds line, so its
// record is the frames alone.
func TestTourDoctest_ASilentProgramRecordsNoSounds(t *testing.T) {
	code := soundingAnimation("fn tick -> if tick < 0 then [sound.at(low, tick), sound.at(high, tick)] else []")
	blocks := doctest.ExtractBlocks("```nomi-run\n"+code+"\n```\n", "nomi-run")
	if len(blocks) != 1 {
		t.Fatalf("%d blocks", len(blocks))
	}
	circle := "Stage{width: 400, height: 300}\nCircle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\n"
	got, failure := tourBlockShown(t, blocks[0], blocks[0].Code, "")
	if want := doctest.WithFrame("", circle, circle, "", false); got != want || failure != "" {
		t.Errorf("the program records\n%s\nfailing %q; want\n%s", got, failure, want)
	}
	if slices.Contains(strings.Split(got, "\n"), doctest.SoundsHeading) {
		t.Errorf("a silent program's record holds a %q line:\n%s", doctest.SoundsHeading, got)
	}
}

// soundBlock is a block whose program hands its screen a 200 ms A4 square
// tone with sound.play, after the lines of main, with the std imports
// imports names besides its own.
func soundBlock(imports, main string) string {
	return "```nomi-run\nimport\n" + imports + "    std::duration.Duration\n    std::pitch.Pitch\n    std::sound\nend\n\n" +
		"fn main()\n" + main + "    sound.tone(Pitch\"A4\", Duration\"200ms\", .Square) |> sound.play()\nend\n```\n"
}

// A block whose program hands its screen a sound alone records, after its
// output, the sound section: the sound's length and its voices. It has no
// frame section, and its run passes no tick.
func TestTourDoctest_ASoundBlockRecordsItsSound(t *testing.T) {
	blocks := doctest.ExtractBlocks(soundBlock("", ""), "nomi-run")
	if len(blocks) != 1 {
		t.Fatalf("%d blocks", len(blocks))
	}
	got, failure := tourBlockShown(t, blocks[0], blocks[0].Code, "")
	want := "sound:\nseconds: 0.2\nVoice{start: 0.0, length: 0.2, source: \"square\", hertz: 440.0, slide_to: None, volume: 1.0, gains: []}\n"
	if got != want || failure != "" {
		t.Errorf("the block records\n%s\nfailing %q; want\n%s", got, failure, want)
	}
	if got != doctest.WithSound("", "seconds: 0.2\nVoice{start: 0.0, length: 0.2, source: \"square\", hertz: 440.0, slide_to: None, volume: 1.0, gains: []}\n") {
		t.Errorf("the record is not doctest.WithSound's:\n%s", got)
	}
	if slices.Contains(strings.Split(got, "\n"), doctest.FrameHeading) {
		t.Errorf("a sound block's record holds a %q line:\n%s", doctest.FrameHeading, got)
	}
}

// A block is a picture or a sound, not both: the doctest refuses a program
// that draws and hands its screen a sound, and says why.
func TestTourDoctest_ABlockThatDrawsAndPlaysASoundIsRefused(t *testing.T) {
	blocks := doctest.ExtractBlocks(soundBlock("    std::canvas\n    std::picture\n", "    canvas.show(picture.circle(10))\n"), "nomi-run")
	if len(blocks) != 1 {
		t.Fatalf("%d blocks", len(blocks))
	}
	p, _, err := vmhost.LoadMarked(blocks[0].Code, t.TempDir())
	if err != nil {
		t.Fatalf("the front end rejects the program, which draws and plays a sound: %v", err)
	}
	draws, sounds := p.Presents()
	if !draws || !sounds {
		t.Fatalf("Presents answers draws %v, sound %v for a program that does both", draws, sounds)
	}
	msg := drawErrors(blocks[0], draws, sounds, "")
	if !strings.Contains(msg, "a block is a picture or a sound, not both") {
		t.Errorf("the doctest refuses the block with %q, want it to say a block is a picture or a sound, not both", msg)
	}
}

// A block whose program reads its input ends its frame section with the
// line that says so, which gives its picture the time control's button
// alone and no grid (rehype-shiki.mjs's data-nomi-reads-input). An
// animation, built on canvas.run inside std, reads none.
func TestTourDoctest_AProgramThatReadsItsInputIsRecordedSo(t *testing.T) {
	game := "import\n    std::canvas.{self, Input}\n    std::picture\nend\n\nfn grow(radius: Float, input: Input) -> Float\n    if Set.contains?(input.keys, .Space) then radius + 1 else radius\nend\n\nfn main()\n    canvas.run(30, grow, fn radius -> picture.circle(radius))\nend"
	animation := "import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) * 2 - 100, 0))\nend"
	circle := "Stage{width: 400, height: 300}\nCircle{radius: 30.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\n"
	for _, c := range []struct{ name, code, want string }{
		{"a game", game, doctest.WithFrame("", circle, circle, "", true)},
		{"an animation", animation, doctest.WithFrame("", slidAt(-100), slidAt(2*stdcanvas.TourTicks-100), "", false)},
	} {
		blocks := doctest.ExtractBlocks("```nomi-run\n"+c.code+"\n```\n", "nomi-run")
		if len(blocks) != 1 {
			t.Fatalf("%s: %d blocks", c.name, len(blocks))
		}
		got, failure := tourBlockShown(t, blocks[0], blocks[0].Code, "")
		if got != c.want || failure != "" {
			t.Errorf("%s records\n%s\nfailing %q; want\n%s", c.name, got, failure, c.want)
		}
		if reads := strings.HasSuffix(got, "\n"+doctest.InputHeading+"\n"); reads != (c.name == "a game") {
			t.Errorf("%s: its record ends in %q: %v", c.name, doctest.InputHeading, reads)
		}
	}
}

// slidAt is the frame of sliding's circle at x.
func slidAt(x int) string {
	return fmt.Sprintf("Stage{width: 400, height: 300}\nSave\nMove{x: %d.0, y: 0.0}\nCircle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\nRestore\n", x)
}

// A goal lesson whose solution is still running at the last tick of the
// recording screen records the solution's frame at that tick as well as
// its first, and a starter that stands still where the solution starts is
// admitted: it differs from the goal a moment later. The starter runs on
// too, so its record holds its frame at that tick.
func TestTourDoctest_AGoalThatMovesRecordsItsLaterFrame(t *testing.T) {
	b, solution, bug := onlyLesson(t, sliding("0", "2"))
	record, goal := checkTourLesson(t, b, solution, bug)
	if want := doctest.WithFrame("", slidAt(-100), slidAt(-100), "", false); record != want {
		t.Errorf("the lesson records\n%s\nwant\n%s", record, want)
	}
	if want := doctest.WithFrame("", slidAt(-100), slidAt(2*stdcanvas.TourTicks-100), "", false); goal != want {
		t.Errorf("the lesson's goal is\n%s\nwant\n%s", goal, want)
	}
	_, first, later, _, draws, _ := doctest.SplitFrame(strings.Split(strings.TrimRight(goal, "\n"), "\n"))
	if !draws || strings.Join(first, "\n")+"\n" != slidAt(-100) || strings.Join(later, "\n")+"\n" != slidAt(2*stdcanvas.TourTicks-100) {
		t.Errorf("the goal reads back as %q and %q", first, later)
	}
}

// A goal lesson is refused when its starter moves as the solution does. A
// goal whose program runs on with its picture standing still records its
// later frame too, so a starter that starts there and then moves is
// admitted.
func TestTourDoctest_AMovingGoalLessonIsRefused(t *testing.T) {
	const want = "a goal lesson's starter already draws the goal, so the lesson is done before the reader starts"
	b, solution, bug := onlyLesson(t, sliding("2", "2"))
	if _, refusal := goalLesson(t, b, solution, bug); refusal != want {
		t.Errorf("its starter moves as the solution does: refused with %q, want %q", refusal, want)
	}
	b, solution, bug = onlyLesson(t, sliding("3", "0"))
	goal, refusal := goalLesson(t, b, solution, bug)
	if refusal != "" {
		t.Fatalf("its goal runs on, standing still, where its starter starts: refused with %q", refusal)
	}
	if want := doctest.WithFrame("", slidAt(-100), slidAt(-100), "", false); goal != want {
		t.Errorf("the goal is\n%s\nwant\n%s", goal, want)
	}
}

// doubleProject is a lesson of two files: main.nomi, whose double has body
// and is followed by tests, then a nomi.toml.
func doubleProject(body, tests string) string {
	code := "fn double(n: Int) -> Int\n    " + body + "\nend\n\nfn main()\n    dbg double(2)\nend"
	if tests != "" {
		code += "\n\n" + tests
	}
	return "// FILE: main.nomi\n" + code + "\n\n// FILE: nomi.toml\n[package]\nname = \"double\"\nentry_points = [\"main\"]"
}

const doubleTest = "test \"double doubles\"\n    assert double(2) == 4\nend"

// A lesson of several files is held to the same rules as one of one file,
// for each kind: with tests, with the tests the reader writes (a planted
// bug), and with a goal (TestTourDoctest_AGoalLessonRecordsItsGoal and the
// drawing lesson above are of two files too).
func TestTourDoctest_AMultiFileLessonOfEachKind(t *testing.T) {
	tested := "```nomi-run lesson\n" + doubleProject("n", doubleTest) + "\n```\n\n" +
		"```nomi-solution\n" + doubleProject("n * 2", doubleTest) + "\n```\n"
	b, solution, bug := onlyLesson(t, tested)
	if record, goal := checkTourLesson(t, b, solution, bug); record != "" || goal != "" {
		t.Errorf("a lesson with tests records %q and its solution %q; want nothing", record, goal)
	}
	if got := lessonTests(b.Code); got != doubleTest {
		t.Errorf("the lesson's tests are\n%s\nwant\n%s", got, doubleTest)
	}

	// The starter's test passes on the bug too; the solution's catches it.
	writing := "```nomi-run lesson\n" + doubleProject("n * 2", doubleTest) + "\n```\n\n" +
		"```nomi-solution\n" + doubleProject("n * 2", "test \"double\"\n    assert double(3) == 6\nend") + "\n```\n\n" +
		"```nomi-bug\n" + doubleProject("n + 2", "") + "\n```\n"
	b, solution, bug = onlyLesson(t, writing)
	if bug == nil {
		t.Fatal("the lesson's bug is not found")
	}
	if record, goal := checkTourLesson(t, b, solution, bug); record != "" || goal != "" {
		t.Errorf("a lesson whose reader writes the tests records %q and its solution %q; want nothing", record, goal)
	}
	if got, want := withLessonTests(bug.Code, 0, doubleTest), doubleProject("n + 2", doubleTest); got != want {
		t.Errorf("the reader's tests go after the bug's code in main.nomi:\n%s\nwant\n%s", got, want)
	}
}

// A lesson may have no hint, one or several, together right after its
// block; it is refused when a hint comes after another fence, its
// solution or a plain block, and when a hint is empty.
func TestTourDoctest_ALessonsHints(t *testing.T) {
	lesson := "```nomi-run lesson\n" + doubleProject("n", doubleTest) + "\n```\n\n"
	solution := "```nomi-solution\n" + doubleProject("n * 2", doubleTest) + "\n```\n\n"
	hint := func(text string) string { return "```nomi-hint\n" + text + "\n```\n\n" }
	next := "```nomi-run lesson\n" + doubleProject("n", doubleTest) + "\n```\n\n" + hint("After the next lesson.") + solution
	for _, c := range []struct {
		name, page, want string
	}{
		{"no hint", lesson + solution, ""},
		{"one hint", lesson + hint("Multiply.") + solution, ""},
		{"three hints", lesson + hint("Look at the test.") + hint("It wants twice n.") + hint("Multiply n by 2.") + solution, ""},
		{"three hints, the next lesson's after them", lesson + hint("One.") + hint("Two.") + hint("Three.") + solution + next, ""},
		{"a hint after the solution", lesson + hint("One.") + solution + hint("Two."),
			"a lesson's ```nomi-hint fences come together right after the lesson block, before its ```nomi-solution, and the one at line "},
		{"a plain block between two hints", lesson + hint("One.") + "```nomi\nfn f() -> Int\n    1\nend\n```\n\n" + hint("Two.") + solution,
			"a lesson's ```nomi-hint fences come together right after the lesson block, before its ```nomi-solution, and the one at line "},
		{"an empty hint", lesson + hint("One.") + hint("  ") + solution,
			"a lesson's ```nomi-hint fence holds a hint, and the one at line "},
	} {
		b := doctest.ExtractBlocks(c.page, "nomi-run")[0]
		got := lessonHintRefusal(c.page, b)
		if c.want == "" {
			if got != "" {
				t.Errorf("%s: refused with %q", c.name, got)
			}
			continue
		}
		if got == "" {
			t.Errorf("%s: the lesson is admitted", c.name)
		} else if !strings.HasPrefix(got, c.want) {
			t.Errorf("%s: refused with\n%s\nwant\n%s", c.name, got, c.want)
		}
	}
}

// A lesson whose mistake is in a test is admitted: its solution keeps the
// starter's code and holds other tests, which pass.
func TestTourDoctest_ALessonMayFixATest(t *testing.T) {
	wrong := "test \"double doubles\"\n    assert double(2) == 5\nend"
	page := "```nomi-run lesson\n" + doubleProject("n * 2", wrong) + "\n```\n\n```nomi-solution\n" + doubleProject("n * 2", doubleTest) + "\n```\n"
	b, solution, bug := onlyLesson(t, page)
	if refusal := lessonRefusal(b, solution, bug); refusal != "" {
		t.Fatalf("the lesson is refused: %s", refusal)
	}
	checkTourLesson(t, b, solution, bug)
}

// A lesson is refused when its solution or its bug holds other files than
// the lesson, or the same in another order, or differs in a file that is
// not Nomi, and when the solution changes both the code and the tests.
func TestTourDoctest_AMultiFileLessonIsRefused(t *testing.T) {
	lesson := doubleProject("n", doubleTest)
	solved := doubleProject("n * 2", doubleTest)
	reordered := "// FILE: nomi.toml\n[package]\nname = \"double\"\nentry_points = [\"main\"]\n\n// FILE: main.nomi\nfn double(n: Int) -> Int\n    n * 2\nend\n\nfn main()\n    dbg double(2)\nend\n\n" + doubleTest
	for _, c := range []struct {
		name, page, want string
	}{
		{"its solution is one file", "```nomi-run lesson\n" + lesson + "\n```\n\n```nomi-solution\nfn double(n: Int) -> Int\n    n * 2\nend\n```\n",
			"a lesson's ```nomi-solution fence holds the lesson's files in the same order; the lesson holds main.nomi, nomi.toml, the fence one file"},
		{"its solution's files are in another order", "```nomi-run lesson\n" + lesson + "\n```\n\n```nomi-solution\n" + reordered + "\n```\n",
			"a lesson's ```nomi-solution fence holds the lesson's files in the same order; the lesson holds main.nomi, nomi.toml, the fence nomi.toml, main.nomi"},
		{"its solution's nomi.toml is another", "```nomi-run lesson\n" + lesson + "\n```\n\n```nomi-solution\n" + strings.Replace(solved, "name = \"double\"", "name = \"twice\"", 1) + "\n```\n",
			"a lesson's ```nomi-solution fence differs from the lesson only in its Nomi files, and its nomi.toml is another"},
		{"its bug has a file the lesson lacks", "```nomi-run lesson\n" + doubleProject("n * 2", doubleTest) + "\n```\n\n```nomi-solution\n" + solved + "\n```\n\n```nomi-bug\n" + doubleProject("n + 2", "") + "\n\n// FILE: notes.txt\nhi\n```\n",
			"a lesson's ```nomi-bug fence holds the lesson's files in the same order; the lesson holds main.nomi, nomi.toml, the fence main.nomi, nomi.toml, notes.txt"},
		{"its solution's tests are others", "```nomi-run lesson\n" + lesson + "\n```\n\n```nomi-solution\n" + doubleProject("n * 2", "test \"double\"\n    assert double(1) == 2\nend") + "\n```\n",
			"a lesson's solution changes the starter's code or its tests, not both"},
	} {
		b, solution, bug := onlyLesson(t, c.page)
		refusal := lessonRefusal(b, solution, bug)
		if refusal == "" {
			t.Errorf("%s: the lesson is admitted", c.name)
		} else if !strings.HasPrefix(refusal, c.want) {
			t.Errorf("%s: refused with\n%s\nwant\n%s", c.name, refusal, c.want)
		}
	}
}
