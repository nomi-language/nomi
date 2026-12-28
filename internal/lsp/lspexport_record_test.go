package lsp

import (
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"strings"
	"unicode/utf8"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/token"

	"github.com/tliron/glsp"
	protocol "github.com/tliron/glsp/protocol_3_16"
)

// The questions this package's tests ask, for TestLSPExport to ask again.
// A test puts a request to a handler through ask, and lexes a text through
// lexText. Both do only that, unless exportQuestionsEnv names a directory:
// then they also write down the question, with the state of the project it
// was asked in. TestLSPExport runs the tests so and answers the questions
// itself, each on a server of its own with every document lowered, since a
// test's own answer depends on what its server had finished.

// exportQuestionsEnv names the directory the questions are written to.
const exportQuestionsEnv = "NOMI_LSP_QUESTIONS"

// recordedQuestion is one question a test asked. Positions are the
// protocol's.
type recordedQuestion struct {
	Test  string
	State exportState
	// Kind is the request's row file, or "file" for a text a test lexed,
	// which is asked about as a tracked file is.
	Kind     string
	Document string
	Range    protocol.Range
	// Text is a rename's new name, a query or a trigger character.
	Text        string
	Only        []string
	Declaration bool
	Stopped     protocol.Range
	Moves       [][2]string
}

// ask puts params to handle, a handler of s.
func ask[P, R any](s *Server, handle func(*glsp.Context, P) (R, error), params P) (R, error) {
	if dir := os.Getenv(exportQuestionsEnv); dir != "" {
		recordRequest(dir, s, params)
	}
	return handle(nil, params)
}

// lexText lexes a test's source.
func lexText(src string) []token.Token {
	if dir := os.Getenv(exportQuestionsEnv); dir != "" {
		recordQuestion(dir, recordedQuestion{Kind: "file", Document: "text.nomi", State: exportState{Open: map[string]string{"text.nomi": src}, Snippets: true}})
	}
	return lexer.Lex(src)
}

func recordRequest(dir string, s *Server, params any) {
	var q recordedQuestion
	doc := ""
	at := func(kind string, p protocol.TextDocumentPositionParams) {
		q.Kind, doc = kind, string(p.TextDocument.URI)
		q.Range = protocol.Range{Start: p.Position, End: p.Position}
	}
	whole := func(kind string, d protocol.TextDocumentIdentifier) { q.Kind, doc = kind, string(d.URI) }
	var moves []protocol.FileRename
	switch p := params.(type) {
	case *protocol.HoverParams:
		at("hover", p.TextDocumentPositionParams)
	case *protocol.DefinitionParams:
		at("definition", p.TextDocumentPositionParams)
	case *protocol.TypeDefinitionParams:
		at("type_definition", p.TextDocumentPositionParams)
	case *protocol.ImplementationParams:
		at("implementation", p.TextDocumentPositionParams)
	case *protocol.DocumentHighlightParams:
		at("highlight", p.TextDocumentPositionParams)
	case *protocol.PrepareRenameParams:
		at("prepare_rename", p.TextDocumentPositionParams)
	case *protocol.SignatureHelpParams:
		at("signature", p.TextDocumentPositionParams)
	case *protocol.CallHierarchyPrepareParams:
		at("calls", p.TextDocumentPositionParams)
	case *protocol.ReferenceParams:
		at("references", p.TextDocumentPositionParams)
		q.Declaration = p.Context.IncludeDeclaration
	case *protocol.RenameParams:
		at("rename", p.TextDocumentPositionParams)
		q.Text = p.NewName
	case *protocol.CompletionParams:
		at("completion", p.TextDocumentPositionParams)
		if p.Context != nil && p.Context.TriggerCharacter != nil {
			q.Text = *p.Context.TriggerCharacter
		}
	case *protocol.CodeActionParams:
		whole("code_action", p.TextDocument)
		q.Range = p.Range
		for _, kind := range p.Context.Only {
			q.Only = append(q.Only, string(kind))
		}
	case *protocol.SemanticTokensParams:
		whole("tokens", p.TextDocument)
	case *protocol.DocumentSymbolParams:
		whole("symbols", p.TextDocument)
	case *protocol.CodeLensParams:
		whole("lenses", p.TextDocument)
	case *protocol.DocumentLinkParams:
		whole("links", p.TextDocument)
	case *protocol.DocumentFormattingParams:
		whole("formatting", p.TextDocument)
	case *InlayHintParams:
		q.Kind, doc = "hints", p.TextDocument.URI
		q.Range.Start = protocol.Position{Line: p.Range.Start.Line, Character: p.Range.Start.Character}
		q.Range.End = protocol.Position{Line: p.Range.End.Line, Character: p.Range.End.Character}
	case *InlineValueParams:
		q.Kind, doc = "inline_values", string(p.TextDocument.URI)
		q.Range, q.Stopped = p.Range, p.Context.StoppedLocation
	case *protocol.WorkspaceSymbolParams:
		q.Kind, q.Text = "workspace_symbols", p.Query
	case *protocol.RenameFilesParams:
		q.Kind, moves = "file_rename", p.Files
	default:
		panic(fmt.Sprintf("recordRequest does not know a request of type %T", params))
	}
	root := recordState(s, &q.State, doc)
	name := func(uri string) string { return recordName(root, uriToPath(uri)) }
	if doc != "" {
		q.Document = name(doc)
	}
	for _, m := range moves {
		q.Moves = append(q.Moves, [2]string{name(m.OldURI), name(m.NewURI)})
	}
	recordQuestion(dir, q)
}

// recordState fills state with the project s serves and answers the
// directory its names start from: the test's own temporary directory, a
// project of the repository, or for a document that is nowhere on disk the
// directory its path names.
func recordState(s *Server, state *exportState, doc string) string {
	open := s.docs.OpenURIs()
	folder := s.docs.EditorFolder()
	some := folder
	if some == "" && doc != "" {
		some = filepath.Dir(uriToPath(doc))
	} else if some == "" && len(open) > 0 {
		some = filepath.Dir(uriToPath(open[0]))
	}
	repo, err := filepath.Abs(repoRoot)
	if err != nil {
		panic(err)
	}
	root := some
	if temp := filepath.Clean(os.TempDir()); strings.HasPrefix(some, temp+"/") {
		// t.TempDir is <temp>/<test>/<number>.
		parts := strings.SplitN(strings.TrimPrefix(some, temp+"/"), "/", 3)
		root = filepath.Join(append([]string{temp}, parts[:min(2, len(parts))]...)...)
		state.Files = recordFiles(s, root)
	} else if strings.HasPrefix(some, repo+"/") {
		if folder == "" && doc != "" {
			root = analysis.ProjectRoot(uriToPath(doc), repo)
		}
		state.Base = filepath.ToSlash(strings.TrimPrefix(root, repo+"/"))
	}
	if folder != "" && folder != root {
		state.Folder = recordName(root, folder)
	}
	state.Snippets, state.NoCreate, state.NoRelated = s.snippetSupport, !s.createFiles, !s.relatedInformation
	state.Open = map[string]string{}
	for _, uri := range open {
		if snap := s.docs.Snapshot(uri); snap != nil {
			state.Open[recordName(root, uriToPath(uri))] = snap.Text
		}
	}
	return root
}

func recordName(root, path string) string {
	rel, err := filepath.Rel(root, path)
	if err != nil || rel == ".." || strings.HasPrefix(rel, "../") {
		panic(fmt.Sprintf("%s is outside %s, the project a question was asked in", path, root))
	}
	return filepath.ToSlash(rel)
}

// recordFiles are the files under root, a TOML file with the text an editor
// has of it.
func recordFiles(s *Server, root string) map[string]string {
	const most = 1 << 20
	files, size := map[string]string{}, 0
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil || !d.Type().IsRegular() {
			return err
		}
		data, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		text := string(data)
		if filepath.Ext(path) == ".toml" {
			if edited, ok := s.contentForURI(protocol.DocumentUri(pathToURI(path))); ok {
				text = edited
			}
		}
		if size += len(text); size > most {
			return fmt.Errorf("the project holds over %d bytes: leave its test out with exportSkip", most)
		}
		if utf8.ValidString(text) {
			files[recordName(root, path)] = text
		}
		return nil
	})
	if err != nil {
		panic(fmt.Sprintf("%s: record %s: %v", recordingTest(), root, err))
	}
	return files
}

// recordQuestion writes q to a file named by its contents, so that a
// question asked twice is kept once.
func recordQuestion(dir string, q recordedQuestion) {
	q.Test = recordingTest()
	data, err := json.Marshal(q)
	if err != nil {
		panic(err)
	}
	if err := os.WriteFile(filepath.Join(dir, fmt.Sprintf("%x.json", sha256.Sum256(data))), data, 0o644); err != nil {
		panic(err)
	}
}

var recordingFrame = regexp.MustCompile(`\.(Test\w+)`)

// recordingTest is the test function on the stack, or "other" for a
// question asked on a goroutine a test started from a named function.
func recordingTest() string {
	pcs := make([]uintptr, 64)
	frames := runtime.CallersFrames(pcs[:runtime.Callers(2, pcs)])
	for {
		frame, more := frames.Next()
		if m := recordingFrame.FindStringSubmatch(frame.Function); m != nil {
			return m[1]
		}
		if !more {
			return "other"
		}
	}
}
