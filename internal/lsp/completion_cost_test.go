package lsp

import (
	"testing"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// TestCompletion_WorkIsBoundedAtTheCursor counts the work of a completion
// request in the generated file of 10 and of 300 functions: the request
// converts positions through the cached line index and never scans the
// text from its top. The sentinel walk's share is
// TestClassifyCompletion_WalkIsBoundedAtTheCursor (internal/completion).
func TestCompletion_WorkIsBoundedAtTheCursor(t *testing.T) {
	for _, n := range []int{10, 300} {
		content, pos := splitCursor(t, generatedFile(n)+lspProbe)
		s, uri := openProject(t, map[string]string{"main.nomi": content}, "main.nomi")
		params := &protocol.CompletionParams{TextDocumentPositionParams: protocol.TextDocumentPositionParams{
			TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)},
			Position:     pos,
		}}
		scans := nthLineScans.Load()
		for range 3 {
			res, err := ask(s, s.textDocumentCompletion, params)
			if err != nil {
				t.Fatal(err)
			}
			if items := completionItemsOf(t, res); !hasLabel(items, "items") {
				t.Fatalf("%d functions: completion after `it` lacks `items`", n)
			}
		}
		if d := nthLineScans.Load() - scans; d != 0 {
			t.Errorf("%d functions: 3 requests scanned the text from the top %d times, want 0", n, d)
		}
		if s.lines.builds != 1 {
			t.Errorf("%d functions: built the line index %d times, want once", n, s.lines.builds)
		}
	}
}

func hasLabel(items []protocol.CompletionItem, label string) bool {
	for _, it := range items {
		if it.Label == label {
			return true
		}
	}
	return false
}
