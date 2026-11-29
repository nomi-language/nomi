package lsp

import (
	"fmt"
	"strings"
	"sync"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/completion"
	"github.com/nomi-language/nomi/internal/textpos"

	"github.com/tliron/glsp"
	protocol "github.com/tliron/glsp/protocol_3_16"
)

// textDocumentCompletion answers from internal/completion in a Nomi
// document, from manifestCompletion in a nomi.toml and from
// catalogCompletion in a catalog. A Nomi document's items are completion's,
// turned into the protocol's: positions in UTF-16 columns, a sort text
// that keeps completion's ranking, the import an item adds as an edit, and
// the documentation left for completionItem/resolve.
func (s *Server) textDocumentCompletion(gctx *glsp.Context, params *protocol.CompletionParams) (any, error) {
	uri := string(params.TextDocument.URI)
	if isManifestURI(uri) {
		text, _ := s.contentForURI(params.TextDocument.URI)
		if items := s.manifestCompletion(uri, text, params.Position); len(items) > 0 {
			return &protocol.CompletionList{Items: items}, nil
		}
		return nil, nil
	}
	if isInputURI(uri) {
		if d := s.catalogAt(uri); d != nil {
			if items := s.catalogCompletion(d, params.Position); len(items) > 0 {
				return &protocol.CompletionList{Items: items}, nil
			}
		}
		return nil, nil
	}
	snap := s.requestDoc(gctx, uri)
	if snap == nil {
		return nil, nil
	}
	// The request reads the latest text throughout, and names, scopes and
	// types from the latest finished analysis, which may be of an older
	// text (rpc.go's requestFreshness); completion maps between the two.
	lines := s.lines.get(uri, snap.Text)
	pos := analysis.Pos{
		Line: int(params.Position.Line) + 1,
		Col:  lines.byteCol(params.Position.Line, params.Position.Character),
	}
	env := s.completionEnv()
	env.ModuleText = func(key string) (string, bool) { return s.contentForURI(s.moduleKeyToURI(key, uri)) }
	res := completion.Complete(env, snap, lines.starts, pos, triggerCharacter(params))
	if res == nil {
		return nil, nil
	}
	return &protocol.CompletionList{IsIncomplete: res.Incomplete, Items: s.protocolItems(res, snap.Text, lines)}, nil
}

// completionEnv is what completion reads of the server: its documents, its
// stdlib and whether the client inserts snippets.
func (s *Server) completionEnv() completion.Env {
	return completion.Env{Docs: s.docs, Std: s.std, Snippets: s.snippetSupport}
}

// triggerCharacter is the character that opened the request, or "" for an
// explicit or typed-word request.
func triggerCharacter(params *protocol.CompletionParams) string {
	if params.Context == nil || params.Context.TriggerKind != protocol.CompletionTriggerKindTriggerCharacter || params.Context.TriggerCharacter == nil {
		return ""
	}
	return *params.Context.TriggerCharacter
}

// protocolItems turns res's items, whose offsets are bytes of text, into
// the protocol's, in their order. An item that adds an import carries the
// edit that adds it, rendered as organize-imports renders imports, and
// names the import in its detail.
func (s *Server) protocolItems(res *completion.Result, text string, lines *lineIndex) []protocol.CompletionItem {
	if res.Items == nil {
		return nil
	}
	position := func(off int) protocol.Position {
		line := textpos.LineOf(lines.starts, off)
		return protocol.Position{Line: uint32(line), Character: lines.utf16Col(uint32(line), uint32(off-lines.starts[line]))}
	}
	gen := s.completions.reset()
	items := make([]protocol.CompletionItem, 0, len(res.Items))
	for i, it := range res.Items {
		kind := protocol.CompletionItemKind(it.Kind)
		sortText := fmt.Sprintf("%04d", i)
		item := protocol.CompletionItem{Label: it.Label, Kind: &kind, SortText: &sortText}
		detail := it.Detail
		if it.Import != nil {
			if edit, ok := addImportEdit(text, lines.starts, res.TextNodes(), *it.Import); ok {
				item.AdditionalTextEdits = []protocol.TextEdit{edit}
				if !strings.HasPrefix(detail, "import ") {
					detail = strings.TrimSpace(detail + " (import " + it.Import.ImportSpec() + ")")
				}
			}
		}
		if detail != "" {
			item.Detail = &detail
		}
		switch it.Indent {
		case completion.IndentAsIs:
			mode := protocol.InsertTextModeAsIs
			item.InsertTextMode = &mode
		case completion.IndentAdjust:
			mode := protocol.InsertTextModeAdjustIndentation
			item.InsertTextMode = &mode
		}
		item.TextEdit = protocol.TextEdit{Range: protocol.Range{Start: position(it.Start), End: position(it.End)}, NewText: it.Text}
		if it.Snippet {
			format := protocol.InsertTextFormatSnippet
			item.InsertTextFormat = &format
		}
		if it.Filter != "" {
			item.FilterText = &res.Items[i].Filter
		}
		if it.HasDoc() {
			item.Data = s.completions.add(gen, res.Items[i])
		}
		items = append(items, item)
	}
	return items
}

// completionResolveCache holds the last completion list's items, so the
// list itself carries no documentation: an item's data names its entry and
// the generation of the list it came from.
type completionResolveCache struct {
	mu      sync.Mutex
	gen     int
	entries []completion.Item
}

func (c *completionResolveCache) reset() int {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.gen++
	c.entries = c.entries[:0]
	return c.gen
}

func (c *completionResolveCache) add(gen int, e completion.Item) map[string]any {
	c.mu.Lock()
	defer c.mu.Unlock()
	if gen != c.gen {
		return nil
	}
	c.entries = append(c.entries, e)
	return map[string]any{"gen": gen, "id": len(c.entries) - 1}
}

func (c *completionResolveCache) lookup(data any) (completion.Item, bool) {
	m, ok := data.(map[string]any)
	if !ok {
		return completion.Item{}, false
	}
	gen, ok1 := jsonInt(m["gen"])
	id, ok2 := jsonInt(m["id"])
	c.mu.Lock()
	defer c.mu.Unlock()
	if !ok1 || !ok2 || gen != c.gen || id < 0 || id >= len(c.entries) {
		return completion.Item{}, false
	}
	return c.entries[id], true
}

func jsonInt(v any) (int, bool) {
	switch n := v.(type) {
	case float64:
		return int(n), true
	case int:
		return n, true
	}
	return 0, false
}

// completionItemResolve fills in an item's documentation (completion.Item's
// Doc).
func (s *Server) completionItemResolve(_ *glsp.Context, item *protocol.CompletionItem) (*protocol.CompletionItem, error) {
	e, ok := s.completions.lookup(item.Data)
	if !ok {
		return item, nil
	}
	if doc := e.Doc(); doc != "" {
		item.Documentation = protocol.MarkupContent{Kind: protocol.MarkupKindMarkdown, Value: doc}
	}
	return item, nil
}
