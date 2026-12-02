package lsp

import (
	"errors"
	"fmt"
	"path/filepath"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/textpos"

	"github.com/tliron/glsp"
	protocol "github.com/tliron/glsp/protocol_3_16"
)

// textDocumentPrepareRename answers the identifier under the cursor and
// its name as the placeholder when rename can rename it, and an error
// saying why otherwise (VS Code and Neovim show the message).
func (s *Server) textDocumentPrepareRename(gctx *glsp.Context, params *protocol.PrepareRenameParams) (any, error) {
	uri := string(params.TextDocument.URI)
	doc := s.requestDoc(gctx, uri)
	if doc == nil || doc.Analysis == nil {
		return nil, nil
	}
	pos := analysis.Pos{
		Line: int(params.Position.Line) + 1,
		Col:  utf16ToByteCol(doc.Content, params.Position.Line, params.Position.Character),
	}
	sym, r, err := renameTarget(s.docs, doc, pos)
	if err != nil {
		return nil, err
	}
	return protocol.RangeWithPlaceholder{Range: utf16RangeFromContent(doc.Content, r), Placeholder: sym.Name}, nil
}

var errNothingToRename = errors.New("nothing to rename here")

// renameTarget is the symbol rename renames from pos, and the byte range
// of the name under the cursor. It refuses a position with no symbol (a
// keyword, a literal, punctuation), a keyword's hover-only symbol, a name
// declared outside this project (the standard library, the prelude,
// another module), an implicit `it`, an interface method or a function
// implementing one, a function that comes with a declaration (a subtype's
// `try_from`), and a file's import qualifier, which is the file's name.
func renameTarget(dm *analysis.DocumentManager, doc *analysis.DocSnapshot, pos analysis.Pos) (*analysis.Symbol, protocol.Range, error) {
	fa := doc.Analysis
	at, sym, ok := nameAt(fa, pos)
	if !ok {
		return nil, protocol.Range{}, errNothingToRename
	}
	switch sym.Kind {
	case analysis.SymbolArgHint, analysis.SymbolAssertion, analysis.SymbolTestSetup, analysis.SymbolTestDecl,
		analysis.SymbolTryOp, analysis.SymbolControlFlow, analysis.SymbolImplKeyword:
		return nil, protocol.Range{}, errNothingToRename
	}
	r := makeLocation("", at, sym.Name).Range
	if textAt(doc.Content, r) != sym.Name || !isImportSegment(sym.Name) {
		return nil, protocol.Range{}, errNothingToRename
	}
	target := sym
	if target.Resolved != nil {
		target = target.Resolved
	}
	if target.Undeclared {
		return nil, protocol.Range{}, fmt.Errorf("'%s' is a field of a record whose declaration is not known; rename it where the record is built", target.Name)
	}
	if target.Kind == analysis.SymbolModule && isImportPathSegment(doc.Nodes, target.Pos) {
		return nil, protocol.Range{}, fmt.Errorf("'%s' is part of an import path; rename the file to change it", target.Name)
	}
	if target.Kind == analysis.SymbolDirectory {
		// A directory or a package an import path names, at the import or
		// at a use: its name is the directory's or the package's own.
		return nil, protocol.Range{}, fmt.Errorf("'%s' is part of an import path; rename the directory to change it", target.Name)
	}
	if analysis.IsSynthesizedLine(target.Pos.Line) && target.ImplInterface == "" {
		// A function the front end wrote for a declaration (a subtype's
		// `try_from` and `unchecked`): the source holds its uses and no
		// declaration of it to rename with them, whichever file declares
		// the type. One that implements an interface (a derive's) is
		// refused below as any impl's function is.
		return nil, protocol.Range{}, fmt.Errorf("'%s' is not written in the source: it comes with the declaration of %s, and cannot be renamed", target.Name, target.OwningType)
	}
	path := uriToPath(doc.URI)
	if target.SourceFile != "" {
		root := dm.FindProjectRoot(path)
		if rel, err := filepath.Rel(root, target.SourceFile); err != nil || strings.HasPrefix(rel, "..") || dm.FindProjectRoot(target.SourceFile) != root {
			return nil, protocol.Range{}, fmt.Errorf("'%s' is declared outside this project", target.Name)
		}
	} else {
		// A symbol with no SourceFile is this file's own or the standard
		// library's. This file's is recorded at its own position, spelled
		// as its name: as a definition, or, for a field an anonymous struct
		// type declares (`{logger: String}`), as a reference to itself.
		def, isDef := fa.Definitions[target.Pos]
		isDef = isDef && (def == target || def.Name == target.Name)
		if !isDef && fa.References[target.Pos] != target {
			return nil, protocol.Range{}, fmt.Errorf("'%s' is declared in the standard library", target.Name)
		}
		if !analysis.IsSynthesizedLine(target.Pos.Line) && textAt(doc.Content, makeLocation("", target.Pos, target.Name).Range) != target.Name {
			return nil, protocol.Range{}, fmt.Errorf("'%s' is implicit; name the parameter to rename it", target.Name)
		}
	}
	// Rename edits one symbol's occurrences, and an interface method and
	// its implementations are separate symbols, so renaming either would
	// break the conformance.
	if target.Kind == analysis.SymbolInterfaceMethod {
		return nil, protocol.Range{}, fmt.Errorf("'%s' is an interface method; renaming it would not rename its implementations", target.Name)
	}
	if target.ImplInterface != "" {
		return nil, protocol.Range{}, fmt.Errorf("'%s' implements %s.%s; it must keep the interface's name", target.Name, target.ImplInterface, target.Name)
	}
	return sym, r, nil
}

// nameAt finds the reference or definition whose name covers pos.
func nameAt(fa *analysis.FileAnalysis, pos analysis.Pos) (analysis.Pos, *analysis.Symbol, bool) {
	covers := func(at analysis.Pos, name string) bool {
		return at.Line == pos.Line && pos.Col >= at.Col && pos.Col <= at.Col+len(name)
	}
	var best analysis.Pos
	var bestSym *analysis.Symbol
	inside := func(at analysis.Pos, sym *analysis.Symbol) bool { return pos.Col < at.Col+len(sym.Name) }
	consider := func(at analysis.Pos, sym *analysis.Symbol) {
		// The cursor may sit just past a name; prefer a name it is inside,
		// and then the name that starts nearest the cursor. A definition is
		// considered before the references, and of two names at one place
		// the first by name and then by kind, so the answer does not hang
		// on the maps' order.
		if sym == nil || !covers(at, sym.Name) {
			return
		}
		switch {
		case bestSym == nil:
		case inside(at, sym) != inside(best, bestSym):
			if !inside(at, sym) {
				return
			}
		case at.Col != best.Col:
			if at.Col < best.Col {
				return
			}
		case sym.Name != bestSym.Name:
			if sym.Name > bestSym.Name {
				return
			}
		case sym.Kind >= bestSym.Kind:
			return
		}
		best, bestSym = at, sym
	}
	for at, sym := range fa.Definitions {
		consider(at, sym)
	}
	for at, sym := range fa.References {
		consider(at, sym)
	}
	return best, bestSym, bestSym != nil
}

// textAt is the text of a single-line byte range of content.
func textAt(content string, r protocol.Range) string {
	if r.Start.Line != r.End.Line {
		return ""
	}
	offs := textpos.LineStarts(content)
	if int(r.Start.Line) >= len(offs) {
		return ""
	}
	start := offs[r.Start.Line] + int(r.Start.Character)
	end := offs[r.Start.Line] + int(r.End.Character)
	if end > len(content) || start > end {
		return ""
	}
	return content[start:end]
}

// isImportPathSegment reports whether pos is a path segment of one of the
// file's imports (not an `as` alias).
func isImportPathSegment(nodes []ast.Node, pos analysis.Pos) bool {
	for _, imp := range importEntries(nodes) {
		for _, seg := range imp.ModulePath {
			if line, col := identPos(seg); line == pos.Line && col == pos.Col {
				return true
			}
		}
	}
	return false
}
