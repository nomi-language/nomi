package lsp

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	protocol "github.com/tliron/glsp/protocol_3_16"
)

// checkElseNone parses and checks src, failing on any error.
func checkElseNone(t *testing.T, src string) ([]ast.Node, *analysis.FileAnalysis) {
	t.Helper()
	nodes, fa, errs := elseNoneProgram(t, src)
	if len(errs) > 0 {
		t.Fatalf("the program does not check: %v", errs)
	}
	return nodes, fa
}

// elseNoneProgram parses and checks src, returning its errors.
func elseNoneProgram(t *testing.T, src string) ([]ast.Node, *analysis.FileAnalysis, []analysis.TypeError) {
	t.Helper()
	nodes, perrs := parser.ParseWithRecovery(lexer.Lex(src))
	if len(perrs) > 0 {
		t.Fatal(perrs)
	}
	lib := loadStd()
	fa := analysis.BuildProject(nodes, lib.Primitives, lib.Modules, lib.Files, "/tmp", nil)
	errs := append(analysis.CheckTypes(fa, nodes), fa.TypeErrors...)
	return nodes, fa, errs
}

// fixElseNone is src after each hint's quick fix, applied last first, and
// the hints' ranges. The result must check, and when `nomi fmt` keeps src
// it must keep the result.
func fixElseNone(t *testing.T, src string) (string, []protocol.Range) {
	t.Helper()
	nodes, fa := checkElseNone(t, src)
	diags := elseNoneDiagnostics(src, fa, nodes)
	var ranges []protocol.Range
	var edits []protocol.TextEdit
	lines := newLineIndex(src)
	for _, d := range diags {
		if d.Message != elseNoneMessage || *d.Severity != protocol.DiagnosticSeverityHint {
			t.Errorf("hint = %q severity %v", d.Message, *d.Severity)
		}
		d.Range = lines.utf16Range(d.Range)
		ranges = append(ranges, d.Range)
		actions := buildElseNoneActions(src, nodes, fa, "file:///t.nomi", []protocol.Diagnostic{d})
		if len(actions) != 1 || actions[0].Title != "Leave out `else None`" {
			t.Fatalf("actions for %+v = %+v", d.Range, actions)
		}
		edits = append(edits, actions[0].Edit.Changes["file:///t.nomi"]...)
	}
	got := applyTextEditsLastFirst(src, edits)
	if len(edits) > 0 {
		checkElseNone(t, got)
		if kept, err := format.Format(src); err != nil || kept != src {
			return got, ranges
		}
		if formatted, err := format.Format(got); err != nil || formatted != got {
			t.Errorf("nomi fmt changes the fixed text (err %v):\n%s", err, formatted)
		}
	}
	return got, ranges
}

// The one-line form, `.None` and `Maybe.None`: the hint covers `else None`,
// and the fix leaves the `if` without `else`.
func TestElseNoneHint_OneLine(t *testing.T) {
	src := "fn f(c: Bool) -> Maybe<Int>\n    if c then Some(1) else None\nend\n\n" +
		"fn g(c: Bool) -> Maybe<Int>\n    if c then Some(1) else .None\nend\n\n" +
		"fn h(c: Bool) -> Maybe<Int>\n    x = if c then Some(1) else Maybe.None\n    x\nend\n"
	got, ranges := fixElseNone(t, src)
	want := "fn f(c: Bool) -> Maybe<Int>\n    if c then Some(1)\nend\n\n" +
		"fn g(c: Bool) -> Maybe<Int>\n    if c then Some(1)\nend\n\n" +
		"fn h(c: Bool) -> Maybe<Int>\n    x = if c then Some(1)\n    x\nend\n"
	if got != want {
		t.Errorf("got\n%s\nwant\n%s", got, want)
	}
	if len(ranges) != 3 {
		t.Fatalf("want three hints, got %+v", ranges)
	}
	if r := ranges[0]; r.Start.Line != 1 || r.Start.Character != 22 || r.End.Line != 1 || r.End.Character != 31 {
		t.Errorf("range = %+v, want line 1, characters 22 to 31", r)
	}
}

// The block form in a formatted document: the `else` line and the `None`
// line go; a branch of one short value goes on the `if`'s line, `end` and
// all, as `nomi fmt` writes it; a comment keeps the block; and the chain's
// hint is on its final `else None`, the chain kept in block form.
func TestElseNoneHint_Block(t *testing.T) {
	src := "fn f(c: Bool) -> Maybe<Int>\n    if c then\n        Some(1) // one\n    else\n        None\n    end\nend\n\n" +
		"fn g(a: Bool, b: Bool) -> Maybe<Int>\n    if a then\n        Some(1)\n    else if b then\n        Some(2)\n    else\n        None\n    end\nend\n\n" +
		"fn h(c: Bool) -> Maybe<Int>\n    x = if c then\n        Some(String.length(\"a long enough branch value\"))\n    else\n        None\n    end\n\n    x\nend\n"
	if out, err := format.Format(src); err != nil || out != src {
		t.Fatalf("nomi fmt changes the fixture:\n%s", out)
	}
	got, ranges := fixElseNone(t, src)
	want := "fn f(c: Bool) -> Maybe<Int>\n    if c then\n        Some(1) // one\n    end\nend\n\n" +
		"fn g(a: Bool, b: Bool) -> Maybe<Int>\n    if a then\n        Some(1)\n    else if b then\n        Some(2)\n    end\nend\n\n" +
		"fn h(c: Bool) -> Maybe<Int>\n    x = if c then Some(String.length(\"a long enough branch value\"))\n\n    x\nend\n"
	if got != want {
		t.Errorf("got\n%s\nwant\n%s", got, want)
	}
	if len(ranges) != 3 {
		t.Fatalf("want three hints, got %+v", ranges)
	}
	if r := ranges[1]; r.Start.Line != 13 || r.Start.Character != 4 || r.End.Line != 14 || r.End.Character != 12 {
		t.Errorf("chain range = %+v, want 13:4 to 14:12", r)
	}
}

// In a document `nomi fmt` would change, the fix is the deletion alone.
func TestElseNoneHint_UnformattedDocument(t *testing.T) {
	src := "fn h(c: Bool) -> Maybe<Int>\n    x = if c then\n        Some(String.length(\"a long enough branch value\"))\n    else\n        None\n    end\n    x\nend\n\nfn  k() -> Int\n    1\nend\n"
	got, _ := fixElseNone(t, src)
	want := "fn h(c: Bool) -> Maybe<Int>\n    x = if c then\n        Some(String.length(\"a long enough branch value\"))\n    end\n    x\nend\n\nfn  k() -> Int\n    1\nend\n"
	if got != want {
		t.Errorf("got\n%s\nwant\n%s", got, want)
	}
}

// A one-line chain's hint is on its final `else None`. (`nomi fmt` writes a
// one-line chain in block form, with or without it.)
func TestElseNoneHint_OneLineChain(t *testing.T) {
	src := "fn h(a: Bool, b: Bool) -> Maybe<Int>\n    if a then Some(1) else if b then Some(2) else None\nend\n"
	got, ranges := fixElseNone(t, src)
	want := "fn h(a: Bool, b: Bool) -> Maybe<Int>\n    if a then Some(1) else if b then Some(2)\nend\n"
	if got != want {
		t.Errorf("got\n%s\nwant\n%s", got, want)
	}
	if len(ranges) != 1 || ranges[0].Start.Character != 45 {
		t.Errorf("ranges = %+v, want one at character 45", ranges)
	}
}

// No hint: a user enum's own `None`, an `else` that does more than give
// `None`, a `then` branch that leaves (the `else None` makes the `if` a
// Maybe), and a comment beside `None`.
func TestElseNoneHint_NotRedundant(t *testing.T) {
	src := "enum Light\n    Red\n    None\nend\n\n" +
		"fn k(c: Bool) -> Light\n    if c then .Red else .None\nend\n\n" +
		"fn m(c: Bool) -> Maybe<Int>\n    if c then\n        Some(1)\n    else\n        dbg 1\n        None\n    end\nend\n\n" +
		"fn n(c: Bool) -> Maybe<Int>\n    x: Maybe<Int> = if c then\n        return Some(0)\n    else\n        None\n    end\n    x\nend\n\n" +
		"fn p(c: Bool) -> Maybe<Int>\n    if c then\n        Some(1)\n    else\n        None // none yet\n    end\nend\n"
	nodes, fa := checkElseNone(t, src)
	if d := elseNoneDiagnostics(src, fa, nodes); len(d) != 0 {
		t.Errorf("want no hint, got %+v", d)
	}
}

// Leaving out the `else None` of an `if` whose `then` branch leaves would
// change its type from a Maybe to Unit, which the checker rejects, so that
// `else None` carries the type and is no hint.
func TestElseNoneHint_LoadBearingElse(t *testing.T) {
	with := "fn n(c: Bool) -> Maybe<Int>\n    x: Maybe<Int> = if c then\n        return Some(0)\n    else\n        None\n    end\n    x\nend\n"
	nodes, fa := checkElseNone(t, with)
	if d := elseNoneDiagnostics(with, fa, nodes); len(d) != 0 {
		t.Fatalf("want no hint, got %+v", d)
	}
	without := strings.Replace(with, "    else\n        None\n", "", 1)
	if _, _, errs := elseNoneProgram(t, without); len(errs) == 0 {
		t.Fatal("the program without the `else None` checks; the test no longer shows a load-bearing `else`")
	}
}

// source.fixAll leaves out every redundant `else None` with the import fixes.
func TestElseNoneHint_FixAll(t *testing.T) {
	src := "import std::lists.List\n\nfn f(c: Bool) -> Maybe<Int>\n    if c then Some(1) else None\nend\n"
	nodes, fa, _ := elseNoneProgram(t, src)
	a := buildFixAllAction(src, nodes, fa, "file:///t.nomi")
	if a == nil {
		t.Fatal("no fixAll action")
	}
	got := applyTextEditsLastFirst(src, a.Edit.Changes["file:///t.nomi"])
	want := "fn f(c: Bool) -> Maybe<Int>\n    if c then Some(1)\nend\n"
	if !strings.HasSuffix(got, want) || strings.Contains(got, "std::lists") {
		t.Errorf("got\n%s\nwant it to end with\n%s", got, want)
	}
}
