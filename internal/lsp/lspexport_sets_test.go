package lsp

import (
	"context"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/fileuri"
	"github.com/nomi-language/nomi/internal/projectgen"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// The export's programs beside the tracked files: the snippets of the
// language server's own tests, half-typed texts, and edits.

// open starts a server on the project at dir in the state given: its
// documents open and lowered, in the order of their names, and its
// manifests published.
func (x *lspExport) open(dir string, state exportState) *exportProgram {
	s := x.serve(filepath.Join(dir, filepath.FromSlash(state.Folder)), state)
	p := x.program(s, dir, state)
	for _, name := range sortedNames(state.Open) {
		text := state.Open[name]
		x.openFile(s, dir, name, &text)
	}
	s.docs.IndexEditorFolder(context.Background())
	for _, name := range sortedNames(state.Open) {
		p.lower(name)
	}
	return p
}

// place writes files to a new directory, a project not in the repository.
func (x *lspExport) place(files map[string]string) string {
	dir := x.t.TempDir()
	for name, text := range files {
		path := filepath.Join(dir, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			panic(err)
		}
		if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
			panic(err)
		}
	}
	return dir
}

// --- snippets -------------------------------------------------------------------------

// exportSkip matches the tests whose questions are not recorded: those that
// walk the corpus or type at random, whose texts the other sets hold, those
// about the order in which a server's work finishes, and those that hold a
// lowering or a record to another, which ask no question of their own.
const exportSkip = `^Test(LSPExport|LSPSurvives|RPC_|Scale|OpenFromRecord|ServerOpensAProgram|Std(Materialize|Buffer|Checkout)|StoredLowering|Lowering(From|Per|Run|Memo|OnEdit)|Lowering_|Incremental_|Recover|Packages_|DocumentSymbols_Ranges)`

// exportSnippetBytes bounds a snippet's state. A longer one is a generated
// text of one shape many times over, which a test of costs counts work on.
const exportSnippetBytes = 32 << 10

// record runs the tests of this package and of internal/completion with
// their questions written down (ask, lexText, splitMark), and answers the
// questions, by package.
func (x *lspExport) record() map[string][]recordedQuestion {
	packages := map[string]*exec.Cmd{
		"lsp":        exec.Command(os.Args[0], "-test.run=^Test", "-test.skip="+exportSkip, "-test.count=1", "-test.timeout=15m"),
		"completion": exec.Command("go", "test", "./internal/completion", "-count=1", "-timeout=15m"),
	}
	packages["completion"].Dir = x.root
	out := map[string][]recordedQuestion{}
	for _, name := range sortedNames(packages) {
		cmd, dir := packages[name], x.t.TempDir()
		cmd.Env = append(slices.DeleteFunc(os.Environ(), func(v string) bool { return strings.HasPrefix(v, "NOMI_LSP_EXPORT") }), exportQuestionsEnv+"="+dir)
		if log, err := cmd.CombinedOutput(); err != nil {
			x.t.Errorf("the tests of internal/%s failed while their questions were recorded: %v\n%s", name, err, log[max(0, len(log)-4000):])
		}
		entries, err := os.ReadDir(dir)
		if err != nil {
			x.t.Fatal(err)
		}
		for _, entry := range entries {
			data, err := os.ReadFile(filepath.Join(dir, entry.Name()))
			if err != nil {
				x.t.Fatal(err)
			}
			var q recordedQuestion
			if filepath.Ext(entry.Name()) == ".marked" {
				test, src, _ := strings.Cut(string(data), "\n")
				text, pos := splitCursor(x.t, src)
				q = recordedQuestion{Test: test, Kind: "completion", Document: "text.nomi", Range: protocol.Range{Start: pos, End: pos},
					State: exportState{Open: map[string]string{"text.nomi": text}, Snippets: true}}
			} else if err := json.Unmarshal(data, &q); err != nil {
				x.t.Fatal(err)
			}
			out[name] = append(out[name], q)
		}
		if len(out[name]) == 0 {
			x.t.Errorf("the tests of internal/%s recorded no question", name)
		}
	}
	return out
}

// snippets are the states the tests asked questions in, each a program.
func (x *lspExport) snippets() []exportJob {
	if !x.wants("snippets/") {
		return nil
	}
	var jobs []exportJob
	recorded, long := x.record(), 0
	for _, name := range sortedNames(recorded) {
		// By test, then by the state as JSON.
		tests := map[string]map[string][]recordedQuestion{}
		for _, q := range recorded[name] {
			key := exportJSON(q.State)
			if len(key) > exportSnippetBytes {
				long++
				continue
			}
			if tests[q.Test] == nil {
				tests[q.Test] = map[string][]recordedQuestion{}
			}
			tests[q.Test][key] = append(tests[q.Test][key], q)
		}
		for _, test := range sortedNames(tests) {
			for i, key := range sortedNames(tests[test]) {
				questions := tests[test][key]
				id := fmt.Sprintf("snippets/%s/%s/%02d", name, test, i+1)
				if !x.only.MatchString(id) {
					continue
				}
				jobs = append(jobs, exportJob{name: id, size: len(key), ask: func() { x.askSnippet(id, questions) }})
			}
		}
	}
	x.t.Logf("snippets: %d questions left out, asked in a state of over %d bytes", long, exportSnippetBytes)
	return jobs
}

// askSnippet asks questions, which share a state, and those about the whole
// of each open document. A text a test only lexed is asked about at every
// identifier.
func (x *lspExport) askSnippet(id string, questions []recordedQuestion) {
	sort.Slice(questions, func(i, j int) bool { return exportJSON(questions[i]) < exportJSON(questions[j]) })
	state := questions[0].State
	state.ID = id
	state.Document = questions[0].Document
	if state.Document == "" || strings.HasSuffix(state.Document, ".toml") {
		if names := sortedNames(state.Open); len(names) > 0 {
			state.Document = names[0]
		}
	}
	dir := filepath.Join(x.root, filepath.FromSlash(state.Base))
	if state.Base == "" {
		dir = x.place(state.Files)
	}
	p := x.open(dir, state)
	defer p.s.stopBg()
	for _, name := range sortedNames(state.Open) {
		if slices.ContainsFunc(questions, func(q recordedQuestion) bool { return q.Kind == "file" && q.Document == name }) {
			continue
		}
		p.evaluateLiterals(p.uri(name))
		p.askDocument(p.uri(name))
	}
	p.publishManifests(sortedNames(state.Files))
	var asks, completions []exportQuestion
	for _, q := range questions {
		uri := p.uri(q.Document)
		at := protocol.TextDocumentPositionParams{TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)}, Position: q.Range.Start}
		switch q.Kind {
		case "file":
			if filepath.Ext(q.Document) == ".toml" {
				p.askInput(uri)
			} else {
				p.askFile(q.Document, 1)
			}
		case "hover":
			asks = append(asks, p.askHover(at, true))
		case "definition":
			asks = append(asks, p.askDefinition(at, true))
		case "type_definition":
			asks = append(asks, p.askTypeDefinition(at))
		case "implementation":
			asks = append(asks, p.askImplementation(at))
		case "highlight":
			asks = append(asks, p.askHighlight(at))
		case "prepare_rename":
			asks = append(asks, p.askPrepareRename(at))
		case "signature":
			asks = append(asks, p.askSignature(at, true))
		case "calls":
			asks = append(asks, p.askCalls(at))
		case "references":
			asks = append(asks, p.askReferences(at, q.Declaration))
		case "rename":
			asks = append(asks, p.askRename(at, q.Text))
		case "completion":
			completions = append(completions, p.askCompletion(at, q.Text))
		case "code_action":
			// An editor sends the diagnostics it shows in the range.
			var diags []protocol.Diagnostic
			for _, d := range p.published(uri) {
				if !posBefore(q.Range.End, d.Range.Start) && !posBefore(d.Range.End, q.Range.Start) {
					diags = append(diags, d)
				}
			}
			only := make([]protocol.CodeActionKind, len(q.Only))
			for i, kind := range q.Only {
				only[i] = protocol.CodeActionKind(kind)
			}
			asks = append(asks, p.askAction(uri, q.Range, diags, only...))
		case "inline_values":
			asks = append(asks, p.askInlineValues(uri, q.Range, q.Stopped))
		case "hints":
			asks = append(asks, p.askHints(uri, q.Range))
		case "tokens":
			if _, open := state.Open[q.Document]; !open {
				asks = append(asks, p.askTokens(at.TextDocument))
			}
		case "workspace_symbols":
			asks = append(asks, p.askWorkspaceSymbols(q.Text))
		case "file_rename":
			asks = append(asks, p.askFileRename(q.Moves))
		case "symbols", "lenses", "links", "formatting":
			// Asked of every open document.
		default:
			panic("a recorded question of the kind " + q.Kind)
		}
	}
	p.askAll(asks)
	p.askInOrder(completions)
	p.askInputs()
	p.write()
}

// --- half-typed texts ---------------------------------------------------------------------

// The texts cut are one tracked file in brokenFiles and one block of the
// tour in brokenBlocks, each at brokenCuts places, evenly spread over what
// typing adds (boundaries).
const (
	brokenFiles  = 40
	brokenBlocks = 10
	brokenCuts   = 6
	// brokenStride is how many identifiers of a half-typed text, or of an
	// edited one, stand between two that are asked about.
	brokenStride = 5
)

// broken are half-typed texts. At each cut one program has the text up to
// it, as when a file is first typed, and one has the whole text with the
// line of the cut typed again as far as the cut, its brackets closed as an
// editor closes them.
func (x *lspExport) broken() []exportJob {
	if !x.wants("broken/") {
		return nil
	}
	var seeds []typingSeed
	for i, seed := range trackedSeeds(x.t) {
		if i%brokenFiles == 0 {
			seeds = append(seeds, seed)
		}
	}
	for i, seed := range tourTypingSeeds(x.t) {
		if i%brokenBlocks == 0 {
			seed.name = strings.ReplaceAll(seed.name, ":", "/")
			seeds = append(seeds, seed)
		}
	}
	var jobs []exportJob
	for _, seed := range seeds {
		full := seed.text()
		for i, cut := range boundaries(full, brokenCuts) {
			start := lineStart(full, cut)
			line := typedText{text: full[:start]}
			for _, r := range full[start:cut] {
				line.key(r)
			}
			rest := full[cut:]
			if end := strings.IndexByte(rest, '\n'); end >= 0 {
				rest = rest[end:]
			}
			for _, text := range []struct {
				how, text string
				cursor    int
			}{{"grown", full[:cut], cut}, {"line", line.text + line.closing() + rest, len(line.text)}} {
				id := fmt.Sprintf("broken/%s/%d-%s", seed.name, i+1, text.how)
				if !x.only.MatchString(id) {
					continue
				}
				jobs = append(jobs, exportJob{name: id, size: len(text.text), ask: func() {
					p := x.open(x.place(seed.files), exportState{ID: id, Files: seed.files, Document: seed.open,
						Open: map[string]string{seed.open: text.text}, Snippets: true})
					defer p.s.stopBg()
					at := protocol.TextDocumentPositionParams{TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(p.uri(seed.open))},
						Position: position(text.text, text.cursor)}
					p.askAll([]exportQuestion{p.askHover(at, true), p.askSignature(at, true)})
					trigger := ""
					if text.cursor > 0 && strings.Contains(completionTriggers, text.text[text.cursor-1:text.cursor]) {
						trigger = text.text[text.cursor-1 : text.cursor]
					}
					p.askInOrder([]exportQuestion{p.askCompletion(at, trigger)})
					p.askFile(seed.open, brokenStride)
					p.write()
				}})
			}
		}
	}
	return jobs
}

// --- edits --------------------------------------------------------------------------------

// edits are the states of one generated project whose entry, hub and leaf
// are open while each kind of edit is made and undone, all on one server.
func (x *lspExport) edits() []exportJob {
	if !x.wants("edits/") {
		return nil
	}
	return []exportJob{{name: "edits", size: 1 << 20, ask: func() {
		gen := projectgen.Generate(projectgen.Config{Seed: 3, Lines: 400})
		files, open := map[string]string{"nomi.toml": projectgen.Manifest}, map[string]string{}
		for key, text := range gen.Files {
			files[key+".nomi"] = text
		}
		keys := []string{gen.Entry, gen.Hub(), gen.Leaf()}
		for _, key := range keys {
			open[key+".nomi"] = gen.Files[key]
		}
		dir := x.place(files)
		state := exportState{Files: files, Open: open, Document: gen.Entry + ".nomi", Snippets: true}
		first := x.open(dir, state)
		defer first.s.stopBg()
		ask := func(id string) {
			if !x.only.MatchString(id) {
				return
			}
			now := state
			now.ID, now.Open = id, map[string]string{}
			for name, text := range open {
				now.Open[name] = text
			}
			p := x.program(first.s, dir, now)
			for _, key := range keys {
				p.askFile(key+".nomi", brokenStride)
			}
			p.write()
		}
		ask("edits/00-before")
		for i, kind := range append(slices.Clone(projectgen.EditKinds), projectgen.TypoLeaf, projectgen.TypoEntry) {
			key, text := gen.Edit(kind, 0)
			id := fmt.Sprintf("edits/%02d-%s", i+1, strings.ReplaceAll(strings.ReplaceAll(string(kind), ",", ""), " ", "-"))
			for _, step := range [][2]string{{"after", text}, {"undone", gen.Files[key]}} {
				uri := fileuri.FromPath(filepath.Join(dir, key+".nomi"))
				first.s.docs.Update(uri, step[1])
				first.s.docs.UpdateImportEdges(uri)
				first.s.docs.PropagateChange(uri)
				open[key+".nomi"] = step[1]
				for _, name := range sortedNames(open) {
					first.lower(name)
				}
				ask(id + "/" + step[0])
			}
		}
	}}}
}

// wants reports whether a program whose id starts with set may be kept, so
// that a set no program is kept of is not made: a pattern that starts with
// `^` and a letter names its set.
func (x *lspExport) wants(set string) bool {
	named, anchored := strings.CutPrefix(x.only.String(), "^")
	return !anchored || strings.HasPrefix(named, "(") || strings.HasPrefix(named, set)
}
