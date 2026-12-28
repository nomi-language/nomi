package lsp

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/fileuri"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// directoryImportProject writes a project whose main.nomi reaches
// views/admin/users.nomi and views/admin/reports/daily.nomi through a
// directory import, and opens main.nomi, written as main, in a server.
func directoryImportProject(t *testing.T, main string) (*Server, string, string) {
	t.Helper()
	dir := writeProject(t, map[string]string{
		"nomi.toml":                      "[package]\nname = \"app\"\nentry_points = [\"main\"]\n",
		"views/admin/users.nomi":         "pub fn count() -> Int\n    1\nend\n",
		"views/admin/reports/daily.nomi": "pub fn total() -> Int\n    2\nend\n",
		"db/posts.nomi":                  "pub fn count() -> Int\n    3\nend\n",
		"main.nomi":                      main,
	})
	s := NewServer()
	uri := fileuri.FromPath(filepath.Join(dir, "main.nomi"))
	openText(s, uri, main)
	return s, uri, dir
}

const directoryImportMain = "import views::admin\n\nfn main()\n    _ = admin::users.count() + admin::reports::daily.total()\nend\n"

// Go-to-definition on a path's member reaches the declaration, and on the
// path's segments reaches the file.
func TestDirectoryImport_Definition(t *testing.T) {
	s, uri, dir := directoryImportProject(t, directoryImportMain)
	usersURI := protocol.DocumentUri(fileuri.FromPath(filepath.Join(dir, "views", "admin", "users.nomi")))
	dailyURI := protocol.DocumentUri(fileuri.FromPath(filepath.Join(dir, "views", "admin", "reports", "daily.nomi")))

	loc := definitionAt(t, s, uri, protocol.Position{Line: 3, Character: 21}) // `count`
	if loc.URI != usersURI || loc.Range.Start.Line != 0 {
		t.Errorf("definition of count = %v, want views/admin/users.nomi line 1", loc)
	}
	loc = definitionAt(t, s, uri, protocol.Position{Line: 3, Character: 15}) // `users` in `admin::users`
	if loc.URI != usersURI {
		t.Errorf("definition of the users segment = %v, want views/admin/users.nomi", loc)
	}
	loc = definitionAt(t, s, uri, protocol.Position{Line: 3, Character: 50}) // `daily`
	if loc.URI != dailyURI {
		t.Errorf("definition of the daily segment = %v, want views/admin/reports/daily.nomi", loc)
	}
}

// Renaming a function reached through a directory import renames its
// declaration and the call that names it through the path.
func TestDirectoryImport_Rename(t *testing.T) {
	s, uri, dir := directoryImportProject(t, directoryImportMain)
	edit := collectWorkspaceRename(context.Background(), s.docs, uri, analysis.Pos{Line: 4, Col: 22}, "total_users")
	if edit == nil {
		t.Fatal("expected a workspace edit, got nil")
	}
	usersURI := fileuri.FromPath(filepath.Join(dir, "views", "admin", "users.nomi"))
	if got := edit.Changes[usersURI]; len(got) != 1 || got[0].NewText != "total_users" || got[0].Range.Start.Line != 0 {
		t.Errorf("edits in views/admin/users.nomi = %v, want the declaration renamed", got)
	}
	if got := edit.Changes[uri]; len(got) != 1 || got[0].Range.Start.Line != 3 || got[0].Range.Start.Character != 21 {
		t.Errorf("edits in main.nomi = %v, want the call at 4:22", got)
	}
	if _, err := os.Stat(filepath.Join(dir, "views", "admin", "users.nomi")); err != nil {
		t.Fatal(err)
	}
}

// Completion after a directory import's name and `::` offers the files and
// directories under the directory, and one level down after a subdirectory.
func TestDirectoryImport_CompletesPathSegments(t *testing.T) {
	main := "import views::admin\n\nfn main()\n    _ = admin::users.count()\n    _ = admin::\n    _ = admin::reports::\nend\n"
	s, uri, _ := directoryImportProject(t, main)
	got := completionLabels(t, s, uri, 4, 15)
	if !got["users"] || !got["reports"] || got["daily"] {
		t.Errorf("after `admin::`: %v, want users and reports", got)
	}
	got = completionLabels(t, s, uri, 5, 24)
	if !got["daily"] || got["users"] {
		t.Errorf("after `admin::reports::`: %v, want daily", got)
	}
}

// A file import's full path at a use is an error whose quick fix, and
// source.fixAll, write the file's short name.
func TestDirectoryImport_FixAllWritesTheShortName(t *testing.T) {
	main := "import db::posts\n\nfn main()\n    _ = db::posts.count() + posts.count()\nend\n"
	s, uri, _ := directoryImportProject(t, main)
	only := []protocol.CodeActionKind{codeActionKindSourceFixAll}
	result, err := ask(s, s.textDocumentCodeAction, &protocol.CodeActionParams{
		TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)},
		Context:      protocol.CodeActionContext{Only: only},
	})
	if err != nil {
		t.Fatal(err)
	}
	actions, _ := result.([]protocol.CodeAction)
	if len(actions) != 1 {
		t.Fatalf("want one fixAll action, got %+v", result)
	}
	want := "import db::posts\n\nfn main()\n    _ = posts.count() + posts.count()\nend\n"
	if got := applyWorkspaceEdit(t, main, actions[0], uri); got != want {
		t.Errorf("after fixAll:\n%s\nwant\n%s", got, want)
	}
}

// Hover on a path's segment names the file it reaches, and on a directory
// import's name in the import, the directory.
func TestDirectoryImport_Hover(t *testing.T) {
	s, uri, _ := directoryImportProject(t, directoryImportMain)
	hover := func(at protocol.Position) string {
		t.Helper()
		res, err := ask(s, s.textDocumentHover, &protocol.HoverParams{
			TextDocumentPositionParams: protocol.TextDocumentPositionParams{
				TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)},
				Position:     at,
			},
		})
		if err != nil || res == nil {
			t.Fatalf("hover at %v: %v %v", at, res, err)
		}
		return res.Contents.(protocol.MarkupContent).Value
	}
	if got := hover(protocol.Position{Line: 3, Character: 15}); !strings.Contains(got, "module `views::admin::users`") {
		t.Errorf("hover on `users` in `admin::users`:\n%s\nwant the module views::admin::users", got)
	}
	if got := hover(protocol.Position{Line: 0, Character: 15}); !strings.Contains(got, "directory `views::admin`") {
		t.Errorf("hover on `admin` in the import:\n%s\nwant the directory views::admin", got)
	}
}

// fileImportMain imports views/admin.nomi, beside views/admin/, and
// std::jobs, and writes paths below both names.
const fileImportMain = "import\n    std::jobs\n    views::admin\nend\n\nfn main()\n    _ = (admin.title(), admin::users.count(), jobs::testing.rules())\n    _ = admin::\n    _ = jobs::\nend\n"

// A path below a file import's name works in the editor as one below a
// directory import's does: completion offers what is below the file,
// go-to-definition and hover at each segment reach the file the path
// names, and renaming a function reached through it renames the call.
func TestFileImport_PathsBelowItsName(t *testing.T) {
	dir := writeProject(t, map[string]string{
		"nomi.toml":              "[package]\nname = \"app\"\nentry_points = [\"main\"]\n",
		"views/admin.nomi":       "pub fn title() -> String\n    \"admin\"\nend\n",
		"views/admin/users.nomi": "pub fn count() -> Int\n    1\nend\n",
		"views/admin/roles.nomi": "pub fn all() -> Int\n    2\nend\n",
		"main.nomi":              fileImportMain,
	})
	s := NewServer()
	uri := fileuri.FromPath(filepath.Join(dir, "main.nomi"))
	openText(s, uri, fileImportMain)

	got := completionLabels(t, s, uri, 7, 15)
	if !got["users"] || !got["roles"] || got["title"] {
		t.Errorf("after `admin::`: %v, want users and roles", got)
	}
	got = completionLabels(t, s, uri, 8, 14)
	if !got["testing"] || got["rules"] {
		t.Errorf("after `jobs::`: %v, want testing", got)
	}

	usersURI := protocol.DocumentUri(fileuri.FromPath(filepath.Join(dir, "views", "admin", "users.nomi")))
	for _, at := range []protocol.Position{{Line: 6, Character: 24}, {Line: 6, Character: 31}} {
		if loc := definitionAt(t, s, uri, at); loc.URI != usersURI {
			t.Errorf("definition at %v = %v, want views/admin/users.nomi", at, loc)
		}
	}
	if loc := definitionAt(t, s, uri, protocol.Position{Line: 6, Character: 37}); loc.URI != usersURI || loc.Range.Start.Line != 0 {
		t.Errorf("definition of count = %v, want views/admin/users.nomi line 1", loc)
	}
	if loc := definitionAt(t, s, uri, protocol.Position{Line: 6, Character: 52}); !strings.HasSuffix(string(loc.URI), "jobs/testing.nomi") {
		t.Errorf("definition of the testing segment = %v, want std's jobs/testing.nomi", loc)
	}

	res, err := ask(s, s.textDocumentHover, &protocol.HoverParams{
		TextDocumentPositionParams: protocol.TextDocumentPositionParams{
			TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)},
			Position:     protocol.Position{Line: 6, Character: 31},
		},
	})
	if err != nil || res == nil || !strings.Contains(res.Contents.(protocol.MarkupContent).Value, "module `views::admin::users`") {
		t.Errorf("hover on `users` in `admin::users`: %v %v, want the module views::admin::users", res, err)
	}

	edit := collectWorkspaceRename(context.Background(), s.docs, uri, analysis.Pos{Line: 7, Col: 38}, "total")
	if edit == nil {
		t.Fatal("expected a workspace edit, got nil")
	}
	if got := edit.Changes[uri]; len(got) != 1 || got[0].Range.Start.Line != 6 || got[0].Range.Start.Character != 37 {
		t.Errorf("edits in main.nomi = %v, want the call at 7:38", got)
	}
}
