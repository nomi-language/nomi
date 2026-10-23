package lsp

import (
	"context"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// extensionFixture copies the extension fixture (testdata/extensions:
// module constkit declares `const_table`, module rates uses it) into a
// fresh directory and answers rates' root.
func extensionFixture(t *testing.T) string {
	t.Helper()
	dir := t.TempDir()
	src := filepath.Join("..", "..", "testdata", "extensions")
	err := filepath.WalkDir(src, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(src, path)
		if d.IsDir() {
			return os.MkdirAll(filepath.Join(dir, rel), 0o755)
		}
		data, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		return os.WriteFile(filepath.Join(dir, rel), data, 0o644)
	})
	if err != nil {
		t.Fatal(err)
	}
	return filepath.Join(dir, "rates")
}

func openFile(t *testing.T, s *Server, path string) (uri, text string) {
	t.Helper()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	uri = pathToURI(path)
	s.docs.Open(uri, string(data))
	return uri, string(data)
}

func positionParams(uri, text string, off int) protocol.TextDocumentPositionParams {
	return protocol.TextDocumentPositionParams{
		TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)},
		Position:     offsetPosition(text, off),
	}
}

// What an extension reports about a table, and a type error the checker
// reports in the code it wrote, are published on the table's URI, and
// cleared once the table is fixed on disk.
func TestExtensions_DiagnosticsArePublishedOnTheirInput(t *testing.T) {
	root := extensionFixture(t)
	csv := filepath.Join(root, "data", "rates.csv")
	if err := os.WriteFile(csv, []byte("code,basis_points\nusd,9200\ngbp,1.5\neur,1,2\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	s, published := recordingServer()
	s.docs.SetWorkspaceRoot(root)
	tablesURI, _ := openFile(t, s, filepath.Join(root, "tables.nomi"))
	s.publish(s.notify, tablesURI)
	diags := published()[pathToURI(csv)]
	if len(diags) != 1 || diags[0].Range.Start.Line != 3 || !strings.Contains(diags[0].Message, "this row has 3 cells") {
		t.Fatalf("the table's diagnostics are %+v, want the bad row on line 4", diags)
	}

	// With the rows right, the checker's error in the generated code is the
	// table's: the Float cell of an Int table.
	if err := os.WriteFile(csv, []byte("code,basis_points\nusd,9200\ngbp,1.5\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	s.docs.InputsChanged(csv)
	s.publish(s.notify, tablesURI)
	diags = published()[pathToURI(csv)]
	if len(diags) != 1 || diags[0].Range.Start.Line != 2 || diags[0].Range.Start.Character != 4 || !strings.Contains(diags[0].Message, "expected Maybe<Int>, got Maybe<Float>") {
		t.Fatalf("the table's diagnostics are %+v, want the type error at 3:5", diags)
	}

	if err := os.WriteFile(csv, []byte("code,basis_points\nusd,9200\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	s.docs.InputsChanged(csv)
	s.publish(s.notify, tablesURI)
	if diags, ok := published()[pathToURI(csv)]; !ok || len(diags) != 0 {
		t.Errorf("the fixed table's diagnostics are %+v, want them cleared", diags)
	}
	for _, d := range published()[tablesURI] {
		t.Errorf("tables.nomi shows %+v", d)
	}
}

// A call of a function a declaration expanded to goes to the declaration,
// and hovers as the function; the keyword hovers as the extension; inside
// the body, the extension's Navigation impl answers hover, definition and
// completion.
func TestExtensions_Navigation(t *testing.T) {
	root := extensionFixture(t)
	s := NewServer()
	s.docs.SetWorkspaceRoot(root)
	mainURI, main := openFile(t, s, filepath.Join(root, "main.nomi"))
	tablesURI, tables := openFile(t, s, filepath.Join(root, "tables.nomi"))

	call := strings.Index(main, "rate(") + 1
	def, err := s.textDocumentDefinition(nil, &protocol.DefinitionParams{TextDocumentPositionParams: positionParams(mainURI, main, call)})
	if err != nil {
		t.Fatal(err)
	}
	loc, ok := def.(*protocol.Location)
	if !ok || string(loc.URI) != tablesURI || loc.Range.Start.Line != 3 || loc.Range.Start.Character != 26 {
		t.Fatalf("definition %+v, want tables.nomi 4:27, the declaration's name", def)
	}
	hover, err := s.textDocumentHover(nil, &protocol.HoverParams{TextDocumentPositionParams: positionParams(mainURI, main, call)})
	if err != nil || hover == nil {
		t.Fatalf("no hover on the call: %v", err)
	}
	if text := hover.Contents.(protocol.MarkupContent).Value; !strings.Contains(text, "rate(code: String) -> Maybe<Int>") || !strings.Contains(text, "Exchange rates to the euro") {
		t.Errorf("hover %q, want the function's signature and the declaration's doc", text)
	}

	keyword := strings.Index(tables, "pub constkit.const_table! rate") + len("pub constkit.")
	hover, err = s.textDocumentHover(nil, &protocol.HoverParams{TextDocumentPositionParams: positionParams(tablesURI, tables, keyword)})
	if err != nil || hover == nil {
		t.Fatalf("no hover on the keyword: %v", err)
	}
	if text := hover.Contents.(protocol.MarkupContent).Value; !strings.Contains(text, "extension const_table: ConstTable") || !strings.Contains(text, "A lookup function over the rows of a CSV file.") {
		t.Errorf("keyword hover %q, want the extension's declaration and doc", text)
	}

	body := strings.Index(tables, "`rates.csv`") + 3
	hover, err = s.textDocumentHover(nil, &protocol.HoverParams{TextDocumentPositionParams: positionParams(tablesURI, tables, body)})
	if err != nil || hover == nil {
		t.Fatalf("no hover in the body: %v", err)
	}
	if text := hover.Contents.(protocol.MarkupContent).Value; text != "`rate`: 3 rows from data/rates.csv" {
		t.Errorf("body hover %q, want the extension's", text)
	}
	def, err = s.textDocumentDefinition(nil, &protocol.DefinitionParams{TextDocumentPositionParams: positionParams(tablesURI, tables, body)})
	if err != nil {
		t.Fatal(err)
	}
	if loc, ok := def.(*protocol.Location); !ok || uriToPath(string(loc.URI)) != filepath.Join(root, "data", "rates.csv") || loc.Range.Start.Line != 0 {
		t.Errorf("body definition %+v, want data/rates.csv's first line", def)
	}
	list, err := s.textDocumentCompletion(nil, &protocol.CompletionParams{TextDocumentPositionParams: positionParams(tablesURI, tables, body)})
	if err != nil {
		t.Fatal(err)
	}
	cl, ok := list.(*protocol.CompletionList)
	if !ok || len(cl.Items) != 1 || cl.Items[0].Label != "data/rates.csv" {
		t.Errorf("body completions %+v, want the extension's one", list)
	}
}

// An extension's quick fix that runs one of its module's tools is a code
// action with the command that runs it; running the command runs the tool
// in the declaring module's root, and checks what reads its inputs again.
// The server runs only a tool run it offered.
func TestExtensions_QuickFixRunsATool(t *testing.T) {
	root := extensionFixture(t)
	csv := filepath.Join(root, "data", "rates.csv")
	if err := os.Remove(csv); err != nil {
		t.Fatal(err)
	}
	s, published := recordingServer()
	s.docs.SetWorkspaceRoot(root)
	var ran []string
	s.tools.run = func(_ context.Context, dir string, args []string) (string, error) {
		ran = append([]string{dir}, args...)
		return "created data/rates.csv", os.WriteFile(csv, []byte("code,basis_points\nusd,9200\n"), 0o644)
	}
	tablesURI, _ := openFile(t, s, filepath.Join(root, "tables.nomi"))
	s.publish(s.notify, tablesURI)
	var missing []protocol.Diagnostic
	for _, d := range published()[tablesURI] {
		if strings.HasPrefix(d.Message, "no file data/rates.csv") {
			missing = append(missing, d)
		}
	}
	if len(missing) != 1 {
		t.Fatalf("tables.nomi's diagnostics are %+v, want the missing table", published()[tablesURI])
	}
	got, err := s.textDocumentCodeAction(nil, &protocol.CodeActionParams{
		TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(tablesURI)},
		Range:        missing[0].Range,
		Context:      protocol.CodeActionContext{Diagnostics: missing},
	})
	if err != nil {
		t.Fatal(err)
	}
	actions, _ := got.([]protocol.CodeAction)
	var fix *protocol.CodeAction
	for i := range actions {
		if actions[i].Title == "Create data/rates.csv with `nomi tool constkit create`" {
			fix = &actions[i]
		}
	}
	if fix == nil || fix.Command == nil || fix.Edit != nil {
		t.Fatalf("actions %+v, want the extension's tool run with no edits", got)
	}
	if fix.Command.Command != runToolCommand {
		t.Fatalf("command %+v", fix.Command)
	}

	if _, err := s.workspaceExecuteCommand(nil, &protocol.ExecuteCommandParams{Command: runToolCommand, Arguments: []any{root, "constkit", "rm", "-rf"}}); err == nil || ran != nil {
		t.Fatalf("a tool run the server did not offer ran: %v, %v", err, ran)
	}
	if _, err := s.workspaceExecuteCommand(nil, &protocol.ExecuteCommandParams{Command: runToolCommand, Arguments: fix.Command.Arguments}); err != nil {
		t.Fatal(err)
	}
	if strings.Join(ran, " ") != root+" constkit create data/rates.csv" {
		t.Errorf("ran %q, want `nomi tool constkit create data/rates.csv` in the module root", ran)
	}
	for _, d := range published()[tablesURI] {
		t.Errorf("after the tool ran, tables.nomi still shows %+v", d)
	}
}

// The extension's quick fix for a diagnostic it reported in a table: the
// edits its Navigation impl answers, offered on the table's URI.
func TestExtensions_QuickFixInTheInput(t *testing.T) {
	root := extensionFixture(t)
	csv := filepath.Join(root, "data", "rates.csv")
	if err := os.WriteFile(csv, []byte("code,basis_points\nusd,9200\nusd,9300\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	s, published := recordingServer()
	s.docs.SetWorkspaceRoot(root)
	tablesURI, _ := openFile(t, s, filepath.Join(root, "tables.nomi"))
	s.publish(s.notify, tablesURI)
	diags := published()[pathToURI(csv)]
	if len(diags) != 1 || !strings.HasPrefix(diags[0].Message, "duplicate key usd") {
		t.Fatalf("the table's diagnostics are %+v, want the duplicate key", diags)
	}
	got, err := s.textDocumentCodeAction(nil, &protocol.CodeActionParams{
		TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(pathToURI(csv))},
		Range:        diags[0].Range,
		Context:      protocol.CodeActionContext{Diagnostics: diags},
	})
	if err != nil {
		t.Fatal(err)
	}
	actions, ok := got.([]protocol.CodeAction)
	if !ok || len(actions) != 1 || actions[0].Title != "Remove the duplicate row" {
		t.Fatalf("actions %+v, want the extension's fix", got)
	}
	edits := actions[0].Edit.Changes[protocol.DocumentUri(pathToURI(csv))]
	if len(edits) != 1 || edits[0].NewText != "" || edits[0].Range.Start.Line != 2 || edits[0].Range.End.Line != 3 {
		t.Errorf("edits %+v, want line 3 removed", edits)
	}
}

// `constkit.` at the start of a top-level declaration completes the file's
// extensions, the keywords it may qualify; elsewhere it completes the
// file's values. The qualifier is a reference to the imported file, so
// hover and go to definition on it reach the file.
func TestExtensions_QualifiedKeywordCompletion(t *testing.T) {
	root := extensionFixture(t)
	s := NewServer()
	s.docs.SetWorkspaceRoot(root)
	path := filepath.Join(root, "tables.nomi")
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	uri := pathToURI(path)
	text := string(data) + "\npub constkit.\n"
	s.docs.Open(uri, text)
	line := strings.Count(text, "\n") - 1
	labels := completionLabels(t, s, uri, line, len("pub constkit."))
	if !labels["const_table!"] {
		t.Errorf("completion after `pub constkit.` offers %v, want const_table!", labels)
	}

	s2 := NewServer()
	s2.docs.SetWorkspaceRoot(root)
	tablesURI, tables := openFile(t, s2, path)
	qualifier := strings.Index(tables, "pub constkit.const_table! rate") + len("pub ")
	def, err := s2.textDocumentDefinition(nil, &protocol.DefinitionParams{TextDocumentPositionParams: positionParams(tablesURI, tables, qualifier)})
	if err != nil {
		t.Fatal(err)
	}
	loc, ok := def.(*protocol.Location)
	if !ok || !strings.HasSuffix(string(loc.URI), "constkit/constkit.nomi") {
		t.Errorf("definition of the qualifier is %+v, want constkit/constkit.nomi", def)
	}
}
