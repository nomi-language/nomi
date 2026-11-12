package lsp

import (
	"testing"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// "Wrap in `Some(...)`" wraps the value of an `if` without `else` whose
// branch is neither Unit nor a Maybe, inline and over several lines, and the
// fixed program checks.
func TestElselessIfFix_WrapsTheBranchInSome(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{
			"inline",
			"fn label(n: Int) -> Maybe<String>\n    if n > 0 then \"positive\"\nend\n",
			"fn label(n: Int) -> Maybe<String>\n    if n > 0 then Some(\"positive\")\nend\n",
		},
		{
			"a block's last line",
			"fn label(n: Int) -> Maybe<Int>\n    if n > 0 then\n        m = n * 2\n        m + 1\n    end\nend\n",
			"fn label(n: Int) -> Maybe<Int>\n    if n > 0 then\n        m = n * 2\n        Some(m + 1)\n    end\nend\n",
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			s := NewServer()
			actions := releaseActions(t, s, tc.src, "Wrap in `Some(...)`")
			if len(actions) != 1 {
				t.Fatalf("got %d fixes titled Wrap in `Some(...)`, want 1", len(actions))
			}
			got := applyTextEditsLastFirst(tc.src, actions[0].Edit.Changes[protocol.DocumentUri(releaseURI)])
			if got != tc.want {
				t.Fatalf("got\n%s\nwant\n%s", got, tc.want)
			}
			s.docs.Open(releaseURI, got)
			if errs := s.docs.Snapshot(releaseURI).Analysis.TypeErrors; len(errs) > 0 {
				t.Fatalf("the fixed program has errors: %v", errs)
			}
		})
	}
}
