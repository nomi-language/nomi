package lsp

import (
	"testing"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// "Remove `List`" turns `List[...]` into the unnamed literal, and the
// fixed program checks.
func TestNamedListLitFix_RemovesTheName(t *testing.T) {
	src := "fn main()\n    xs = List[1, 2]\n    dbg xs\nend\n"
	want := "fn main()\n    xs = [1, 2]\n    dbg xs\nend\n"
	s := NewServer()
	actions := releaseActions(t, s, src, "Remove `List`")
	if len(actions) != 1 {
		t.Fatalf("got %d fixes titled Remove `List`, want 1", len(actions))
	}
	got := applyTextEditsLastFirst(src, actions[0].Edit.Changes[protocol.DocumentUri(releaseURI)])
	if got != want {
		t.Fatalf("got\n%s\nwant\n%s", got, want)
	}
	s.docs.Open(releaseURI, got)
	if errs := s.docs.Snapshot(releaseURI).Analysis.TypeErrors; len(errs) > 0 {
		t.Fatalf("the fixed program has errors: %v", errs)
	}
}
