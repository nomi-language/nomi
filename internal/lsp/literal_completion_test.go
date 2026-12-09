package lsp

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/completion"
	protocol "github.com/tliron/glsp/protocol_3_16"
)

func TestLiteralCompletion_DateOffersItsDocumentedExamples(t *testing.T) {
	s := NewServer()
	s.snippetSupport = true
	src := "import std::calendar.Date\n\nfn f()\n    _ = Date\"" + cursorMark + "\"\nend\n"
	items := completeIn(t, s, "file:///literal_completion.nomi", src).Items
	if len(items) == 0 {
		t.Fatal("no examples offered inside Date\"\"")
	}
	first := items[0]
	if first.Label != "2026-05-04" {
		t.Fatalf("first example = %q, want 2026-05-04; got %v", first.Label, itemLabels(items))
	}
	if first.Detail == nil || *first.Detail != "example from Date docs" {
		t.Errorf("detail = %v", first.Detail)
	}
	edit := first.TextEdit.(protocol.TextEdit)
	if edit.NewText != "${1:2026}-${2:05}-${3:04}" {
		t.Errorf("snippet = %q", edit.NewText)
	}
	if first.InsertTextFormat == nil || *first.InsertTextFormat != protocol.InsertTextFormatSnippet {
		t.Error("the example is not sent as a snippet")
	}
	want := protocol.Range{Start: protocol.Position{Line: 3, Character: 13}, End: protocol.Position{Line: 3, Character: 13}}
	if edit.Range != want {
		t.Errorf("range = %+v, want %+v", edit.Range, want)
	}
	if len(items) > completion.LiteralExampleLimit {
		t.Errorf("offered %d examples, more than %d", len(items), completion.LiteralExampleLimit)
	}
	for _, it := range items {
		if strings.Contains(it.Label, "Date") || it.Label == "…" {
			t.Errorf("offered %q, which is not a body", it.Label)
		}
	}
}

func TestLiteralCompletion_PlainTextReplacesTheTypedBody(t *testing.T) {
	s := NewServer()
	src := "import std::calendar.Date\n\nfn f()\n    _ = Date\"20" + cursorMark + "\nend\n"
	items := completeIn(t, s, "file:///literal_completion.nomi", src).Items
	it := mustItem(t, items, "2026-05-04")
	edit := it.TextEdit.(protocol.TextEdit)
	if edit.NewText != "2026-05-04" || it.InsertTextFormat != nil {
		t.Errorf("without snippet support the body is inserted as text; got %q", edit.NewText)
	}
	want := protocol.Range{Start: protocol.Position{Line: 3, Character: 13}, End: protocol.Position{Line: 3, Character: 15}}
	if edit.Range != want {
		t.Errorf("range = %+v, want %+v", edit.Range, want)
	}
}

func TestLiteralCompletion_TypeWithoutExamplesOffersNothing(t *testing.T) {
	src := "import std::literals.{Fragment, Literal}\n" +
		"\n" +
		"/// A probe.\n" +
		"type Probe end\n" +
		"\n" +
		"impl Literal for Probe\n" +
		"    fn from_fragments(fragments: List<Fragment<String>>) -> Probe\n" +
		"        _ = fragments\n" +
		"        Probe\n" +
		"    end\n" +
		"end\n" +
		"\n" +
		"fn f() -> Probe\n" +
		"    Probe\"" + cursorMark + "\"\nend\n"
	if items := complete(t, src); len(items) != 0 {
		t.Fatalf("offered %v for a type whose docs have no example", itemLabels(items))
	}
}

func TestLiteralCompletion_UserTypeExamples(t *testing.T) {
	src := "import std::literals.{Fragment, Literal}\n" +
		"\n" +
		"/// A probe, written `Probe\"a-1\"`.\n" +
		"type Probe end\n" +
		"\n" +
		"impl Literal for Probe\n" +
		"    //! assert Probe.name(Probe\"b-2\") == \"\"\n" +
		"    fn from_fragments(fragments: List<Fragment<String>>) -> Probe\n" +
		"        _ = fragments\n" +
		"        Probe\n" +
		"    end\n" +
		"end\n" +
		"\n" +
		"fn f() -> Probe\n" +
		"    Probe\"" + cursorMark + "\"\nend\n"
	if got := strings.Join(itemLabels(complete(t, src)), " "); got != "a-1 b-2" {
		t.Fatalf("examples = %q, want \"a-1 b-2\"", got)
	}
}
