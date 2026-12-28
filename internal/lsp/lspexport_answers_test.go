package lsp

import (
	"context"
	"slices"

	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/token"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// The questions TestLSPExport asks and the form it writes each answer in.
// The README (lspexport_readme_test.go) says the same for a reader of the
// files.

// askFile asks everything about the open document name.
func (p *exportProgram) askFile(name string) {
	uri := p.uri(name)
	p.evaluateLiterals(uri)
	for _, tok := range lexer.Lex(p.index(uri).content) {
		switch tok.Type {
		case token.EOF, token.NEWLINE, token.COMMENT, token.DOC_COMMENT:
			continue
		}
		at := p.at(uri, tok.Line, tok.Col-len(tok.Tag))
		named := tok.Type == token.IDENT || tok.Type == token.TYPE_IDENT
		p.askHover(at, named)
		p.askDefinition(at, named)
	}
}

// evaluateLiterals evaluates the document's typed literals before a hover
// shows them. The server gives each a time limit, which a loaded machine can
// pass, so one that met it is tried again.
func (p *exportProgram) evaluateLiterals(uri string) {
	defer p.s.docs.View()()
	snap := p.s.docs.Snapshot(uri)
	if snap == nil || snap.Analysis == nil {
		return
	}
	lits := staticLiterals(snap.Content, snap.Analysis)
	for range 10 {
		if len(lits) == 0 {
			return
		}
		results := evaluateLiterals(context.Background(), uriToPath(uri), snap.Content, lits)
		p.s.literals.store(uri, snap.Content, lits, results)
		lits = slices.DeleteFunc(lits, func(lit staticLiteral) bool {
			why := results[lit.key].why
			return why != "limit" && why != "budget"
		})
	}
}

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

// askHover asks for the hover at at. A null answer is written when named.
func (p *exportProgram) askHover(at protocol.TextDocumentPositionParams, named bool) {
	h, err := p.s.textDocumentHover(nil, &protocol.HoverParams{TextDocumentPositionParams: at})
	if h == nil && err == nil {
		if named {
			p.row("hover", p.place(at), nil, nil)
		}
		return
	}
	var answer struct {
		Range string `json:"range,omitempty"`
		Text  int    `json:"text"`
	}
	if h != nil {
		if h.Range != nil {
			answer.Range = p.span(string(at.TextDocument.URI), *h.Range)
		}
		answer.Text = p.text(h.Contents.(protocol.MarkupContent).Value)
	}
	p.row("hover", p.place(at), answer, err)
}

// askDefinition asks for the definition at at. A null answer is written when
// named.
func (p *exportProgram) askDefinition(at protocol.TextDocumentPositionParams, named bool) {
	d, err := p.s.textDocumentDefinition(nil, &protocol.DefinitionParams{TextDocumentPositionParams: at})
	answer := p.anyLocations(d)
	if named || answer != nil || err != nil {
		p.row("definition", p.place(at), answer, err)
	}
}
