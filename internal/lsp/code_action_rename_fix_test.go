package lsp

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// renameFixActions opens src and returns the "Rename to" fixes offered over
// every diagnostic the client holds.
func renameFixActions(t *testing.T, s *Server, uri, src string) []protocol.CodeAction {
	t.Helper()
	openText(s, uri, src)
	snap := s.docs.Snapshot(uri)
	if snap == nil || snap.Analysis == nil {
		t.Fatal("no analysis")
	}
	diags := buildPublishedDiagnostics(uri, snap.Content, snap.Nodes, snap.Analysis, snap.Errors, snap.Analysis.TypeErrors)
	res, err := ask(s, s.textDocumentCodeAction, &protocol.CodeActionParams{
		TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)},
		Context: protocol.CodeActionContext{
			Diagnostics: diags,
			Only:        []protocol.CodeActionKind{protocol.CodeActionKindQuickFix},
		},
	})
	if err != nil {
		t.Fatalf("code action: %v", err)
	}
	actions, _ := res.([]protocol.CodeAction)
	var out []protocol.CodeAction
	for _, a := range actions {
		if strings.HasPrefix(a.Title, "Rename to `") {
			out = append(out, a)
		}
	}
	return out
}

// The fix for a function that returns Bool named without its `?`, and for
// a name with a `?` it may not have, renames the declaration and every use
// of it, and the renamed program checks.
func TestRenameFix_RenamesTheDeclarationAndItsUses(t *testing.T) {
	cases := []struct {
		name, src, title, want string
	}{
		{
			"missing",
			"fn empty(xs: List<Int>) -> Bool\n    List.length(xs) == 0\nend\n\nfn both(xs: List<Int>) -> Bool\n    empty(xs) and empty(xs)\nend\n",
			"Rename to `empty?`",
			"fn empty?(xs: List<Int>) -> Bool\n    List.length(xs) == 0\nend\n\nfn both?(xs: List<Int>) -> Bool\n    empty?(xs) and empty?(xs)\nend\n",
		},
		{
			"stray",
			"fn size?(xs: List<Int>) -> Int\n    List.length(xs)\nend\n\nfn twice(xs: List<Int>) -> Int\n    size?(xs) + size?(xs)\nend\n",
			"Rename to `size`",
			"fn size(xs: List<Int>) -> Int\n    List.length(xs)\nend\n\nfn twice(xs: List<Int>) -> Int\n    size(xs) + size(xs)\nend\n",
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			// The rename reads the project's files from disk.
			path := filepath.Join(t.TempDir(), "main.nomi")
			if err := os.WriteFile(path, []byte(tc.src), 0o644); err != nil {
				t.Fatal(err)
			}
			renameFixURI := pathToURI(path)
			s := NewServer()
			src := tc.src
			// Apply each offered rename in turn until none is left.
			for range 3 {
				actions := renameFixActions(t, s, renameFixURI, src)
				if len(actions) == 0 {
					break
				}
				if src == tc.src && actions[0].Title != tc.title {
					t.Fatalf("first fix %q, want %q", actions[0].Title, tc.title)
				}
				if len(actions[0].Edit.Changes) != 1 {
					t.Fatalf("%s edits %d files, want 1", actions[0].Title, len(actions[0].Edit.Changes))
				}
				src = applyTextEditsLastFirst(src, actions[0].Edit.Changes[protocol.DocumentUri(renameFixURI)])
				if err := os.WriteFile(path, []byte(src), 0o644); err != nil {
					t.Fatal(err)
				}
			}
			if src != tc.want {
				t.Fatalf("got\n%s\nwant\n%s", src, tc.want)
			}
			openText(s, renameFixURI, src)
			if errs := s.docs.Snapshot(renameFixURI).Analysis.TypeErrors; len(errs) > 0 {
				t.Fatalf("the renamed program has errors: %v", errs)
			}
		})
	}
}
