package lsp

import (
	"sort"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/analyzedlowering"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/hoverdoc"
	"github.com/nomi-language/nomi/internal/semtokens"

	"github.com/tliron/glsp"
	protocol "github.com/tliron/glsp/protocol_3_16"
)

// tokenTypes lists the semantic token types in legend order (the index is what
// the protocol encodes, and server.go advertises this legend).
var tokenTypes = []string{
	string(protocol.SemanticTokenTypeFunction),   // 0
	string(protocol.SemanticTokenTypeStruct),     // 1
	string(protocol.SemanticTokenTypeEnum),       // 2
	string(protocol.SemanticTokenTypeEnumMember), // 3
	string(protocol.SemanticTokenTypeType),       // 4
	string(protocol.SemanticTokenTypeInterface),  // 5
	string(protocol.SemanticTokenTypeParameter),  // 6
	string(protocol.SemanticTokenTypeVariable),   // 7
	string(protocol.SemanticTokenTypeProperty),   // 8
	string(protocol.SemanticTokenTypeNamespace),  // 9
	string(protocol.SemanticTokenTypeComment),    // 10
	// The MF2 in phrase and noun bodies and in catalogs (phrase_tokens.go).
	string(protocol.SemanticTokenTypeKeyword),  // 11
	string(protocol.SemanticTokenTypeOperator), // 12
	string(protocol.SemanticTokenTypeNumber),   // 13
	string(protocol.SemanticTokenTypeString),   // 14
}

// tokenModifiers lists the semantic token modifiers in legend order (bit
// position matters).
var tokenModifiers = []string{
	string(protocol.SemanticTokenModifierReadonly), // bit 0
	"attachedTest", // bit 1
	"outside",      // bit 2
}

const (
	modReadonly = 1 << 0
	// modAttachedTest marks a token on a `//!` attached-test line. Editors
	// map it to draw attached tests dimmed: Zed through the extension's
	// semantic_token_rules.json; Neovim dims the lines itself and leaves the
	// modifier's group (@lsp.mod.attachedTest.nomi) unset.
	modAttachedTest = 1 << 1
	// modOutside marks a token where code reaches outside the machine: the
	// callee of a call that does, or of a call of a function that can, a
	// function used as a value that can, and such a function's name in its
	// declaration (hoverdoc.MarkReaching), the places a hover says what it
	// reaches. Each editor extension draws it underlined.
	modOutside = 1 << 2
)

// encodeSemanticTokens builds the LSP semantic-tokens data array from a
// FileAnalysis, the nodes it was built from and the text it analyzed, with
// each token reached marks (hoverdoc.MarkReaching) carrying modOutside.
// Identifier classification is shared with the language-tour highlighter via
// the semtokens package; the MF2 in phrase and noun bodies is this server's
// own (phraseBodyTokens).
func encodeSemanticTokens(fa *analysis.FileAnalysis, nodes []ast.Node, content string, reached []analyzedlowering.Reached, inFile func(path string) bool) []protocol.UInteger {
	toks := semtokens.Collect(fa)
	hoverdoc.MarkReaching(toks, reached, inFile)
	toks = append(toks, phraseBodyTokens(nodes)...)
	return encodeTokens(content, toks, semtokens.AttachedTestLines(nodes))
}

// encodeTokens maps toks, found in content with byte columns, into this
// legend's indices, sets the modifiers, and delta-encodes them, with start
// columns and lengths in the UTF-16 code units the protocol counts. A token
// that starts inside the one before it is dropped, since the protocol's
// tokens do not overlap.
func encodeTokens(content string, toks []semtokens.Token, attached map[int]bool) []protocol.UInteger {
	sort.SliceStable(toks, func(i, j int) bool {
		if toks[i].Line != toks[j].Line {
			return toks[i].Line < toks[j].Line
		}
		return toks[i].Col < toks[j].Col
	})
	var kept []semtokens.Token
	for _, tok := range toks {
		if n := len(kept); n > 0 && kept[n-1].Line == tok.Line && tok.Col < kept[n-1].Col+kept[n-1].Length {
			continue
		}
		kept = append(kept, tok)
	}
	toks = semtokens.UTF16(content, kept)
	if len(toks) == 0 {
		// Never nil: it marshals as `"data": null`, which Neovim's
		// semantic-tokens handler crashes on when a file is empty.
		return []protocol.UInteger{}
	}

	typeIndex := make(map[string]uint32, len(tokenTypes))
	for i, name := range tokenTypes {
		typeIndex[name] = uint32(i)
	}

	data := make([]protocol.UInteger, 0, len(toks)*5)
	prevLine := 1
	prevCol := 1
	for _, tok := range toks {
		tt, ok := typeIndex[tok.Type]
		if !ok {
			continue
		}
		var mod uint32
		if tok.Readonly {
			mod |= modReadonly
		}
		if attached[tok.Line] {
			mod |= modAttachedTest
		}
		if tok.Outside {
			mod |= modOutside
		}
		deltaLine := tok.Line - prevLine
		deltaStartChar := tok.Col - 1 // 1-based to 0-based on a new line
		if deltaLine == 0 {
			deltaStartChar = tok.Col - prevCol
		}
		data = append(data,
			protocol.UInteger(deltaLine),
			protocol.UInteger(deltaStartChar),
			protocol.UInteger(tok.Length),
			protocol.UInteger(tt),
			protocol.UInteger(mod),
		)
		prevLine = tok.Line
		prevCol = tok.Col
	}
	return data
}

func (s *Server) textDocumentSemanticTokensFull(ctx *glsp.Context, params *protocol.SemanticTokensParams) (*protocol.SemanticTokens, error) {
	uri := string(params.TextDocument.URI)
	if isInputURI(uri) {
		// A catalog's MF2 strings; any other TOML file has none.
		if d := s.catalogAt(uri); d != nil {
			return &protocol.SemanticTokens{Data: encodeTokens(d.text, catalogTokens(d), nil)}, nil
		}
		return nil, nil
	}
	doc := s.docs.Snapshot(uri)
	if doc == nil {
		return nil, nil
	}
	// The places that reach outside are those a hover says so at, from the
	// last lowering runs (loweringChecks.reachedIn); a run that finishes
	// later asks the editor for the tokens again (refreshSemanticTokens).
	path := uriToPath(uri)
	data := encodeSemanticTokens(doc.Analysis, doc.Nodes, doc.Content, s.lowering.reachedIn(uri, doc.Content), func(p string) bool { return inFile(p, path) })
	return &protocol.SemanticTokens{Data: data}, nil
}

// refreshSemanticTokens asks the editor to request every open document's
// semantic tokens again, when it says it can (workspace/semanticTokens/refresh),
// since a finished lowering run changes which tokens reach outside. It
// returns at once.
func (s *Server) refreshSemanticTokens() {
	if !s.semanticRefresh || s.call == nil {
		return
	}
	// A call blocks on the editor's reply; see initialized.
	go s.call(string(protocol.MethodWorkspaceSemanticTokensRefresh), nil, nil)
}
