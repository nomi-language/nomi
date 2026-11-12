package lsp

import (
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// An `if` whose `else` branch is the prelude's `None` alone, and whose
// `then` branch is a Maybe (analysis.FileAnalysis.RedundantElseNones), says
// what the same `if` without the `else` says: an `if` without `else` is
// `None` when no branch runs. The language server reports a hint over
// `else None`, and its quick fix, also part of source.fixAll, deletes it:
//
//   - in the one-line form, ` else None` goes, from the end of the `then`
//     branch's value to the end of `None`;
//   - in block form, the `else` line and the `None` line go, and the `end`
//     that closed the `else` closes the `then` branch, so the deletion runs
//     from the end of the `then` branch's last line to the end of `None`.
//
// In a document `nomi fmt` keeps, the result is formatted again and the
// edit covers the lines that changed, as the fill fixes' do: an `if`
// without `else` whose branch is one short value goes on one line,
// `end` and all, which the deletion alone would leave in block form. In
// any other document the edit is the deletion alone.
//
// The site is found in the text: only white space may stand between `else`
// and `None`, and in block form nothing but white space may follow `None`
// on its line, so a comment there keeps the `else` and no hint is shown.

// elseNoneMessage is the hint's text.
const elseNoneMessage = "an `if` without `else` is `None` when no branch runs; leave out `else None`"

// elseNoneCode is the hint's diagnostic code.
const elseNoneCode = "redundant-else-none"

// elseNoneSite is one redundant `else None` in a document's text, as byte
// offsets: the hint covers else..none, and the fix deletes cut..none.
type elseNoneSite struct {
	cut, els, none int
}

// elseNoneSites are the redundant `else None`s of nodes in content, in
// source order.
func elseNoneSites(content string, nodes []ast.Node, fa *analysis.FileAnalysis) []elseNoneSite {
	if fa == nil || len(fa.RedundantElseNones) == 0 {
		return nil
	}
	var offs []int
	var sites []elseNoneSite
	for _, node := range nodes {
		ast.Inspect(node, func(n ast.Node) bool {
			ifn, ok := n.(*ast.If)
			if !ok || !fa.RedundantElseNones[ifn] {
				return true
			}
			if offs == nil {
				offs = lineOffsets(content)
			}
			if site, ok := elseNoneSiteOf(content, offs, ifn); ok {
				sites = append(sites, site)
			}
			return true
		})
	}
	return sites
}

// elseNoneSiteOf is the site of n's `else None`.
func elseNoneSiteOf(content string, offs []int, n *ast.If) (elseNoneSite, bool) {
	els, ok := n.Else.(*ast.Block)
	if !ok || len(els.Stmts) != 1 {
		return elseNoneSite{}, false
	}
	value := els.Stmts[0]
	if es, ok := value.(*ast.ExprStmt); ok {
		value = es.Expr
	}
	var line, col, width int
	switch v := value.(type) {
	case *ast.TypeIdent:
		line, col, width = v.Line, v.Col, len("None")
	case *ast.Ident:
		line, col, width = v.Line, v.Col, len("None")
	case *ast.DotVariant:
		line, col, width = v.Line, v.Col, len(".None")
	case *ast.FieldAccess:
		if v.Field == nil {
			return elseNoneSite{}, false
		}
		var ok bool
		line, col, ok = nameStart(v.Object)
		if !ok || v.Field.Line != line {
			return elseNoneSite{}, false
		}
		width = v.Field.Col + len("None") - col
	default:
		return elseNoneSite{}, false
	}
	if line <= 0 || line > len(offs) {
		return elseNoneSite{}, false
	}
	start := posToOffset(offs, line, col)
	none := start + width
	if none > len(content) {
		return elseNoneSite{}, false
	}
	before := strings.TrimRight(content[:start], " \t\r\n")
	if !strings.HasSuffix(before, "else") {
		return elseNoneSite{}, false
	}
	elseAt := len(before) - len("else")
	if elseAt > 0 && !strings.ContainsRune(" \t\r\n", rune(content[elseAt-1])) {
		return elseNoneSite{}, false
	}
	if !n.Inline {
		rest := content[none:]
		if i := strings.IndexByte(rest, '\n'); i >= 0 {
			rest = rest[:i]
		}
		if strings.TrimSpace(rest) != "" {
			return elseNoneSite{}, false
		}
	}
	cut := len(strings.TrimRight(content[:elseAt], " \t\r\n"))
	return elseNoneSite{cut: cut, els: elseAt, none: none}, true
}

// nameStart is the position of n, a bare name.
func nameStart(n ast.Node) (line, col int, ok bool) {
	switch n := n.(type) {
	case *ast.TypeIdent:
		return n.Line, n.Col, true
	case *ast.Ident:
		return n.Line, n.Col, true
	}
	return 0, 0, false
}

// elseNoneHintRange is the site's hint range, its columns in bytes as the
// other hints' are before publishing converts them.
func elseNoneHintRange(offs []int, s elseNoneSite) protocol.Range {
	at := func(off int) protocol.Position {
		l := lineIndexOf(offs, off)
		return protocol.Position{Line: uint32(l), Character: uint32(off - offs[l])}
	}
	return protocol.Range{Start: at(s.els), End: at(s.none)}
}

// elseNoneDiagnostics reports each redundant `else None` of nodes as a
// hint over `else None`, marked unnecessary.
func elseNoneDiagnostics(content string, fa *analysis.FileAnalysis, nodes []ast.Node) []protocol.Diagnostic {
	sites := elseNoneSites(content, nodes, fa)
	if len(sites) == 0 {
		return nil
	}
	offs := lineOffsets(content)
	severity := protocol.DiagnosticSeverityHint
	source := "nomi"
	diags := make([]protocol.Diagnostic, 0, len(sites))
	for _, s := range sites {
		diags = append(diags, protocol.Diagnostic{
			Range:    elseNoneHintRange(offs, s),
			Severity: &severity,
			Source:   &source,
			Code:     &protocol.IntegerOrString{Value: elseNoneCode},
			Tags:     []protocol.DiagnosticTag{protocol.DiagnosticTagUnnecessary},
			Message:  elseNoneMessage,
		})
	}
	return diags
}

// isFormatted reports whether `nomi fmt` keeps content.
func isFormatted(content string) bool {
	out, err := format.Format(content)
	return err == nil && out == content
}

// elseNoneEdit is the edit leaving out site s of content; formatted is
// isFormatted(content).
func elseNoneEdit(content string, s elseNoneSite, formatted bool) protocol.TextEdit {
	if formatted {
		if out, err := format.Format(content[:s.cut] + content[s.none:]); err == nil {
			return lineDiffEdit(content, out)
		}
	}
	return rangeEdit(content, s.cut, s.none, "")
}

// elseNoneEdits are the edits leaving out every redundant `else None` of
// nodes, for source.fixAll, each clear of the edits in others. An edit
// that would overlap another is left for the next fix-all.
func elseNoneEdits(content string, nodes []ast.Node, fa *analysis.FileAnalysis, others []protocol.TextEdit) []protocol.TextEdit {
	sites := elseNoneSites(content, nodes, fa)
	if len(sites) == 0 {
		return nil
	}
	formatted := isFormatted(content)
	taken := append([]protocol.TextEdit(nil), others...)
	var out []protocol.TextEdit
	for _, s := range sites {
		e := elseNoneEdit(content, s, formatted)
		clear := true
		for _, t := range taken {
			if rangesOverlap(e.Range, t.Range) {
				clear = false
				break
			}
		}
		if clear {
			out = append(out, e)
			taken = append(taken, e)
		}
	}
	return out
}

// rangesOverlap reports whether a and b share a position, an insertion at
// the other's edge included.
func rangesOverlap(a, b protocol.Range) bool {
	before := func(p, q protocol.Position) bool {
		return p.Line < q.Line || (p.Line == q.Line && p.Character < q.Character)
	}
	return !before(a.End, b.Start) && !before(b.End, a.Start)
}

// buildElseNoneActions offers "Leave out `else None`" for each hint in
// diags, matched to its site by message and start, since a client may drop
// the code on the way back.
func buildElseNoneActions(content string, nodes []ast.Node, fa *analysis.FileAnalysis, uri string, diags []protocol.Diagnostic) []protocol.CodeAction {
	var sites []elseNoneSite
	found := false
	var actions []protocol.CodeAction
	for _, d := range diags {
		if d.Message != elseNoneMessage {
			continue
		}
		if !found {
			sites, found = elseNoneSites(content, nodes, fa), true
		}
		for _, s := range sites {
			if offsetToPosition(content, s.els) != d.Range.Start {
				continue
			}
			kind := protocol.CodeActionKindQuickFix
			preferred := true
			actions = append(actions, protocol.CodeAction{
				Title:       "Leave out `else None`",
				Kind:        &kind,
				Diagnostics: []protocol.Diagnostic{d},
				IsPreferred: &preferred,
				Edit: &protocol.WorkspaceEdit{
					Changes: map[protocol.DocumentUri][]protocol.TextEdit{
						protocol.DocumentUri(uri): {elseNoneEdit(content, s, isFormatted(content))},
					},
				},
			})
			break
		}
	}
	return actions
}
