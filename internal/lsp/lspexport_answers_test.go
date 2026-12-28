package lsp

import (
	"cmp"
	"context"
	"fmt"
	"path"
	"regexp"
	"runtime"
	"slices"
	"sort"
	"strconv"
	"strings"
	"sync"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/token"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// The questions TestLSPExport asks and the form it writes each answer in.
// The README (lspexport_readme_test.go) says the same for a reader of the
// files. Each ask method puts its question to the handler and answers the
// function that writes the row, so that a file's questions can be asked
// several at once (askAll) and written in order.

// exportQuestion asks, and answers what writes the row, or nil for no row.
type exportQuestion func() (write func())

// exportStride is how many identifiers of a file stand between two that the
// costly questions are asked at.
const exportStride = 50

// exportLongText is the size of a text over which only some of the tokens
// that are no identifier are asked about, and a snippet is left out.
const exportLongText = 32 << 10

// askAll asks questions, several at once, and writes their rows in order.
func (p *exportProgram) askAll(questions []exportQuestion) {
	const chunk = 32
	writes := make([]func(), len(questions))
	var wg sync.WaitGroup
	for from := 0; from < len(questions); from += chunk {
		p.x.slots <- struct{}{}
		wg.Add(1)
		go func() {
			defer func() {
				if r := recover(); r != nil {
					p.x.t.Errorf("%s: %v\n%s", p.state.ID, r, stackOf())
				}
				<-p.x.slots
				wg.Done()
			}()
			for i := from; i < min(from+chunk, len(questions)); i++ {
				writes[i] = questions[i]()
			}
		}()
	}
	wg.Wait()
	for _, write := range writes {
		if write != nil {
			write()
		}
	}
}

func stackOf() []byte {
	buf := make([]byte, 1<<14)
	return buf[:runtime.Stack(buf, false)]
}

// askFile asks everything about the open document name: the questions about
// the whole of it, those of a name at every every-th identifier, and the
// costly ones at every exportStride-th of those. At every other token it asks
// for the hover and the definition, unless every is over 1.
func (p *exportProgram) askFile(name string, every int) {
	uri := p.uri(name)
	p.evaluateLiterals(uri)
	p.askDocument(uri)
	declared := p.declarations(uri)
	var questions, completions []exportQuestion
	asked := map[protocol.Position]bool{}
	last := map[token.TokenType]string{}
	idents, others := 0, 0
	// other asks about a place that is not an identifier's. A hover there
	// walks the whole file, and looks at each of its tokens for each lambda
	// a call is given, so a long text has only some asked.
	other := func(at protocol.TextDocumentPositionParams) {
		if every > 1 || asked[at.Position] {
			return
		}
		asked[at.Position] = true
		if others++; len(p.index(uri).content) <= exportLongText || (others-1)%exportStride == 0 {
			questions = append(questions, p.askHover(at, false), p.askDefinition(at, false))
		}
	}
	for _, tok := range lexer.Lex(p.index(uri).content) {
		switch tok.Type {
		case token.EOF, token.NEWLINE, token.COMMENT, token.DOC_COMMENT:
			continue
		}
		at := p.at(uri, tok.Line, tok.Col-len(tok.Tag))
		end := p.at(uri, tok.Line, tok.Col+len(tok.Lexeme))
		if tok.Type != token.IDENT && tok.Type != token.TYPE_IDENT {
			other(at)
			continue
		}
		if asked[at.Position] {
			continue
		}
		asked[at.Position] = true
		here := declared[analysis.Pos{Line: tok.Line, Col: tok.Col}]
		if idents++; (idents-1)%every != 0 && !here {
			continue
		}
		questions = append(questions, p.askHover(at, true), p.askDefinition(at, true), p.askTypeDefinition(at),
			p.askHighlight(at), p.askPrepareRename(at), p.askSignature(end, true))
		sampled := (idents-1)%(every*exportStride) == 0
		if here || sampled {
			to := "renamed"
			if tok.Type == token.TYPE_IDENT {
				to = "Renamed"
			}
			questions = append(questions, p.askReferences(at, true), p.askRename(at, to), p.askCalls(at))
			// A name the file has already, which the new one may collide with.
			if taken := last[tok.Type]; sampled && taken != "" && taken != tok.Lexeme {
				questions = append(questions, p.askRename(at, taken))
			}
			last[tok.Type] = tok.Lexeme
		}
		if sampled {
			line := protocol.Range{Start: protocol.Position{Line: at.Position.Line}, End: protocol.Position{Line: at.Position.Line}}
			questions = append(questions,
				p.askAction(uri, protocol.Range{Start: at.Position, End: at.Position}, nil, protocol.CodeActionKindRefactor),
				p.askInlineValues(uri, p.whole(uri), line))
			completions = append(completions, p.askCompletion(end, ""))
		}
		questions = append(questions, p.askImplementation(at))
	}
	// The MessageFormat of phrases and the code of attached tests are
	// inside other tokens; the semantic tokens name their parts.
	for _, at := range p.semanticPositions(uri) {
		other(at)
	}
	// A call's arguments start after each of these, and a string or a
	// comment may hold them too.
	if every == 1 {
		for i, line := range strings.Split(p.index(uri).content, "\n") {
			for col := range len(line) {
				if line[col] == '(' || line[col] == ',' {
					questions = append(questions, p.askSignature(p.at(uri, i+1, col+2), false))
				}
			}
		}
	}
	p.askAll(questions)
	p.askInOrder(completions)
}

// askInOrder asks questions one after another, as completions are: the
// server resolves the items of its last one only.
func (p *exportProgram) askInOrder(questions []exportQuestion) {
	for _, ask := range questions {
		if write := ask(); write != nil {
			write()
		}
	}
}

// askDocument asks the questions about the whole of the document at uri.
func (p *exportProgram) askDocument(uri string) {
	diags := p.askDiagnostics(uri)
	doc := protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)}
	questions := []exportQuestion{p.askSymbols(doc), p.askTokens(doc), p.askHints(uri, p.whole(uri)), p.askLenses(doc), p.askLinks(doc), p.askFormatting(doc)}
	for _, d := range diags {
		questions = append(questions, p.askAction(uri, d.Range, []protocol.Diagnostic{d}, protocol.CodeActionKindQuickFix))
	}
	questions = append(questions, p.askAction(uri, p.whole(uri), diags, protocol.CodeActionKindSource))
	p.askAll(questions)
}

// whole is the range of all of the document at uri.
func (p *exportProgram) whole(uri string) protocol.Range {
	return fullDocumentRange(p.index(uri).content)
}

// declarations are the places the document at uri declares a name at.
func (p *exportProgram) declarations(uri string) map[analysis.Pos]bool {
	defer p.s.docs.View()()
	out := map[analysis.Pos]bool{}
	if snap := p.s.docs.Snapshot(uri); snap != nil && snap.Analysis != nil {
		for at := range snap.Analysis.Definitions {
			out[at] = true
		}
	}
	return out
}

// semanticPositions are the starts of the document's semantic tokens.
func (p *exportProgram) semanticPositions(uri string) []protocol.TextDocumentPositionParams {
	doc := protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)}
	toks, _ := p.s.textDocumentSemanticTokensFull(nil, &protocol.SemanticTokensParams{TextDocument: doc})
	if toks == nil {
		return nil
	}
	var out []protocol.TextDocumentPositionParams
	for _, tok := range decodeSemanticTokenData(toks.Data) {
		out = append(out, protocol.TextDocumentPositionParams{TextDocument: doc, Position: protocol.Position{Line: uint32(tok.line), Character: uint32(tok.col)}})
	}
	return out
}

// evaluateLiterals evaluates the document's typed literals before a hover
// shows them. The server gives each a time limit, and all of them with the
// program's load another, which a loaded machine can pass. One that met a
// limit is tried again. A literal may also use up its steps each time, so
// its own limit is an answer after ten tries.
func (p *exportProgram) evaluateLiterals(uri string) {
	defer p.s.docs.View()()
	snap := p.s.docs.Snapshot(uri)
	if snap == nil || snap.Analysis == nil {
		return
	}
	lits := staticLiterals(snap.Content, snap.Analysis)
	for try := range 200 {
		if len(lits) == 0 {
			return
		}
		results := evaluateLiterals(context.Background(), uriToPath(uri), snap.Content, lits)
		p.s.literals.store(uri, snap.Content, lits, results)
		lits = slices.DeleteFunc(lits, func(lit staticLiteral) bool {
			why := results[lit.key].why
			return why != "budget" && (why != "limit" || try >= 9)
		})
	}
	p.x.t.Errorf("%s: %d typed literals got no time to be evaluated", p.in(uri, ""), len(lits))
}

// --- questions at a position -------------------------------------------------------

// at is the position of a byte column of a line, both from 1, of the
// document at uri.
func (p *exportProgram) at(uri string, line, col int) protocol.TextDocumentPositionParams {
	return protocol.TextDocumentPositionParams{
		TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)},
		Position:     protocol.Position{Line: uint32(line - 1), Character: p.index(uri).utf16Col(uint32(line-1), uint32(col-1))},
	}
}

// place is a request's position as rows write it.
func (p *exportProgram) place(at protocol.TextDocumentPositionParams) string {
	uri := string(at.TextDocument.URI)
	return p.in(uri, p.pos(uri, at.Position))
}

// askHover asks for the hover at at. Here and in the other questions with
// named, a null answer is written only when named.
func (p *exportProgram) askHover(at protocol.TextDocumentPositionParams, named bool) exportQuestion {
	return func() func() {
		h, err := p.s.textDocumentHover(nil, &protocol.HoverParams{TextDocumentPositionParams: at})
		if h == nil && err == nil && !named {
			return nil
		}
		return func() {
			if h == nil {
				p.row("hover", p.place(at), nil, err)
				return
			}
			var answer struct {
				Range string `json:"range,omitempty"`
				Text  int    `json:"text"`
			}
			if h.Range != nil {
				answer.Range = p.span(string(at.TextDocument.URI), *h.Range)
			}
			answer.Text = p.text(exportReachedFrom.ReplaceAllString(markupText(h.Contents), ""))
			p.row("hover", p.place(at), answer, err)
		}
	}
}

// exportReachedFrom is a line of the hover on an effect in a nomi.toml,
// under each call that has it: one way to reach the call, which can be
// another one each time it is asked for.
var exportReachedFrom = regexp.MustCompile(`(?m)^    reached from .*\n`)

// markupText is the text of a hover's contents or an item's documentation.
func markupText(contents any) string {
	switch v := contents.(type) {
	case protocol.MarkupContent:
		return v.Value
	case string:
		return v
	}
	panic(fmt.Sprintf("a text of type %T is one this export does not know", contents))
}

// askLocations asks a question whose answer is locations.
func (p *exportProgram) askLocations(kind string, at protocol.TextDocumentPositionParams, named bool, ask func() (any, error), asked ...exportAsked) exportQuestion {
	return func() func() {
		answer, err := ask()
		if !named && answer == nil && err == nil {
			return nil
		}
		return func() { p.row(kind, p.place(at), p.anyLocations(answer), err, asked...) }
	}
}

func (p *exportProgram) askDefinition(at protocol.TextDocumentPositionParams, named bool) exportQuestion {
	return p.askLocations("definition", at, named, func() (any, error) {
		return p.s.textDocumentDefinition(nil, &protocol.DefinitionParams{TextDocumentPositionParams: at})
	})
}

func (p *exportProgram) askTypeDefinition(at protocol.TextDocumentPositionParams) exportQuestion {
	return p.askLocations("type_definition", at, true, func() (any, error) {
		return p.s.textDocumentTypeDefinition(nil, &protocol.TypeDefinitionParams{TextDocumentPositionParams: at})
	})
}

func (p *exportProgram) askImplementation(at protocol.TextDocumentPositionParams) exportQuestion {
	return p.askLocations("implementation", at, true, func() (any, error) {
		return p.s.textDocumentImplementation(nil, &protocol.ImplementationParams{TextDocumentPositionParams: at})
	})
}

func (p *exportProgram) askReferences(at protocol.TextDocumentPositionParams, declaration bool) exportQuestion {
	return p.askLocations("references", at, true, func() (any, error) {
		return p.s.textDocumentReferences(nil, &protocol.ReferenceParams{TextDocumentPositionParams: at, Context: protocol.ReferenceContext{IncludeDeclaration: declaration}})
	}, exportAsked{"declaration", declaration})
}

// askHighlight's answer is the ranges, `=` after one that writes the name.
func (p *exportProgram) askHighlight(at protocol.TextDocumentPositionParams) exportQuestion {
	return func() func() {
		hs, err := p.s.textDocumentDocumentHighlight(nil, &protocol.DocumentHighlightParams{TextDocumentPositionParams: at})
		return func() {
			var answer []string
			for _, h := range hs {
				place := p.span(string(at.TextDocument.URI), h.Range)
				if h.Kind != nil && *h.Kind == protocol.DocumentHighlightKindWrite {
					place += "="
				}
				answer = append(answer, place)
			}
			p.row("highlight", p.place(at), answer, err)
		}
	}
}

func (p *exportProgram) askPrepareRename(at protocol.TextDocumentPositionParams) exportQuestion {
	return func() func() {
		pr, err := p.s.textDocumentPrepareRename(nil, &protocol.PrepareRenameParams{TextDocumentPositionParams: at})
		return func() {
			var answer any
			if pr != nil {
				r := pr.(protocol.RangeWithPlaceholder)
				answer = map[string]string{"range": p.span(string(at.TextDocument.URI), r.Range), "name": r.Placeholder}
			}
			p.row("prepare_rename", p.place(at), answer, err)
		}
	}
}

func (p *exportProgram) askRename(at protocol.TextDocumentPositionParams, to string) exportQuestion {
	return func() func() {
		edit, err := p.s.textDocumentRename(nil, &protocol.RenameParams{TextDocumentPositionParams: at, NewName: to})
		return func() { p.row("rename", p.place(at), p.edits(edit), err, exportAsked{"to", to}) }
	}
}

// askSignature's answer has the signatures as a number, since one call is
// asked about at each of its arguments.
func (p *exportProgram) askSignature(at protocol.TextDocumentPositionParams, named bool) exportQuestion {
	type signature struct {
		Label      string   `json:"label"`
		Parameters []string `json:"parameters"`
		Doc        string   `json:"doc,omitempty"`
	}
	return func() func() {
		h, err := p.s.textDocumentSignatureHelp(nil, &protocol.SignatureHelpParams{TextDocumentPositionParams: at})
		if h == nil && err == nil && !named {
			return nil
		}
		return func() {
			if h == nil {
				p.row("signature", p.place(at), nil, err)
				return
			}
			sigs := make([]signature, len(h.Signatures))
			for i, s := range h.Signatures {
				sigs[i] = signature{Label: s.Label, Parameters: []string{}}
				for _, param := range s.Parameters {
					sigs[i].Parameters = append(sigs[i].Parameters, param.Label.(string))
				}
				if s.Documentation != nil {
					sigs[i].Doc = p.strip.Replace(markupText(s.Documentation))
				}
			}
			p.row("signature", p.place(at), map[string]any{"signatures": p.number("signatures", "signatures", sigs), "active": h.ActiveSignature, "parameter": h.ActiveParameter}, err)
		}
	}
}

// exportCall is a call hierarchy item.
type exportCall struct {
	Name   string `json:"name"`
	Kind   int    `json:"kind"`
	Detail string `json:"detail,omitempty"`
	At     string `json:"at"`
	Range  string `json:"range"`
}

func (p *exportProgram) call(item protocol.CallHierarchyItem) exportCall {
	uri := string(item.URI)
	c := exportCall{Name: item.Name, Kind: int(item.Kind), At: p.in(uri, p.span(uri, item.SelectionRange)), Range: p.span(uri, item.Range)}
	if item.Detail != nil {
		c.Detail = p.strip.Replace(*item.Detail)
	}
	return c
}

func (p *exportProgram) spans(uri string, ranges []protocol.Range) []string {
	ranges = slices.Clone(ranges)
	sort.Slice(ranges, func(i, j int) bool { return posBefore(ranges[i].Start, ranges[j].Start) })
	out := make([]string, len(ranges))
	for i, r := range ranges {
		out[i] = p.span(uri, r)
	}
	return out
}

// askCalls asks for the function at at, and for its callers and callees. It
// writes no row where there is no function.
func (p *exportProgram) askCalls(at protocol.TextDocumentPositionParams) exportQuestion {
	return func() func() {
		items, err := p.s.textDocumentPrepareCallHierarchy(nil, &protocol.CallHierarchyPrepareParams{TextDocumentPositionParams: at})
		if len(items) == 0 && err == nil {
			return nil
		}
		writes := make([]func(), len(items))
		for i, item := range items {
			writes[i] = p.askCallsOf(item)()
		}
		return func() {
			answer := make([]exportCall, len(items))
			for i, item := range items {
				answer[i] = p.call(item)
			}
			p.row("calls", p.place(at), answer, err)
			for _, write := range writes {
				write()
			}
		}
	}
}

// askCallsOf asks for the callers and the callees of item.
func (p *exportProgram) askCallsOf(item protocol.CallHierarchyItem) exportQuestion {
	incoming, outgoing := p.askIncoming(item), p.askOutgoing(item)
	return func() func() {
		in, out := incoming(), outgoing()
		return func() { in(); out() }
	}
}

// exportCalls is one caller or callee with the calls, which are in the
// caller's file.
type exportCalls struct {
	exportCall
	Calls []string `json:"calls"`
}

func (p *exportProgram) callsRow(kind string, item protocol.CallHierarchyItem, calls []exportCalls, err error) {
	sort.SliceStable(calls, func(i, j int) bool { return exportJSON(calls[i]) < exportJSON(calls[j]) })
	p.row(kind, p.call(item).At, calls, err)
}

func (p *exportProgram) askIncoming(item protocol.CallHierarchyItem) exportQuestion {
	return func() func() {
		in, err := p.s.callHierarchyIncomingCalls(nil, &protocol.CallHierarchyIncomingCallsParams{Item: item})
		return func() {
			calls := []exportCalls{}
			for _, c := range in {
				calls = append(calls, exportCalls{p.call(c.From), p.spans(string(c.From.URI), c.FromRanges)})
			}
			p.callsRow("incoming_calls", item, calls, err)
		}
	}
}

func (p *exportProgram) askOutgoing(item protocol.CallHierarchyItem) exportQuestion {
	return func() func() {
		out, err := p.s.callHierarchyOutgoingCalls(nil, &protocol.CallHierarchyOutgoingCallsParams{Item: item})
		return func() {
			calls := []exportCalls{}
			for _, c := range out {
				calls = append(calls, exportCalls{p.call(c.To), p.spans(string(item.URI), c.FromRanges)})
			}
			p.callsRow("outgoing_calls", item, calls, err)
		}
	}
}

// --- completion ----------------------------------------------------------------------

// exportItem is one completion item. Its range is left out when it is the
// one the row gives.
type exportItem struct {
	Label      string     `json:"label"`
	Kind       int        `json:"kind"`
	Detail     string     `json:"detail,omitempty"`
	Text       string     `json:"text"`
	Range      string     `json:"range,omitempty"`
	Snippet    bool       `json:"snippet,omitempty"`
	Indent     int        `json:"indent,omitempty"`
	Filter     string     `json:"filter,omitempty"`
	Additional [][]string `json:"additional,omitempty"`
}

// exportResolveStride is how many items of a completion stand between two
// that are resolved.
const exportResolveStride = 25

// askCompletion asks for completion at at, opened by the character trigger
// or by hand, and resolves one item in exportResolveStride.
func (p *exportProgram) askCompletion(at protocol.TextDocumentPositionParams, trigger string) exportQuestion {
	return func() func() {
		params := &protocol.CompletionParams{TextDocumentPositionParams: at}
		var asked []exportAsked
		if trigger != "" {
			params.Context = &protocol.CompletionContext{TriggerKind: protocol.CompletionTriggerKindTriggerCharacter, TriggerCharacter: &trigger}
			asked = append(asked, exportAsked{"trigger", trigger})
		}
		res, err := p.s.textDocumentCompletion(nil, params)
		var items []protocol.CompletionItem
		incomplete := false
		switch v := res.(type) {
		case nil:
		case *protocol.CompletionList:
			items, incomplete = v.Items, v.IsIncomplete
		default:
			panic(fmt.Sprintf("a completion of type %T is one this export does not know", res))
		}
		docs := map[int]string{}
		for i := 0; i < len(items); i += exportResolveStride {
			item := items[i]
			resolved, err := p.s.completionItemResolve(nil, &item)
			if err != nil {
				panic(err)
			}
			if resolved.Documentation != nil {
				docs[i] = markupText(resolved.Documentation)
			}
		}
		return func() {
			if res == nil {
				p.row("completion", p.place(at), nil, err, asked...)
				return
			}
			uri := string(at.TextDocument.URI)
			var answer struct {
				Incomplete bool   `json:"incomplete,omitempty"`
				Range      string `json:"range,omitempty"`
				Items      []int  `json:"items"`
			}
			answer.Incomplete, answer.Items = incomplete, []int{}
			for i, item := range items {
				edit := item.TextEdit.(protocol.TextEdit)
				if i == 0 {
					answer.Range = p.span(uri, edit.Range)
				}
				n := p.number("items", "item", p.item(uri, answer.Range, item))
				answer.Items = append(answer.Items, n)
			}
			p.row("completion", p.place(at), answer, err, asked...)
			for i := 0; i < len(items); i += exportResolveStride {
				var doc any
				if text, ok := docs[i]; ok {
					doc = p.text(text)
				}
				p.row("resolve", p.place(at), doc, nil, append(slices.Clone(asked), exportAsked{"item", answer.Items[i]})...)
			}
		}
	}
}

func (p *exportProgram) item(uri, common string, item protocol.CompletionItem) exportItem {
	edit := item.TextEdit.(protocol.TextEdit)
	out := exportItem{Label: item.Label, Text: edit.NewText, Range: p.span(uri, edit.Range)}
	if out.Range == common {
		out.Range = ""
	}
	if item.Kind != nil {
		out.Kind = int(*item.Kind)
	}
	if item.Detail != nil {
		out.Detail = p.strip.Replace(*item.Detail)
	}
	if item.InsertTextFormat != nil {
		out.Snippet = *item.InsertTextFormat == protocol.InsertTextFormatSnippet
	}
	if item.InsertTextMode != nil {
		out.Indent = int(*item.InsertTextMode)
	}
	if item.FilterText != nil {
		out.Filter = *item.FilterText
	}
	out.Additional = p.textEdits(uri, item.AdditionalTextEdits)
	return out
}

// --- edits and code actions -------------------------------------------------------------

// textEdits are edits of the file at uri as pairs of a place and the text
// put there, in order of place.
func (p *exportProgram) textEdits(uri string, edits []protocol.TextEdit) [][]string {
	edits = slices.Clone(edits)
	sort.SliceStable(edits, func(i, j int) bool { return posBefore(edits[i].Range.Start, edits[j].Range.Start) })
	var out [][]string
	for _, e := range edits {
		out = append(out, []string{p.in(uri, p.span(uri, e.Range)), e.NewText})
	}
	return out
}

// edits are every edit of edit, file by file in order, and the files it
// creates, each a place with no second part.
func (p *exportProgram) edits(edit *protocol.WorkspaceEdit) any {
	if edit == nil {
		return nil
	}
	out := [][]string{}
	for _, uri := range sortedNames(byFile(edit.Changes)) {
		out = append(out, p.textEdits(uri, edit.Changes[protocol.DocumentUri(uri)])...)
	}
	for _, change := range edit.DocumentChanges {
		switch c := change.(type) {
		case protocol.CreateFile:
			out = append(out, []string{p.file(string(c.URI))})
		case protocol.TextDocumentEdit:
			for _, e := range c.Edits {
				out = append(out, p.textEdits(string(c.TextDocument.URI), []protocol.TextEdit{e.(protocol.TextEdit)})...)
			}
		default:
			panic(fmt.Sprintf("a change of type %T is one this export does not know", change))
		}
	}
	return out
}

func byFile(changes map[protocol.DocumentUri][]protocol.TextEdit) map[string]bool {
	out := map[string]bool{}
	for uri := range changes {
		out[string(uri)] = true
	}
	return out
}

// askAction asks for the code actions of the kinds only over a range of the
// document at uri, given diags.
func (p *exportProgram) askAction(uri string, r protocol.Range, diags []protocol.Diagnostic, only ...protocol.CodeActionKind) exportQuestion {
	type action struct {
		Title     string `json:"title"`
		Kind      string `json:"kind"`
		Preferred bool   `json:"preferred,omitempty"`
		Edits     any    `json:"edits"`
	}
	return func() func() {
		if diags == nil {
			diags = []protocol.Diagnostic{}
		}
		res, err := p.s.textDocumentCodeAction(nil, &protocol.CodeActionParams{
			TextDocument: protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)}, Range: r,
			Context: protocol.CodeActionContext{Diagnostics: diags, Only: only},
		})
		return func() {
			answer := []action{}
			if res != nil {
				for _, a := range res.([]protocol.CodeAction) {
					out := action{Title: p.strip.Replace(a.Title), Edits: p.edits(a.Edit), Preferred: a.IsPreferred != nil && *a.IsPreferred}
					if a.Kind != nil {
						out.Kind = string(*a.Kind)
					}
					if a.Command != nil {
						panic("a code action with a command is one this export does not know")
					}
					answer = append(answer, out)
				}
			}
			asked := []exportAsked{{"only", append([]protocol.CodeActionKind{}, only...)}}
			if len(diags) > 0 {
				asked = append(asked, exportAsked{"diagnostics", p.diagnostics(uri, diags)})
			}
			p.row("code_action", p.in(uri, p.span(uri, r)), answer, err, asked...)
		}
	}
}

// --- questions about a document ------------------------------------------------------------

// exportDiagnostic is one diagnostic.
type exportDiagnostic struct {
	Range    string     `json:"range"`
	Severity int        `json:"severity"`
	Code     any        `json:"code,omitempty"`
	Source   string     `json:"source,omitempty"`
	Message  string     `json:"message"`
	Tags     []int      `json:"tags,omitempty"`
	Related  [][]string `json:"related,omitempty"`
}

func (p *exportProgram) diagnostics(uri string, diags []protocol.Diagnostic) []exportDiagnostic {
	out := []exportDiagnostic{}
	for _, d := range diags {
		e := exportDiagnostic{Range: p.span(uri, d.Range), Message: p.strip.Replace(d.Message)}
		if d.Severity != nil {
			e.Severity = int(*d.Severity)
		}
		if d.Code != nil {
			e.Code = d.Code.Value
		}
		if d.Source != nil {
			e.Source = *d.Source
		}
		for _, tag := range d.Tags {
			e.Tags = append(e.Tags, int(tag))
		}
		for _, r := range d.RelatedInformation {
			in := string(r.Location.URI)
			e.Related = append(e.Related, []string{p.in(in, p.span(in, r.Location.Range)), p.strip.Replace(r.Message)})
		}
		out = append(out, e)
	}
	return out
}

// askDiagnostics writes what the server publishes for the document at uri,
// and answers it.
func (p *exportProgram) askDiagnostics(uri string) []protocol.Diagnostic {
	published := p.published(uri)
	p.row("diagnostics", p.in(uri, ""), p.diagnostics(uri, published), nil)
	return published
}

// published are the diagnostics the server publishes for the document at
// uri.
func (p *exportProgram) published(uri string) []protocol.Diagnostic {
	var published []protocol.Diagnostic
	p.s.publish(func(_ string, params any) {
		if d := params.(*protocol.PublishDiagnosticsParams); string(d.URI) == uri {
			published = d.Diagnostics
		}
	}, uri)
	return published
}

// askInputs writes the diagnostics in the project's files that are not Nomi.
func (p *exportProgram) askInputs() {
	d := &p.s.inputDiags
	d.mu.Lock()
	inputs := map[string][]protocol.Diagnostic{}
	for uri := range d.bySource {
		if merged := d.merged(uri); len(merged) > 0 {
			inputs[uri] = merged
		}
	}
	d.mu.Unlock()
	for _, uri := range sortedNames(inputs) {
		p.row("diagnostics", p.file(uri), p.diagnostics(uri, inputs[uri]), nil)
		for _, diag := range inputs[uri] {
			if write := p.askAction(uri, diag.Range, []protocol.Diagnostic{diag}, protocol.CodeActionKindQuickFix)(); write != nil {
				write()
			}
		}
	}
}

// exportSymbol is one symbol of a document, or of the project with At.
type exportSymbol struct {
	Name     string         `json:"name"`
	Kind     int            `json:"kind"`
	Detail   string         `json:"detail,omitempty"`
	At       string         `json:"at"`
	Range    string         `json:"range,omitempty"`
	Children []exportSymbol `json:"children,omitempty"`
}

func (p *exportProgram) symbols(uri string, syms []protocol.DocumentSymbol) []exportSymbol {
	out := []exportSymbol{}
	for _, sym := range syms {
		s := exportSymbol{Name: sym.Name, Kind: int(sym.Kind), At: p.span(uri, sym.SelectionRange), Range: p.span(uri, sym.Range)}
		if sym.Detail != nil {
			s.Detail = *sym.Detail
		}
		if len(sym.Children) > 0 {
			s.Children = p.symbols(uri, sym.Children)
		}
		out = append(out, s)
	}
	return out
}

func (p *exportProgram) askSymbols(doc protocol.TextDocumentIdentifier) exportQuestion {
	return func() func() {
		res, err := p.s.textDocumentDocumentSymbol(nil, &protocol.DocumentSymbolParams{TextDocument: doc})
		return func() {
			var answer any
			if res != nil {
				answer = p.symbols(string(doc.URI), res.([]protocol.DocumentSymbol))
			}
			p.row("symbols", p.in(string(doc.URI), ""), answer, err)
		}
	}
}

// askTokens writes one semantic token as its range, its type and its
// modifiers.
func (p *exportProgram) askTokens(doc protocol.TextDocumentIdentifier) exportQuestion {
	return func() func() {
		res, err := p.s.textDocumentSemanticTokensFull(nil, &protocol.SemanticTokensParams{TextDocument: doc})
		return func() {
			var answer any
			if res != nil {
				toks := [][]string{}
				for _, tok := range decodeSemanticTokenData(res.Data) {
					start := protocol.Position{Line: uint32(tok.line), Character: uint32(tok.col)}
					end := protocol.Position{Line: start.Line, Character: uint32(tok.col + tok.length)}
					row := []string{p.span(string(doc.URI), protocol.Range{Start: start, End: end}), tokenTypes[tok.tokenType]}
					for bit, name := range tokenModifiers {
						if tok.modifiers&(1<<bit) != 0 {
							row = append(row, name)
						}
					}
					toks = append(toks, row)
				}
				answer = toks
			}
			p.row("tokens", p.in(string(doc.URI), ""), answer, err)
		}
	}
}

func (p *exportProgram) askHints(uri string, r protocol.Range) exportQuestion {
	type hint struct {
		At      string `json:"at"`
		Label   string `json:"label"`
		Kind    int    `json:"kind,omitempty"`
		Tooltip string `json:"tooltip,omitempty"`
		Left    bool   `json:"left,omitempty"`
		Right   bool   `json:"right,omitempty"`
	}
	return func() func() {
		var params InlayHintParams
		params.TextDocument.URI = uri
		params.Range.Start.Line, params.Range.Start.Character = r.Start.Line, r.Start.Character
		params.Range.End.Line, params.Range.End.Character = r.End.Line, r.End.Character
		hints, err := p.s.textDocumentInlayHint(nil, &params)
		return func() {
			answer := []hint{}
			for _, h := range hints {
				out := hint{At: p.pos(uri, protocol.Position{Line: h.Position.Line, Character: h.Position.Character}), Label: h.Label,
					Tooltip: p.strip.Replace(h.Tooltip), Left: h.PaddingLeft, Right: h.PaddingRight}
				if h.Kind != nil {
					out.Kind = int(*h.Kind)
				}
				answer = append(answer, out)
			}
			p.row("hints", p.in(uri, ""), answer, err, exportAsked{"range", p.span(uri, r)})
		}
	}
}

func (p *exportProgram) askLenses(doc protocol.TextDocumentIdentifier) exportQuestion {
	type lens struct {
		Range     string `json:"range"`
		Title     string `json:"title"`
		Command   string `json:"command"`
		Arguments []any  `json:"arguments"`
	}
	return func() func() {
		lenses, err := p.s.textDocumentCodeLens(nil, &protocol.CodeLensParams{TextDocument: doc})
		return func() {
			answer := []lens{}
			for _, l := range lenses {
				out := lens{Range: p.span(string(doc.URI), l.Range), Title: l.Command.Title, Command: l.Command.Command}
				for _, arg := range l.Command.Arguments {
					if uri, ok := arg.(string); ok {
						arg = p.file(uri)
					}
					out.Arguments = append(out.Arguments, arg)
				}
				answer = append(answer, out)
			}
			p.row("lenses", p.in(string(doc.URI), ""), answer, err)
		}
	}
}

// askLinks writes one link as its range and the file it opens.
func (p *exportProgram) askLinks(doc protocol.TextDocumentIdentifier) exportQuestion {
	return func() func() {
		links, err := p.s.textDocumentDocumentLink(nil, &protocol.DocumentLinkParams{TextDocument: doc})
		return func() {
			answer := [][]string{}
			for _, l := range links {
				answer = append(answer, []string{p.span(string(doc.URI), l.Range), p.file(string(*l.Target))})
			}
			p.row("links", p.in(string(doc.URI), ""), answer, err)
		}
	}
}

func (p *exportProgram) askFormatting(doc protocol.TextDocumentIdentifier) exportQuestion {
	return func() func() {
		edits, err := p.s.textDocumentFormatting(nil, &protocol.DocumentFormattingParams{TextDocument: doc, Options: protocol.FormattingOptions{"tabSize": 4, "insertSpaces": true}})
		return func() {
			var answer any
			if edits != nil {
				answer = p.textEdits(string(doc.URI), edits)
			}
			p.row("formatting", p.in(string(doc.URI), ""), answer, err)
		}
	}
}

// askInlineValues asks for the values of a program paused at stopped. The
// server shows a name once on a line, at whichever of its places there a Go
// map gives first, so an answer has the line and not the column.
func (p *exportProgram) askInlineValues(uri string, r, stopped protocol.Range) exportQuestion {
	return func() func() {
		params := &InlineValueParams{Range: r, Context: InlineValueContext{FrameID: 1, StoppedLocation: stopped}}
		params.TextDocument.URI = protocol.DocumentUri(uri)
		values, err := p.s.textDocumentInlineValue(nil, params)
		return func() {
			slices.SortFunc(values, func(a, b InlineValueVariableLookup) int {
				return cmp.Or(cmp.Compare(a.Range.Start.Line, b.Range.Start.Line), strings.Compare(a.VariableName, b.VariableName))
			})
			answer := [][]string{}
			for _, v := range values {
				answer = append(answer, []string{strconv.Itoa(int(v.Range.Start.Line) + 1), v.VariableName})
			}
			p.row("inline_values", p.in(uri, p.span(uri, stopped)), answer, err, exportAsked{"range", p.span(uri, r)})
		}
	}
}

// --- questions about a project ----------------------------------------------------------------

// exportQueries are the workspace symbol queries asked of each project: all
// of it, characters in order, and two cases of a letter.
var exportQueries = []string{"", "new", "prs", "ER"}

// askProject asks the questions about the whole of the project, whose Nomi
// files are docs, and about each of its TOML files.
func (p *exportProgram) askProject(docs, tomls []string) {
	for _, doc := range docs {
		p.lower(doc)
		p.s.publish(func(string, any) {}, p.uri(doc))
	}
	var questions []exportQuestion
	for _, query := range exportQueries {
		questions = append(questions, p.askWorkspaceSymbols(query))
	}
	folders := map[string]bool{}
	for _, doc := range docs {
		dir, name := path.Split(doc)
		questions = append(questions, p.askFileRename([][2]string{{doc, dir + "renamed_" + name}}),
			p.askFileRename([][2]string{{doc, "moved/" + name}}))
		for dir = path.Dir(doc); dir != "."; dir = path.Dir(dir) {
			folders[dir] = true
		}
	}
	for _, dir := range sortedNames(folders) {
		questions = append(questions, p.askFileRename([][2]string{{dir, dir + "_renamed"}}))
	}
	if len(docs) > 1 {
		questions = append(questions, p.askFileRename([][2]string{{docs[0], "moved/" + path.Base(docs[0])}, {docs[1], "moved/" + path.Base(docs[1])}}))
	}
	p.askAll(questions)
	p.publishManifests(tomls)
	for _, name := range tomls {
		uri := p.uri(name)
		if isManifestURI(uri) || p.s.catalogAt(uri) != nil {
			p.askInput(uri)
		}
	}
	p.askInputs()
}

// publishManifests publishes what the server says of the manifests among
// names, as when they are open.
func (p *exportProgram) publishManifests(names []string) {
	for _, name := range names {
		uri := p.uri(name)
		if !isManifestURI(uri) {
			continue
		}
		text, _ := p.s.contentForURI(protocol.DocumentUri(uri))
		p.s.publishManifestText(uri, text)
		if !isWorkspaceURI(uri) {
			p.s.unused.opened(uri)
			p.s.publishUnused(uri, 0)
		}
	}
}

// exportWord is a name or a value of a TOML file.
var exportWord = regexp.MustCompile(`[\p{L}\p{N}_:.-]+`)

// askInput asks about the manifest or catalog at uri at each of its words.
func (p *exportProgram) askInput(uri string) {
	doc := protocol.TextDocumentIdentifier{URI: protocol.DocumentUri(uri)}
	questions := []exportQuestion{p.askTokens(doc)}
	var completions []exportQuestion
	for i, line := range strings.Split(p.index(uri).content, "\n") {
		for _, word := range exportWord.FindAllStringIndex(line, -1) {
			at := p.at(uri, i+1, word[0]+1)
			questions = append(questions, p.askHover(at, true), p.askDefinition(at, true), p.askReferences(at, true))
			completions = append(completions, p.askCompletion(p.at(uri, i+1, word[1]+1), ""))
		}
	}
	p.askAll(questions)
	p.askInOrder(completions)
}

func (p *exportProgram) askWorkspaceSymbols(query string) exportQuestion {
	return func() func() {
		syms, err := p.s.workspaceSymbol(nil, &protocol.WorkspaceSymbolParams{Query: query})
		return func() {
			answer := []exportSymbol{}
			for _, s := range syms {
				uri := string(s.Location.URI)
				answer = append(answer, exportSymbol{Name: s.Name, Kind: int(s.Kind), At: p.in(uri, p.span(uri, s.Location.Range))})
			}
			p.row("workspace_symbols", "", answer, err, exportAsked{"query", query})
		}
	}
}

// askFileRename asks for the edits a move of files makes, each a pair of
// names in the project.
func (p *exportProgram) askFileRename(moves [][2]string) exportQuestion {
	return func() func() {
		params := &protocol.RenameFilesParams{}
		for _, m := range moves {
			params.Files = append(params.Files, protocol.FileRename{OldURI: p.uri(m[0]), NewURI: p.uri(m[1])})
		}
		edit, err := p.s.workspaceWillRenameFiles(nil, params)
		return func() { p.row("file_rename", "", p.edits(edit), err, exportAsked{"files", moves}) }
	}
}
