package vmhost_test

import (
	"bytes"
	"context"
	"fmt"
	"github.com/nomi-language/nomi/internal/doctest"
	"github.com/nomi-language/nomi/internal/highlight"
	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/internal/tourpackages"
	"github.com/nomi-language/nomi/internal/virtualproject"
	"github.com/nomi-language/nomi/vmhost"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"testing"
)

// TestTourDoctests runs every ```nomi-run block in tour/*.md on the VM,
// through the same nomi/vmhost path the playground's nomiRun takes, and
// asserts ordinary program output against
// hidden `<!-- expect ... -->` blocks. If a block contains tests, those tests
// are executed too and must pass. A block whose run stops (a `todo`
// reached, a trap, an `Err` from main) must be a ```nomi-run error block,
// which fails on purpose: it must fail to compile, or compile and stop while
// it runs, and its expect block holds what the tour shows (the compile
// error, or the output then the failure: doctest.Shown). A ```nomi-run no-run
// block must compile and is not run. A `read-only:<glob>` word marks data
// files the run must not read, and the run must read every data file not
// marked (checkTourReads). A ```nomi-run predict block runs as any other
// and needs the expect block its page reveals (predictErrors). A
// ```nomi-run build block carries none of the words that show a block
// another way (buildErrors). An `<!-- edit here -->` line comes only after
// one, and a ```nomi-step fence, the build block's program after that
// step, may follow it (editHereErrors). A build block with no such line is
// a whole program the page shows collapsed. A
// ```nomi-run frame block declares a `fn main` (frameErrors). Any other
// info word fails. Plain
// ```nomi blocks are highlighted-only snippets.
// Content lives in the Astro Starlight site at tour/src/content/docs/.
//
// A test case the VM cannot run fails the block. A block whose nomi.toml
// names a package the tour links (`sqlite = { dir =
// "tour_packages/sqlite" }`) runs with the package's files there, as the
// page runs it, and a block that imports one with no such entry fails,
// with the lines to add (tourpackages.Source). A block that draws runs on a
// recording screen, and its expect block ends with the first frame it drew,
// and for an animation its frame at the screen's last tick (withTourFrame),
// its output being what it wrote at tick 0 (firstTick). A block whose
// program hands its screen a sound alone ends with that sound instead
// (withTourFrame). A ```nomi-run lesson block is held by checkTourLesson,
// its hints by lessonHintRefusal,
// and a goal lesson's ```nomi-solution fence is followed by an expect
// block holding its goal, written by the same regeneration.
func TestTourDoctests(t *testing.T) {
	root := filepath.Clean("../tour/src/content/docs")
	var chapters []string
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if !d.IsDir() && (strings.HasSuffix(path, ".md") || strings.HasSuffix(path, ".mdx")) && filepath.Base(path) != "cheat-sheet.md" {
			chapters = append(chapters, path)
		}
		return nil
	})
	if err != nil {
		t.Fatalf("walk tour content: %v", err)
	}
	// The cheat sheet's page is nomi-docgen's copy of docs/cheatsheet.md,
	// which TestCheatSheetPageIsCurrent holds it to, so its blocks run here
	// from the source, once, and a regeneration rewrites the source's expect
	// blocks; the page follows when nomi-docgen -llms runs again.
	chapters = append(chapters, filepath.Clean("../docs/cheatsheet.md"))

	// NOMI_REGENERATE_EXPECTATIONS=1 writes each ordinary block's expect
	// block from its run, its tests' report included.
	regenerate := os.Getenv("NOMI_REGENERATE_EXPECTATIONS") == "1"
	shownAt := map[string][]tourShown{}
	defer func() {
		for chapter, shown := range shownAt {
			if err := rewriteTourExpects(chapter, shown); err != nil {
				t.Errorf("rewrite %s: %v", chapter, err)
			}
		}
	}()

	runnable := 0
	for _, chapter := range chapters {
		data, err := os.ReadFile(chapter)
		if err != nil {
			t.Fatalf("read %s: %v", chapter, err)
		}
		for _, msg := range editHereErrors(string(data), func(code string) string { return tourCompileError(t, code) }) {
			t.Errorf("%s: %s", filepath.Base(chapter), msg)
		}
		for _, b := range doctest.ExtractBlocks(string(data), "nomi-run") {
			b := b
			name := fmt.Sprintf("%s:'L%d", filepath.Base(chapter), b.Line)
			if unknown := b.UnknownInfo(); len(unknown) > 0 {
				t.Errorf("%s: ```nomi-run carries %q; the words a tour block may carry are %q",
					name, unknown, doctest.InfoWords())
				continue
			}
			if msg := readOnlyGlobErrors(b); msg != "" {
				t.Errorf("%s: %s", name, msg)
				continue
			}
			// A block runs nothing when its page loads: the page shows
			// its expect block as the recorded output until the reader
			// edits it, or presses a manual block's Run button
			// (rehype-shiki.mjs, tour-client.mjs). One with no expect
			// block shows "(no output)", which the run below holds to.
			if b.HasInfo(doctest.InfoManual) && b.Expected == nil {
				t.Errorf("%s: a manual block's page shows its <!-- expect ... --> block until the reader runs it, so it needs one:\n%s", name, b.Code)
				continue
			}
			if msg := predictErrors(b); msg != "" {
				t.Errorf("%s: %s:\n%s", name, msg, b.Code)
				continue
			}
			if msg := buildErrors(b); msg != "" {
				t.Errorf("%s: %s:\n%s", name, msg, b.Code)
				continue
			}
			if msg := frameErrors(b); msg != "" {
				t.Errorf("%s: %s:\n%s", name, msg, b.Code)
				continue
			}
			if tools := b.Tools(); len(tools) > 0 {
				t.Run(name, func(t *testing.T) {
					if shown, ok := checkTourToolBlock(t, b, tools); ok {
						if regenerate {
							shownAt[chapter] = append(shownAt[chapter], tourShown{Line: b.Line, Text: shown})
							return
						}
						if err := doctest.CheckOutput(b.Expected, shown); err != nil {
							t.Fatalf("the block's tools and run show something else:\n%s\n\n%s\n\nthe page shows:\n%s", b.Code, err, shown)
						}
					}
				})
				continue
			}
			if b.HasInfo(doctest.InfoLesson) {
				solution := lessonSolution(string(data), b)
				bug := lessonBug(string(data), b)
				hints := lessonHintRefusal(string(data), b)
				t.Run(name, func(t *testing.T) {
					if hints != "" {
						t.Fatalf("%s:\n%s", hints, b.Code)
					}
					record, goal := checkTourLesson(t, b, solution, bug)
					if regenerate {
						shownAt[chapter] = append(shownAt[chapter], tourShown{Line: b.Line, Text: record}, tourShown{Line: solution.Line, Text: goal})
						return
					}
					// A goal lesson's solution records the goal, which the
					// page draws beside the reader's picture; a lesson with
					// tests records nothing there.
					if goal == "" && solution.Expected != nil {
						t.Fatalf("a lesson with tests compares no pictures, so its ```nomi-solution fence has no <!-- expect ... --> block:\n%s", solution.Code)
					}
					if goal != "" && solution.Expected == nil {
						t.Fatalf("a goal lesson's ```nomi-solution fence needs a hidden <!-- expect ... --> block holding its goal, its first frame and, when it moves, its later one:\n%s\n\nit holds:\n%s", solution.Code, goal)
					}
					if err := doctest.CheckOutput(solution.Expected, goal); err != nil {
						t.Fatalf("a goal lesson's solution draws another goal than its <!-- expect --> block holds:\n%s\n\n%s", solution.Code, err)
					}
					if record == "" && b.Expected != nil {
						t.Fatalf("a lesson block shows nothing until the reader presses Check, so it has no <!-- expect ... --> block:\n%s", b.Code)
					}
					if record != "" && b.Expected == nil {
						t.Fatalf("a lesson that draws needs a hidden <!-- expect ... --> block holding its first frame, which the page draws before any run:\n%s\n\nit holds:\n%s", b.Code, record)
					}
					if err := doctest.CheckOutput(b.Expected, record); err != nil {
						t.Fatalf("a lesson's starter draws another first frame than its <!-- expect --> block holds:\n%s\n\n%s", b.Code, err)
					}
				})
				continue
			}
			if b.HasInfo(doctest.InfoError) {
				t.Run(name, func(t *testing.T) { checkTourErrorBlock(t, b) })
				continue
			}
			if b.CompilesOnly() {
				t.Run(name, func(t *testing.T) {
					if msg := tourCompileError(t, b.Code); msg != "" {
						t.Fatalf("a no-run or compile-only tour block must compile:\n%s\n\nerror:\n%s", b.Code, msg)
					}
					if b.Expected != nil {
						t.Fatalf("a no-run or compile-only tour block is never run by a doctest, so it has no <!-- expect ... --> block:\n%s", b.Code)
					}
				})
				continue
			}
			runnable++
			t.Run(name, func(t *testing.T) {
				shown, failure := tourBlockShown(t, b, b.Code, "")
				if regenerate {
					shownAt[chapter] = append(shownAt[chapter], tourShown{Line: b.Line, Text: shown})
					return
				}
				if b.Expected == nil && shown != "" {
					t.Fatalf("tour block shows output but has no hidden <!-- expect ... --> block, which the page shows before any run:\n%s\n\nthe page shows:\n%s", b.Code, shown)
				}
				if err := doctest.CheckOutput(b.Expected, shown); err != nil {
					if failure != "" {
						t.Fatalf("Run failed for tour block, and not as its <!-- expect --> block says:\n%s\n\n%s\n\nthe tour shows:\n%s", b.Code, err, shown)
					}
					t.Fatalf("tour block output mismatch:\n%s\n\n%s", b.Code, err)
				}
			})
		}
	}
	if runnable == 0 {
		t.Fatal("no runnable ```nomi-run blocks found under ../tour/src/content/docs")
	}
}

// predictErrors answers what keeps a ```nomi-run predict block from being
// one, or "": the page hides the block's recorded output or picture until
// the reader presses Show me, so the block runs as written and has a
// record to reveal. A lesson shows nothing before Check, an error block
// fails, a no-run or compile-only block has no record, and a manual block
// shows its record with a Run button; none of them is a predict block.
func predictErrors(b doctest.Block) string {
	if !b.HasInfo(doctest.InfoPredict) {
		return ""
	}
	var clash []string
	for _, w := range []string{doctest.InfoLesson, doctest.InfoError, doctest.InfoNoRun, doctest.InfoCompileOnly, doctest.InfoManual} {
		if b.HasInfo(w) {
			clash = append(clash, w)
		}
	}
	if len(clash) > 0 {
		return fmt.Sprintf("a predict block reveals what its run as written records, so it carries no %s", strings.Join(clash, " or "))
	}
	if b.Expected == nil {
		return "a predict block's page reveals its <!-- expect ... --> block when the reader presses Show me, so it needs one"
	}
	return ""
}

// A predict block combines with none of the words that change what its
// page shows before a run, and needs a record to reveal.
func TestTourDoctest_APredictBlockRevealsItsRecord(t *testing.T) {
	page := "```nomi-run predict\nfn main()\n    dbg 1\nend\n```\n<!-- expect\ndbg line 2: 1 = 1\n-->\n\n" +
		"```nomi-run predict lesson\nx\n```\n\n```nomi-run predict error manual\nx\n```\n\n" +
		"```nomi-run predict no-run\nx\n```\n\n```nomi-run predict compile-only\nx\n```\n\n" +
		"```nomi-run predict\nfn main()\nend\n```\n"
	want := []string{
		"",
		"a predict block reveals what its run as written records, so it carries no lesson",
		"a predict block reveals what its run as written records, so it carries no error or manual",
		"a predict block reveals what its run as written records, so it carries no no-run",
		"a predict block reveals what its run as written records, so it carries no compile-only",
		"a predict block's page reveals its <!-- expect ... --> block when the reader presses Show me, so it needs one",
	}
	blocks := doctest.ExtractBlocks(page, "nomi-run")
	if len(blocks) != len(want) {
		t.Fatalf("%d blocks, want %d", len(blocks), len(want))
	}
	for i, b := range blocks {
		if got := predictErrors(b); got != want[i] {
			t.Errorf("block %d (%v): %q, want %q", i, b.Info, got, want[i])
		}
	}
}

// buildErrors answers what keeps a ```nomi-run build block from being one,
// or "": its editor moves to each step of the chapter that changes it, so
// it is an editor the page shows, the reader's to change, which a lesson,
// a predict block, a compile-only block and an error block are not.
func buildErrors(b doctest.Block) string {
	if !b.HasInfo(doctest.InfoBuild) {
		return ""
	}
	var clash []string
	for _, w := range []string{doctest.InfoLesson, doctest.InfoPredict, doctest.InfoCompileOnly, doctest.InfoError} {
		if b.HasInfo(w) {
			clash = append(clash, w)
		}
	}
	if len(clash) > 0 {
		return fmt.Sprintf("a build block is the editor the reader brings to each step of a chapter, so it carries no %s", strings.Join(clash, " or "))
	}
	return ""
}

// editHereErrors answers what is wrong with a page's doctest.EditHere
// markers and their doctest.StepLang fences, one message each: a marker
// brings the editor of the nearest ```nomi-run build block above it to its
// place, so it needs one. A build block needs no marker: with none it is a
// whole program the page shows collapsed. A step fence is the program the page offers in the
// reader's place at its marker, so it follows a marker of a build block
// (stepError), and compile answers a program's compile error, or "".
func editHereErrors(page string, compile func(code string) string) []string {
	blocks, before := doctest.MarkedFences(page)
	var msgs []string
	orphan := func(line int) {
		msgs = append(msgs, fmt.Sprintf("line %d: %s brings the editor of the ```nomi-run build block above it to its place, and no build block comes before it", line, doctest.EditHere))
	}
	for _, line := range before {
		orphan(line)
	}
	var build *doctest.Block // the build block the markers belong to
	placed := map[int]bool{} // the lines of the step fences that follow a build block's marker
	for i, b := range blocks {
		if b.Lang == "nomi-run" && b.HasInfo(doctest.InfoBuild) {
			build = &blocks[i]
		}
		for _, m := range b.EditHere {
			if build == nil {
				orphan(m.Line)
				continue
			}
			if m.Step != nil {
				placed[m.Step.Line] = true
				if msg := stepError(*build, *m.Step, compile); msg != "" {
					msgs = append(msgs, fmt.Sprintf("line %d: %s", m.Step.Line, msg))
				}
			}
		}
	}
	for _, b := range blocks {
		if b.Lang == doctest.StepLang && !placed[b.Line] {
			msgs = append(msgs, fmt.Sprintf("line %d: a ```%s fence is the build block's program after a step, so it comes right after a build block's %s line, with only blank lines between", b.Line, doctest.StepLang, doctest.EditHere))
		}
	}
	return msgs
}

// stepError answers what keeps step, the doctest.StepLang fence after a
// marker of build, from being the build block's program after that step,
// or "": the page puts its files in the reader's editor, so it holds the
// build block's files in the same order, differing only in Nomi files
// (sameLessonFiles), and compiles. It is never run, so it has no expect
// block.
func stepError(build, step doctest.Block, compile func(code string) string) string {
	if refusal := sameLessonFiles(build.Code, step.Code, "build block", "```"+doctest.StepLang); refusal != "" {
		return refusal
	}
	if step.Expected != nil {
		return "a ```" + doctest.StepLang + " fence is never run, so it has no <!-- expect ... --> block"
	}
	if msg := compile(step.Code); msg != "" {
		return "a ```" + doctest.StepLang + " fence is a program the reader's editor takes, so it compiles:\n" + msg
	}
	return ""
}

// A build block is an editor the reader changes, and each of its markers
// comes after it: a page with a build block and a marker passes, and so
// does one whose build block has no marker; a marker with no build block
// above it fails, and so does a build block that is a lesson.
func TestTourDoctest_ABuildBlockHasItsMarkersAfterIt(t *testing.T) {
	const marker = "<!-- edit here -->\n"
	block := func(words string) string { return "```nomi-run " + words + "\nfn main()\nend\n```\n\n" }
	for _, c := range []struct {
		name, page string
		want       []string
	}{
		{"marked", block("build") + "Add a line.\n\n" + marker + "\nAnd another.\n\n" + marker, nil},
		{"each block its own", block("build") + marker + block("nomi") + marker + block("build frame") + "```nomi\nx\n```\n" + marker, nil},
		{"marker first", marker + "\n" + block("") + marker + "\n" + block("build") + marker, []string{
			"line 1: <!-- edit here --> brings the editor of the ```nomi-run build block above it to its place, and no build block comes before it",
			"line 8: <!-- edit here --> brings the editor of the ```nomi-run build block above it to its place, and no build block comes before it",
		}},
		{"unmarked", block("build") + "text\n\n" + block("build") + marker + block("build"), nil},
	} {
		if got := editHereErrors(c.page, func(string) string { return "" }); !slices.Equal(got, c.want) {
			t.Errorf("%s: %q, want %q\n%s", c.name, got, c.want, c.page)
		}
	}

	page := block("build") + block("build manual no-run tool:a/b read-only:x frame") + block("build lesson") + block("build predict") + block("build error compile-only")
	want := []string{
		"",
		"",
		"a build block is the editor the reader brings to each step of a chapter, so it carries no lesson",
		"a build block is the editor the reader brings to each step of a chapter, so it carries no predict",
		"a build block is the editor the reader brings to each step of a chapter, so it carries no compile-only or error",
	}
	blocks := doctest.ExtractBlocks(page, "nomi-run")
	if len(blocks) != len(want) {
		t.Fatalf("%d blocks, want %d", len(blocks), len(want))
	}
	for i, b := range blocks {
		if got := buildErrors(b); got != want[i] {
			t.Errorf("block %d (%v): %q, want %q", i, b.Info, got, want[i])
		}
	}
}

// A ```nomi-step fence comes right after a build block's marker, with only
// blank lines between, holds the build block's files in the same order,
// differing only in Nomi files, has no expect block, and compiles. Each
// page gives the messages listed, by line.
func TestTourDoctest_AStepFenceIsTheBuildBlocksProgram(t *testing.T) {
	const marker = "<!-- edit here -->\n"
	const one, bad = "fn main()\n    dbg 1\nend", "fn main()\n    dbg nope\nend"
	const toml = "[package]\nname = \"two\"\nentry_points = [\"main\"]"
	two := func(main, toml string) string {
		return "// FILE: main.nomi\n" + main + "\n\n// FILE: nomi.toml\n" + toml
	}
	build := func(code string) string { return "```nomi-run build\n" + code + "\n```\n\n" }
	step := func(code string) string { return "```nomi-step\n" + code + "\n```\n" }
	compile := func(code string) string { return tourCompileError(t, code) }
	broken := compile(bad)
	if broken == "" {
		t.Fatalf("the front end accepts this, which the case of a step that does not compile needs it to reject:\n%s", bad)
	}
	const placedNowhere = "a ```nomi-step fence is the build block's program after a step, so it comes right after a build block's <!-- edit here --> line, with only blank lines between"
	for _, c := range []struct {
		name, page string
		want       []string
	}{
		{"after its marker", build(one) + "Print two.\n\n" + marker + "\n" + step("fn main()\n    dbg 2\nend") + "\nMore.\n\n" + marker, nil},
		{"of several files", build(two(one, toml)) + marker + step(two("fn main()\n    dbg 2\nend", toml)), nil},
		{"no marker", build(one) + step(one) + marker, []string{"line 7: " + placedNowhere}},
		{"text between", build(one) + marker + "Then this.\n" + step(one), []string{"line 9: " + placedNowhere}},
		{"no build block", marker + step(one) + build(one) + marker, []string{
			"line 1: <!-- edit here --> brings the editor of the ```nomi-run build block above it to its place, and no build block comes before it",
			"line 2: " + placedNowhere,
		}},
		{"other files", build(two(one, toml)) + marker + step(one), []string{
			"line 14: a build block's ```nomi-step fence holds the build block's files in the same order; the build block holds main.nomi, nomi.toml, the fence one file",
		}},
		{"another nomi.toml", build(two(one, toml)) + marker + step(two(one, strings.Replace(toml, "two", "three", 1))), []string{
			"line 14: a build block's ```nomi-step fence differs from the build block only in its Nomi files, and its nomi.toml is another",
		}},
		{"an expect block", build(one) + marker + step(one) + "<!-- expect\ndbg line 2: 1 = 1\n-->\n", []string{
			"line 8: a ```nomi-step fence is never run, so it has no <!-- expect ... --> block",
		}},
		{"does not compile", build(one) + marker + step(bad), []string{
			"line 8: a ```nomi-step fence is a program the reader's editor takes, so it compiles:\n" + broken,
		}},
	} {
		if got := editHereErrors(c.page, compile); !slices.Equal(got, c.want) {
			t.Errorf("%s: %q, want %q\n%s", c.name, got, c.want, c.page)
		}
	}
}

// frameErrors answers what keeps a ```nomi-run frame block from being one,
// or "": the page mutes the block's frame, its imports and the first and
// last lines of its `fn main` (highlight.FrameLines), so the block's entry
// declares a `fn main`.
func frameErrors(b doctest.Block) string {
	if !b.HasInfo(doctest.InfoFrame) {
		return ""
	}
	project, err := virtualproject.FromMarkedSource(b.Code)
	if err != nil {
		return "" // the run reports a block it cannot read
	}
	if _, main := highlight.FrameLines(project.EntrySource); !main {
		return "a frame block mutes the first and last lines of its fn main, so it needs a fn main"
	}
	return ""
}

// A frame block needs a fn main, in its one file or among its files, and
// combines with the other words.
func TestTourDoctest_AFrameBlockHasAMain(t *testing.T) {
	page := "```nomi-run frame\nimport std::io\n\nfn main()\n    io.println(\"hi\")\nend\n```\n\n" +
		"```nomi-run frame predict\n// FILE: shapes.nomi\npub fn two() -> Int\n    2\nend\n\n// FILE: main.nomi\nimport shapes\n\nfn main()\n    dbg shapes.two()\nend\n```\n\n" +
		"```nomi-run frame\nfn two() -> Int\n    2\nend\n\ntest \"two\"\n    assert two() == 2\nend\n```\n\n" +
		"```nomi-run frame\n// FILE: shapes.nomi\npub fn two() -> Int\n    2\nend\n```\n"
	want := []string{
		"",
		"",
		"a frame block mutes the first and last lines of its fn main, so it needs a fn main",
		"a frame block mutes the first and last lines of its fn main, so it needs a fn main",
	}
	blocks := doctest.ExtractBlocks(page, "nomi-run")
	if len(blocks) != len(want) {
		t.Fatalf("%d blocks, want %d", len(blocks), len(want))
	}
	for i, b := range blocks {
		if got := frameErrors(b); got != want[i] {
			t.Errorf("block %d (%v): %q, want %q\n%s", i, b.Info, got, want[i], b.Code)
		}
	}
}

// tourShown is what the page shows for the block whose fence opens at line.
type tourShown struct {
	Line int
	Text string
}

// rewriteTourExpects writes each block's hidden <!-- expect ... --> block in
// chapter from what the page shows for it: it replaces the one after the
// block's closing fence, or adds one there, and drops it for a block that
// shows nothing.
func rewriteTourExpects(chapter string, shown []tourShown) error {
	data, err := os.ReadFile(chapter)
	if err != nil {
		return err
	}
	lines := strings.Split(string(data), "\n")
	slices.SortFunc(shown, func(a, b tourShown) int { return b.Line - a.Line })
	for _, s := range shown {
		end := s.Line
		for end < len(lines) && strings.TrimSpace(lines[end]) != "```" {
			end++
		}
		if end == len(lines) {
			return fmt.Errorf("the block at line %d has no closing fence", s.Line)
		}
		from, to := end+1, end+1
		if from < len(lines) && strings.TrimSpace(lines[from]) == "<!-- expect" {
			to = from
			for to < len(lines) && strings.TrimSpace(lines[to]) != "-->" {
				to++
			}
			to++
		}
		var expect []string
		if text := strings.TrimRight(s.Text, "\n"); text != "" {
			expect = append(append([]string{"<!-- expect"}, strings.Split(text, "\n")...), "-->")
		}
		lines = slices.Concat(lines[:from], expect, lines[to:])
	}
	return os.WriteFile(chapter, []byte(strings.Join(lines, "\n")), 0o644)
}

// checkTourErrorBlock holds a ```nomi-run error block to its purpose: it
// must fail, either to compile or while it runs, and its hidden
// <!-- expect ... --> block must be what the tour's runner shows for it,
// line for line: the compile error, or the run's output then its failure.
func checkTourErrorBlock(t *testing.T, b doctest.Block) {
	t.Helper()
	msg := tourCompileError(t, b.Code)
	if msg != "" && !tourCompileErrorLine.MatchString(msg) {
		t.Fatalf("the page shows an error block's record as a compile error when its first line names a file, line and column, and this one's does not:\n%s\n\nerror:\n%s", b.Code, msg)
	}
	if msg == "" {
		msg = tourRunFailure(t, b)
	}
	if msg == "" {
		t.Fatalf("an error tour block compiles and runs; drop `error` from its fence or make it fail again:\n%s", b.Code)
	}
	if strings.Contains(msg, "-->") {
		t.Fatalf("the error text holds `-->`, which would end the hidden <!-- expect --> comment in the page:\n%s", msg)
	}
	if b.Expected == nil {
		t.Fatalf("an error tour block needs a hidden <!-- expect ... --> block holding its error:\n%s\n\nerror:\n%s", b.Code, msg)
	}
	if err := doctest.CheckOutput(b.Expected, msg); err != nil {
		t.Fatalf("an error tour block fails with another error:\n%s\n\n%s\n\nthe whole error:\n%s", b.Code, err, msg)
	}
}

// tourBlockShown runs a block that is not an error block as the page runs
// code, its source (the block's, or what its tools left), and answers what
// the page shows for it: printed (what its tools printed), the run's output
// and its tests' report, and the run's failure. It fails the test on what
// no expect block may hold: a case the VM cannot run, a failed test, or a
// run that stops.
func tourBlockShown(t *testing.T, b doctest.Block, code, printed string) (shown, failure string) {
	t.Helper()
	files, data := tourFileSystem(t, b)
	out := bytes.NewBufferString(printed)
	// Mirror the tour playground: `// FILE: <name>` markers split the
	// block into files (vmhost.LoadMarked, as the playground's nomiRun
	// loads it); with no markers, the block is a single-file program.
	// The VM, as the playground's nomiRun runs a block: one lowering
	// serves the program and its tests. Standard error interleaves with
	// the output, as the tour's runner shows it (cmd/nomi-wasm's nomiRun).
	// The packages the tour links that it names, attached as the
	// playground attaches them (tourpackages.Source).
	src, err := tourpackages.Source(code)
	if err != nil {
		t.Fatalf("the tour does not load this block:\n%s\n\nerror:\n%s", b.Code, err)
	}
	// A block that draws runs on the screen of every recorded run: a few
	// ticks of nothing held, then closed (stdcanvas.TourScreen), watched to
	// its last tick.
	rec := stdcanvas.TourScreen()
	screen := stdcanvas.NewWatch(rec, stdcanvas.TourTicks)
	first := &firstTick{Watch: screen, out: out}
	p, hasTests, err := vmhost.LoadMarked(src, t.TempDir(), vmhost.WithErrorOutput(out), vmhost.WithFileSystem(files), vmhost.WithDisplay(first))
	if err == nil {
		err = p.LoadTests()
	}
	if err != nil {
		t.Fatalf("LoadMarked failed for tour block:\n%s\n\nerror: %v", b.Code, err)
	}
	// A run that stops (a `todo` reached, a trap, an `Err` from main) is
	// shown as the tour shows it: the output, then the failure. A case the
	// VM cannot run is never expected.
	if err := p.Run(context.Background(), out, nil, false); err != nil {
		if _, blocked := vmhost.IsBlocked(err); blocked {
			t.Fatalf("the VM cannot run this tour block:\n%s\n\nerror: %v", b.Code, err)
		}
		failure = vmhost.FormatFailure(err)
		shown := doctest.Shown(out.String(), failure)
		if strings.Contains(shown, "-->") {
			t.Fatalf("the run's text holds `-->`, which would end the hidden <!-- expect --> comment in the page:\n%s", shown)
		}
		t.Fatalf("Run failed for tour block:\n%s\n\nerror: %v\n\nIf it stops on purpose, mark its fence `nomi-run error` and give it an <!-- expect ... --> block holding what the tour shows:\n%s", b.Code, err, shown)
	}
	// A block's expect block holds what its page shows, its tests' report
	// included, since the page shows it as the block's recorded output
	// before any run.
	report := ""
	if hasTests {
		var testOut bytes.Buffer
		cases := p.Cases(&testOut, vmhost.TestOptions{})
		report = vmhost.CaseReport(cases) + "\n"
		for _, result := range cases {
			if result.Blocked != nil {
				t.Errorf("tour block test %q is blocked on the VM:\n%s\n\n%s", result.Name, b.Code, strings.Join(result.Blocked, "\n"))
				continue
			}
			if result.Err != nil {
				t.Fatalf("tour block test %q failed:\n%s\n\noutput:\n%s\nerror: %v", result.Name, b.Code, testOut.String(), result.Err)
			}
		}
	}
	checkTourReads(t, b, files, data, p.EmbeddedFiles())
	// An animation's page shows, at each tick, what the program wrote at
	// that tick (cmd/nomi-draw's pageScreen), so its record holds what it
	// wrote at tick 0, the frame the page starts on, and not every tick's.
	wrote := out.String()
	if seen, _ := screen.Seen(); seen.Later != nil && first.asked {
		wrote = wrote[:first.at]
	}
	return withTourFrame(t, b, p, rec, screen, doctest.Shown(wrote+report, failure)), failure
}

// firstTick is the recording screen of a tour block's run, noting how much
// the program had written when it first asked for input: what it wrote at
// tick 0.
type firstTick struct {
	*stdcanvas.Watch
	out   *bytes.Buffer
	asked bool
	at    int
}

func (f *firstTick) NextInput() (stdcanvas.Input, bool) {
	if !f.asked {
		f.asked, f.at = true, f.out.Len()
	}
	return f.Watch.NextInput()
}

// The page's build finds a block that draws by the line that opens its
// frame section, a goal that moves by the line that opens its later frame,
// the sounds a program started by the line that opens them, which it keeps
// out of every frame, a program that reads its input by the line that
// ends the section, and a block that hands over a sound by the line that
// opens its sound section, which rehype-shiki.mjs spells as doctest does.
func TestTourFrameHeadingIsThePagesOwn(t *testing.T) {
	data, err := os.ReadFile("../tour/src/lib/rehype-shiki.mjs")
	if err != nil {
		t.Fatal(err)
	}
	for name, heading := range map[string]string{"FRAME_HEADING": doctest.FrameHeading, "LATER_FRAME_HEADING": doctest.LaterFrameHeading, "SOUNDS_HEADING": doctest.SoundsHeading, "INPUT_HEADING": doctest.InputHeading, "SOUND_HEADING": doctest.SoundHeading} {
		want := "const " + name + " = " + strconv.Quote(heading) + ";"
		if !strings.Contains(string(data), want) {
			t.Errorf("rehype-shiki.mjs declares no `%s`, so the page would not read the frame sections the doctest writes", want)
		}
	}
}

// withTourFrame is what a block's expect block holds, shown and, for a
// block that draws (its program reaches std::canvas's crossings,
// Program.Presents), the frame section with the first frame the program
// presented on screen, which the page draws as the block's picture before
// any run (doctest.WithFrame), and for a program still running at the
// screen's last tick, an animation, its frame there, which tells the page
// to give the picture a Play button and a slider. A program that started a
// sound holds each one it started, in order, with its tick
// (stdcanvas.Recording.SoundsText), so a block whose sounds change fails
// here. A program that reads its input (Program.ReadsInput) ends the
// section with doctest.InputHeading's line, which tells the page to give
// its picture the button alone and no coordinate grid. A block whose
// program hands its screen a sound alone (std::sound's `play`) holds
// instead the sound section, with the sound it handed over last
// (doctest.WithSound). rec is the recording screen the program ran on
// (stdcanvas.TourScreen), and screen the watch over it to that tick. The
// page runs a block that draws only on its picture's button, and gives a
// picture only to a block with no tool.
func withTourFrame(t *testing.T, b doctest.Block, p *vmhost.Program, rec *stdcanvas.Recording, screen *stdcanvas.Watch, shown string) string {
	t.Helper()
	draws, sounds := p.Presents()
	if msg := drawErrors(b, draws, sounds, shown); msg != "" {
		t.Fatalf("%s:\n%s", msg, b.Code)
	}
	if sounds {
		played, ok := rec.Played()
		if !ok {
			t.Fatalf("the block's program reaches sound.play and its run hands the screen no sound:\n%s", b.Code)
		}
		return doctest.WithSound(shown, played.Text())
	}
	if !draws {
		return shown
	}
	seen, drew := screen.Seen()
	frame, later := "", ""
	if drew {
		frame = seen.First.Text()
	}
	if seen.Later != nil {
		later = seen.Later.Text()
	}
	return doctest.WithFrame(shown, frame, later, rec.SoundsText(), p.ReadsInput())
}

// drawErrors answers what keeps a block from drawing or sounding as its
// words say, or "": draws is whether its program reaches std::canvas's
// crossings, sounds whether it reaches std::sound's `play`
// (Program.Presents), and shown what its run shows before any frame or
// sound section. A block is a picture or a sound, not both. A block that
// draws nothing prints no frame section's heading, and one that hands over
// no sound no sound section's. A block that draws runs on its picture's
// button and gives its picture to the page, so it carries neither `manual`
// nor a tool: word.
func drawErrors(b doctest.Block, draws, sounds bool, shown string) string {
	lines := strings.Split(shown, "\n")
	switch {
	case draws && sounds:
		return "a block is a picture or a sound, not both: this program draws with std::canvas and hands its screen a sound with sound.play; say what sounds with canvas.sounding or the run_with_sound loops instead"
	case !draws && slices.Contains(lines, doctest.FrameHeading):
		return fmt.Sprintf("the block prints %q, the line that opens a drawing block's frame section, and it draws nothing", doctest.FrameHeading)
	case !sounds && slices.Contains(lines, doctest.SoundHeading):
		return fmt.Sprintf("the block prints %q, the line that opens a sound block's section, and it hands over no sound", doctest.SoundHeading)
	case draws && b.HasInfo(doctest.InfoManual):
		return "a block that draws runs only when the reader presses its picture's Run, so it carries no `manual`"
	case draws && len(b.Tools()) > 0:
		return "a block that draws has no tool: word, since the page gives a picture to no block whose tools run first"
	}
	return ""
}

// checkTourToolBlock holds a ```nomi-run tool:<package>/<name> block to its
// expect block. A tool of a package the block holds (the block's own, or one
// under a directory of its own, which its nomi.toml names) is checked by
// checkOwnToolBlock, which compares the block's run itself; ok is false
// then. Otherwise its tools are tour packages' (the block imports each one):
// each tool runs on the source the one before left, with the packages
// attached, as the page runs them (cmd/nomi-wasm's nomiTool), then the
// block on the files they wrote, and shown is what the page shows, what the
// tools printed first. The files the tools write must
// be the ones the block holds, which the page shows before any run.
func checkTourToolBlock(t *testing.T, b doctest.Block, tools []doctest.Tool) (shown string, ok bool) {
	t.Helper()
	if b.CompilesOnly() {
		t.Fatalf("a tool runs before the block's run, so a block with a tool: word is run; drop `no-run` or `compile-only`:\n%s", b.Code)
	}
	tourModule := func(name string) bool {
		return slices.ContainsFunc(tourpackages.Packages, func(m tourpackages.Package) bool { return m.Name == name })
	}
	if !slices.ContainsFunc(tools, func(tool doctest.Tool) bool { return tourModule(tool.Module) }) {
		checkOwnToolBlock(t, b, tools)
		return "", false
	}
	imported := tourpackages.Imported(b.Code)
	for _, tool := range tools {
		if !slices.Contains(imported, tool.Module) {
			t.Fatalf("the block runs a tool of %s, which is not a tour module it imports (it imports %v):\n%s", tool.Module, imported, b.Code)
		}
	}
	if b.Expected == nil {
		t.Fatalf("a block with a tool: word needs a hidden <!-- expect ... --> block, which the page shows before any run:\n%s", b.Code)
	}
	if b.HasInfo(doctest.InfoError) {
		t.Fatalf("a block whose tools are a tour module's is checked as a block that runs clean; this one is an error block:\n%s", b.Code)
	}
	code := b.Code
	var printed bytes.Buffer
	for _, tool := range tools {
		attached, err := tourpackages.Source(code)
		if err != nil {
			t.Fatalf("the tour does not load this block:\n%s\n\nerror:\n%s", b.Code, err)
		}
		written, err := vmhost.ToolMarked(attached, t.TempDir(), tool.Module, tool.Name, &printed, vmhost.WithErrorOutput(&printed))
		if err != nil {
			t.Fatalf("tool %s/%s fails on the block:\n%s\n\noutput:\n%s\nerror: %s", tool.Module, tool.Name, b.Code, printed.String(), vmhost.FormatFailure(err))
		}
		code = vmhost.ReplaceSections(code, written)
	}
	if code != b.Code {
		t.Fatalf("the block's tools write other files than the block holds, and the page shows the block's before any run; put the tools' files in the block:\n%s", code)
	}
	shown, _ = tourBlockShown(t, b, code, printed.String())
	return shown, true
}

// checkOwnToolBlock holds a block whose tools are its own packages' to its
// expect block, run as the page runs it: each tool on the source the one
// before left (vmhost.ToolMarked), what it prints first, then the block,
// whose tests must pass. A tool that fails stops there, and the block must
// be an error block showing what the tool printed and its failure.
func checkOwnToolBlock(t *testing.T, b doctest.Block, tools []doctest.Tool) {
	t.Helper()
	if b.Expected == nil {
		t.Fatalf("a block with a tool: word needs a hidden <!-- expect ... --> block:\n%s", b.Code)
	}
	src := b.Code
	var out bytes.Buffer
	failure := ""
	for _, tool := range tools {
		written, err := vmhost.ToolMarked(src, t.TempDir(), tool.Module, tool.Name, &out, vmhost.WithErrorOutput(&out))
		if err != nil {
			failure = vmhost.FormatFailure(err)
			break
		}
		src = vmhost.ReplaceSections(src, written)
	}
	if failure == "" {
		p, hasTests, err := vmhost.LoadMarked(src, t.TempDir(), vmhost.WithErrorOutput(&out))
		if err == nil {
			err = p.LoadTests()
		}
		if err != nil {
			failure = err.Error()
		} else {
			if err := p.Run(context.Background(), &out, nil, false); err != nil {
				failure = vmhost.FormatFailure(err)
			}
			if hasTests && failure == "" {
				// The page prints the tests' report after the run's
				// output (vmhost.CaseReport); every case here must pass.
				var testOut bytes.Buffer
				cases := p.Cases(&testOut, vmhost.TestOptions{})
				for _, result := range cases {
					if result.Blocked != nil || result.Err != nil {
						t.Fatalf("tour block test %q does not pass:\n%s\n\noutput:\n%s", result.Name, b.Code, testOut.String())
					}
				}
				fmt.Fprintln(&out, vmhost.CaseReport(cases))
			}
		}
	}
	if (failure != "") != b.HasInfo(doctest.InfoError) {
		t.Fatalf("the block's tools and run fail exactly when it is an error block; failure: %q\n%s\n\noutput:\n%s", failure, b.Code, out.String())
	}
	shown := doctest.Shown(out.String(), failure)
	if strings.Contains(shown, "-->") {
		t.Fatalf("the run's text holds `-->`, which would end the hidden <!-- expect --> comment in the page:\n%s", shown)
	}
	if err := doctest.CheckOutput(b.Expected, shown); err != nil {
		t.Fatalf("the block's tools and run show something else:\n%s\n\n%s\n\nthe page shows:\n%s", b.Code, err, shown)
	}
}

// A tour block of sibling projects, rates/ and csvdata/, runs as the page
// runs it: csvdata's tool in rates/, then rates' program and its test.
func TestTourDoctest_SiblingProjectsBlock(t *testing.T) {
	code := strings.TrimSuffix(siblingsBlock(t, func(s string) string { return strings.Replace(s, "9200", "9300", 1) }), "\n")
	page := "```nomi-run manual tool:csvdata/generate\n" + code + "\n```\n<!-- expect\n" +
		"wrote tables.nomi, tables_test.nomi\n9300\nPound \"sterling\"\nYen ${not interpolated}\nFalse\n" +
		"ok generated tables are current\ntest result: ok. 1 passed, 0 failed\n-->\n"
	blocks := doctest.ExtractBlocks(page, "nomi-run")
	if len(blocks) != 1 {
		t.Fatalf("%d blocks", len(blocks))
	}
	checkOwnToolBlock(t, blocks[0], blocks[0].Tools())
}

// tourRunFailure runs a block that compiles and answers what the tour shows
// when the run stops (the output, then the failure), or "" when it runs to
// the end.
func tourRunFailure(t *testing.T, b doctest.Block) string {
	t.Helper()
	code := b.Code
	files, data := tourFileSystem(t, b)
	var embedded []string
	defer func() { checkTourReads(t, b, files, data, embedded) }()
	var out bytes.Buffer
	src, err := tourpackages.Source(code)
	if err != nil {
		t.Fatalf("the tour does not load this block:\n%s\n\nerror:\n%s", code, err)
	}
	p, _, err := vmhost.LoadMarked(src, t.TempDir(), vmhost.WithErrorOutput(&out), vmhost.WithFileSystem(files), vmhost.WithDisplay(stdcanvas.TourScreen()))
	if err == nil {
		err = p.LoadTests()
	}
	if err != nil {
		t.Fatalf("LoadMarked failed for tour block:\n%s\n\nerror: %v", code, err)
	}
	embedded = p.EmbeddedFiles()
	err = p.Run(context.Background(), &out, nil, false)
	if err == nil {
		return ""
	}
	if _, blocked := vmhost.IsBlocked(err); blocked {
		t.Fatalf("the VM cannot run this tour block:\n%s\n\nerror: %v", code, err)
	}
	// The page shows an error block's record before any run as the run
	// would (tour-client.mjs's showRecorded), split into output and failure
	// by recordedFailure, which must find this run's failure.
	failure := strings.TrimRight(vmhost.FormatFailure(err), "\n")
	shown := doctest.Shown(out.String(), failure)
	if got := recordedFailure(shown); got != failure {
		t.Fatalf("the page shows the end of an error block's record as its failure: the last line, the last two when the last is `exit status N`, or all of it when the first line names a file, line and column (tour-client.mjs's showRecorded); for this block that is %q, but the run's failure is %q:\n%s", got, failure, code)
	}
	return shown
}

// recordedFailure is the part of an error block's record the page shows as
// its failure before any run (tour-client.mjs's showRecorded, which keeps
// the same rule): all of it for a compile error, whose first line names a
// file, line and column; else the last line, or the last two when the last
// is a process exit's `exit status N`, after its message.
func recordedFailure(shown string) string {
	if tourCompileErrorLine.MatchString(shown) {
		return shown
	}
	lines := strings.Split(strings.TrimRight(shown, "\n"), "\n")
	n := 1
	if len(lines) >= 2 && tourExitStatusLine.MatchString(lines[len(lines)-1]) {
		n = 2
	}
	return strings.Join(lines[len(lines)-n:], "\n")
}

var tourExitStatusLine = regexp.MustCompile(`^exit status \d+$`)

// tourCompileErrorLine matches a compile error's first line, which names
// its file, line and column; tour-client.mjs's COMPILE_ERROR is the same
// pattern.
var tourCompileErrorLine = regexp.MustCompile(`^[^\s:]+\.nomi:\d+:\d+: `)

// tourFileSystem is the in-memory file system a block runs on, seeded
// with its data files as LoadMarked seeds it, and the data files whose
// reads checkTourReads holds to the block's `read-only:` marks, by their
// paths as the block's `// FILE:` lines write them: every section that is
// not a Nomi source, a manifest, or a message catalog (a `.toml` the
// compiler reads, which an edit can change the output of).
func tourFileSystem(t *testing.T, b doctest.Block) (*vmhost.MemoryFiles, []string) {
	t.Helper()
	files, err := vmhost.BlockFiles(b.Code)
	if err != nil {
		t.Fatalf("the block's files do not split:\n%s\n\nerror: %v", b.Code, err)
	}
	var data []string
	for _, name := range virtualproject.FileNames(b.Code) {
		if tourDataFile(name) {
			data = append(data, name)
		}
	}
	return files, data
}

// tourDataFile reports whether a block's file named name is data the run
// may read: not a Nomi source, a catalog, or a manifest (nomi.toml).
func tourDataFile(name string) bool {
	return !strings.HasSuffix(name, ".nomi") && !strings.HasSuffix(name, ".toml")
}

// checkTourReads holds a block's run to the tour's rule for its data
// files: a file is editable only when an edit can change what the example
// prints. So a data file marked `read-only:` must not be read, and one not
// marked must be. A read is an open of the file's contents that succeeded
// (vmhost.MemoryFiles.Read): listing a directory, a file's metadata, a
// missing file and a path `fs.within` refuses are not reads. A file the
// program embeds (Program.EmbeddedFiles) is read when it is compiled, so
// it counts as read too.
func checkTourReads(t *testing.T, b doctest.Block, files *vmhost.MemoryFiles, data, embedded []string) {
	t.Helper()
	read := map[string]bool{}
	for _, p := range files.Read() {
		read[p] = true
	}
	for _, p := range embedded {
		read[p] = true
	}
	for _, name := range data {
		was := read[path.Clean(name)]
		switch marked := b.MarkedReadOnly(name); {
		case marked && was:
			t.Errorf("%s is marked read-only, but the example reads it", name)
		case !marked && !was:
			t.Errorf("%s is editable, but the example never reads it: mark it read-only:%s, or drop it", name, name)
		}
	}
}

// readOnlyGlobErrors answers what is wrong with a block's `read-only:`
// globs, or "": each must be a path.Match pattern that matches one of the
// block's files at least, and none may match a Nomi source, since an edit
// to one changes the program.
func readOnlyGlobErrors(b doctest.Block) string {
	names := virtualproject.FileNames(b.Code)
	var errs []string
	for _, glob := range b.ReadOnlyGlobs() {
		if _, err := path.Match(glob, ""); err != nil {
			errs = append(errs, fmt.Sprintf("read-only:%s is not a glob: %v", glob, err))
			continue
		}
		matched := false
		for _, name := range names {
			if ok, _ := path.Match(glob, name); ok {
				matched = true
				if strings.HasSuffix(name, ".nomi") {
					errs = append(errs, fmt.Sprintf("read-only:%s matches %s, a Nomi source, whose edits change the program", glob, name))
				}
			}
		}
		if !matched {
			errs = append(errs, fmt.Sprintf("read-only:%s matches no file of the block", glob))
		}
	}
	return strings.Join(errs, "\n")
}

// tourCompileError is the error text the tour's runner (cmd/nomi-wasm's
// nomiRun) shows for a block that does not compile, or "" when it compiles:
// the tour's refusal of a package the block names no entry for
// (tourpackages.Source) is one.
func tourCompileError(t *testing.T, code string) string {
	t.Helper()
	src, err := tourpackages.Source(code)
	if err != nil {
		return err.Error()
	}
	p, _, err := vmhost.LoadMarked(src, t.TempDir())
	if err == nil {
		err = p.LoadTests()
	}
	if err != nil {
		return err.Error()
	}
	return ""
}
