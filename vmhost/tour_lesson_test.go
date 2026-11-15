package vmhost_test

import (
	"bytes"
	"context"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/doctest"
	"github.com/nomi-language/nomi/vmhost"
)

// checkTourLesson holds a ```nomi-run lesson block, a First Steps task, to
// its purpose: its starter compiles and fails at least one of its tests,
// the ```nomi-solution fence that follows it passes every test, and the two
// hold the same tests, so the reader's checks are the ones the solution
// was proved against. A lesson has no <!-- expect --> block: the page shows
// nothing until the reader presses Check.
func checkTourLesson(t *testing.T, b doctest.Block, solution *doctest.Block) {
	t.Helper()
	if b.Expected != nil {
		t.Fatalf("a lesson block shows nothing until the reader presses Check, so it has no <!-- expect ... --> block:\n%s", b.Code)
	}
	if strings.Contains(b.Code, "// FILE:") {
		t.Fatalf("a lesson block is one file, the reader's function and its tests:\n%s", b.Code)
	}
	if solution == nil {
		t.Fatalf("a lesson block is followed by a ```nomi-solution fence, its starter solved:\n%s", b.Code)
	}
	if got, want := lessonTests(solution.Code), lessonTests(b.Code); got != want {
		t.Fatalf("a lesson's solution holds the starter's tests unchanged; the starter's tests:\n%s\n\nthe solution's:\n%s", want, got)
	}
	if lessonTests(b.Code) == "" {
		t.Fatalf("a lesson block holds the `test` blocks that check it:\n%s", b.Code)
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

// lessonRun loads a lesson's file and runs its tests, answering how many
// cases failed and how many ran, or the compile error.
func lessonRun(t *testing.T, code string) (failed, total int, msg string) {
	t.Helper()
	var errOut bytes.Buffer
	p, hasTests, err := vmhost.LoadMarked(code, t.TempDir(), vmhost.WithErrorOutput(&errOut))
	if err != nil {
		return 0, 0, err.Error()
	}
	if !hasTests {
		return 0, 0, "the file declares no tests"
	}
	if err := p.Run(context.Background(), &errOut, nil, false); err != nil {
		return 0, 0, vmhost.FormatFailure(err)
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
	for _, s := range doctest.ExtractBlocks(page, "nomi-solution") {
		if s.Line > b.Line {
			return &s
		}
	}
	return nil
}
