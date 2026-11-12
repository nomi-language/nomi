package lsp

import (
	"fmt"
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/fileuri"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/testdirectives"
	"github.com/nomi-language/nomi/internal/token"
	"github.com/nomi-language/nomi/std"
	"os"
	"path/filepath"
	"strconv"
	"strings"

	"github.com/tliron/glsp"
	protocol "github.com/tliron/glsp/protocol_3_16"
)

func parseErrorsToDiagnostics(errs []parser.ParseError) []protocol.Diagnostic {
	diags := make([]protocol.Diagnostic, 0, len(errs))
	severity := protocol.DiagnosticSeverityError
	source := "nomi"
	for _, e := range errs {
		line := uint32(0)
		if e.Line > 0 {
			line = uint32(e.Line - 1)
		}
		col := uint32(0)
		if e.Col > 0 {
			col = uint32(e.Col - 1)
		}
		msg := e.Message
		for _, h := range e.Hints {
			msg += "\nhelp: " + h
		}
		diags = append(diags, protocol.Diagnostic{
			Range: protocol.Range{
				Start: protocol.Position{Line: line, Character: col},
				End:   protocol.Position{Line: line, Character: col},
			},
			Severity: &severity,
			Source:   &source,
			Message:  msg,
		})
	}
	return diags
}

func typeErrorsToDiagnostics(errs []analysis.TypeError) []protocol.Diagnostic {
	return typeErrorsToDiagnosticsIn("", errs)
}

// typeErrorsToDiagnosticsIn converts errs, found in the document at uri.
// Each diagnostic's range is the error's span (a point when it has none), its
// message the error's message with one `help:` line per hint, and its
// relatedInformation the error's related locations; a related location in
// the document itself needs uri, and is left out when uri is "".
func typeErrorsToDiagnosticsIn(uri string, errs []analysis.TypeError) []protocol.Diagnostic {
	diags := make([]protocol.Diagnostic, 0, len(errs))
	severity := protocol.DiagnosticSeverityError
	source := "nomi-type"
	for _, e := range errs {
		diag := protocol.Diagnostic{
			Range:    errorRange(e.Line, e.Col, e.EndLine, e.EndCol),
			Severity: &severity,
			Source:   &source,
			Message:  diagnosticMessage(e),
		}
		if e.Code != "" {
			diag.Code = &protocol.IntegerOrString{Value: e.Code}
		}
		for _, r := range e.Related {
			// A location in code the compiler generated has no text to
			// show.
			if analysis.IsSynthesizedLine(r.Line) {
				continue
			}
			target := uri
			if r.File != "" {
				if !filepath.IsAbs(r.File) {
					continue
				}
				target = pathToURI(r.File)
			}
			if target == "" {
				continue
			}
			diag.RelatedInformation = append(diag.RelatedInformation, protocol.DiagnosticRelatedInformation{
				Location: protocol.Location{URI: protocol.DocumentUri(target), Range: errorRange(r.Line, r.Col, r.EndLine, r.EndCol)},
				Message:  r.Message,
			})
		}
		diags = append(diags, diag)
	}
	return diags
}

// diagnosticMessage is the text a diagnostic shows for e: its message, then
// one `help:` line per hint.
func diagnosticMessage(e analysis.TypeError) string {
	msg := e.Message
	for _, h := range e.Hints {
		msg += "\nhelp: " + h
	}
	return msg
}

// diagnosticHeadline is a published diagnostic's message without the hint
// and note lines diagnosticMessage and foldRelated add: the analysis error's
// own message.
func diagnosticHeadline(msg string) string {
	head, _, _ := strings.Cut(msg, "\n")
	return head
}

// errorRange is the 0-based protocol range of a 1-based span with byte
// columns; a zero end is a point.
func errorRange(line, col, endLine, endCol int) protocol.Range {
	toPos := func(l, c int) protocol.Position {
		p := protocol.Position{}
		if l > 0 {
			p.Line = uint32(l - 1)
		}
		if c > 0 {
			p.Character = uint32(c - 1)
		}
		return p
	}
	start := toPos(line, col)
	end := start
	if endLine > 0 && (endLine > line || (endLine == line && endCol > col)) {
		end = toPos(endLine, endCol)
	}
	return protocol.Range{Start: start, End: end}
}

// foldRelated moves each diagnostic's related locations into its message, as
// `note:` lines, for a client that does not read relatedInformation.
func foldRelated(diags []protocol.Diagnostic) {
	for i := range diags {
		for _, r := range diags[i].RelatedInformation {
			diags[i].Message += fmt.Sprintf("\nnote: %s (%s:%d:%d)", r.Message,
				filepath.Base(uriToPath(string(r.Location.URI))), r.Location.Range.Start.Line+1, r.Location.Range.Start.Character+1)
		}
		diags[i].RelatedInformation = nil
	}
}

func buildDiagnostics(uri string, parseErrs []parser.ParseError, typeErrs []analysis.TypeError) []protocol.Diagnostic {
	diags := parseErrorsToDiagnostics(parseErrs)
	diags = append(diags, typeErrorsToDiagnosticsIn(uri, typeErrs)...)
	return diags
}

// buildPublishedDiagnostics is uri's diagnostics for a client that reads
// relatedInformation.
func buildPublishedDiagnostics(uri string, content string, nodes []ast.Node, fa *analysis.FileAnalysis, parseErrs []parser.ParseError, typeErrs []analysis.TypeError) []protocol.Diagnostic {
	return buildPublishedDiagnosticsFor(uri, content, diskContent, nil, nodes, fa, parseErrs, typeErrs, true)
}

// errorsInDocument drops the errors whose position is in another file
// (TypeError.File): the entry's analysis carries the program's errors about
// every file it reaches (a missing impl a derive in an imported file
// demands, an orphan or duplicate impl there), and that file's own analysis
// reports each where it is.
func errorsInDocument(uri string, errs []analysis.TypeError) []analysis.TypeError {
	return analysis.ErrorsInFile(uriToPath(uri), errs)
}

// buildPublishedDiagnosticsFor is uri's diagnostics: the parser's, the
// analysis's, and the dbg and todo warnings. A point error spans the token it
// names (analysis.CompleteSpans). related reports whether the client reads
// relatedInformation; when it does not, related locations become `note:`
// lines of the message. contentOf reads the text of another file a related
// location is in.
//
// tokens, when not nil, returns content's tokens, which the server may hold
// already; otherwise content is lexed here, at most once.
func buildPublishedDiagnosticsFor(uri string, content string, contentOf func(protocol.DocumentUri) (string, bool), tokens func() []token.Token, nodes []ast.Node, fa *analysis.FileAnalysis, parseErrs []parser.ParseError, typeErrs []analysis.TypeError, related bool) []protocol.Diagnostic {
	var toks []token.Token
	lexed := func() []token.Token {
		if toks == nil {
			if tokens != nil {
				toks = tokens()
			} else {
				toks = lexer.Lex(content)
			}
		}
		return toks
	}
	typeErrs = filterExpectedFixtureTypeErrors(uri, content, typeErrs)
	typeErrs = errorsInDocument(uri, typeErrs)
	if content != "" {
		typeErrs = analysis.CompleteSpansFrom(lexed, typeErrs)
	}
	diags := buildDiagnostics(uri, parseErrs, typeErrs)
	if content != "" {
		widenParseErrors(lexed, diags[:len(parseErrs)])
	}
	if !related {
		foldRelated(diags)
	}
	todos, dbgs := analysis.TodosAndDbgs(nodes, fa)
	diags = append(diags, dbgWarningDiagnostics(dbgs)...)
	diags = append(diags, todoWarningDiagnostics(todos)...)
	diags = append(diags, embedWarningDiagnostics(uri, nodes)...)
	// Diagnostic columns are byte-based (analyzer positions); convert to the
	// UTF-16 columns the protocol expects so a squiggle after a non-ASCII
	// character on its line lands on the right span. A related location is
	// converted the same way, against the text of the file it is in, which
	// contentOf reads for a file other than this document.
	var lines *lineIndex
	if content != "" {
		lines = newLineIndex(content)
	}
	others := map[protocol.DocumentUri]*lineIndex{}
	for i := range diags {
		if lines != nil {
			diags[i].Range = lines.utf16Range(diags[i].Range)
		}
		for j, r := range diags[i].RelatedInformation {
			li := lines
			if string(r.Location.URI) != uri {
				var seen bool
				if li, seen = others[r.Location.URI]; !seen {
					if text, ok := contentOf(r.Location.URI); ok {
						li = newLineIndex(text)
					}
					others[r.Location.URI] = li
				}
			}
			if li != nil {
				diags[i].RelatedInformation[j].Location.Range = li.utf16Range(r.Location.Range)
			}
		}
	}
	return diags
}

// diskContent is the text of the file at uri on disk.
func diskContent(uri protocol.DocumentUri) (string, bool) {
	b, err := os.ReadFile(uriToPath(string(uri)))
	return string(b), err == nil
}

// clientRelatedInformation reports whether the client reads a diagnostic's
// relatedInformation.
func clientRelatedInformation(params *protocol.InitializeParams) bool {
	td := params.Capabilities.TextDocument
	if td == nil || td.PublishDiagnostics == nil || td.PublishDiagnostics.RelatedInformation == nil {
		return false
	}
	return *td.PublishDiagnostics.RelatedInformation
}

// publish publishes uri's diagnostics from its current snapshot, if it has
// one with an analysis.
func (s *Server) publish(notify glsp.NotifyFunc, uri string) {
	defer s.docs.View()()
	if snap := s.docs.Snapshot(uri); snap != nil && snap.Analysis != nil {
		s.publishViewed(notify, snap)
	}
}

// publishSnapshot publishes snap's diagnostics under the view lock, so a
// recheck that rewrites its analysis waits, or checks afresh instead. A
// caller that already holds the view lock calls publishViewed.
func (s *Server) publishSnapshot(notify glsp.NotifyFunc, snap *analysis.DocSnapshot) {
	defer s.docs.View()()
	s.publishViewed(notify, snap)
}

// publishViewed publishes snap's diagnostics: the parser's and the
// analysis's, then the static typed literals whose handler rejects them
// (literal_eval.go), then an open document's code the compiler cannot lower,
// as its last lowering run found it (lowering.go). Neither part waits: what is
// not cached yet is evaluated in the background, which publishes again.
//
// The caller holds the view lock. Taking it again here would wait, still
// holding it, for a recheck that is waiting for the lock (View lets a
// waiting recheck go first), and the recheck would give up and check the
// whole program afresh.
func (s *Server) publishViewed(notify glsp.NotifyFunc, snap *analysis.DocSnapshot) {
	if snap.StdDiffers {
		notify(protocol.ServerTextDocumentPublishDiagnostics, &protocol.PublishDiagnosticsParams{
			URI:         protocol.DocumentUri(snap.URI),
			Diagnostics: []protocol.Diagnostic{stdDiffersDiagnostic()},
		})
		return
	}
	// An open document's tokens come from the server's cache, which inlay
	// hints read too; a closed file's are lexed for this publish only.
	var tokens func() []token.Token
	if snap.Open {
		tokens = func() []token.Token { return s.pipeTokens.get(snap.URI, snap.Content).toks }
	}
	typeErrs := snap.TypeErrors()
	refused := programRefusesReservedName(snap)
	if refused {
		// A type declared under a reserved name is refused, and every use
		// of the name still means the built-in, so what the checker says
		// about those uses follows from the refusal: the program reports
		// the refusals alone, as the front end does.
		typeErrs = analysis.ReservedNameRefusals(typeErrs)
	}
	diags := buildPublishedDiagnosticsFor(snap.URI, snap.Content, s.contentForURI, tokens, snap.Nodes, snap.Analysis, snap.Errors, typeErrs, s.relatedInformation)
	if refused {
		notify(protocol.ServerTextDocumentPublishDiagnostics, &protocol.PublishDiagnosticsParams{
			URI:         protocol.DocumentUri(snap.URI),
			Diagnostics: diags,
		})
		s.publishInputs(notify, snap.URI, typeErrs)
		return
	}
	if lits := s.literalDiagnostics(snap, false); len(lits) > 0 {
		lines := newLineIndex(snap.Content)
		for _, d := range lits {
			d.Range = lines.utf16Range(d.Range)
			diags = append(diags, d)
		}
	}
	if snap.Open {
		diags = append(diags, s.lowering.diagnostics(snap.URI)...)
	}
	hints := redundantAscriptionDiagnostics(snap.Analysis, snap.Nodes)
	hints = append(hints, restatedPathDiagnostics(snap.Analysis, snap.Nodes)...)
	hints = append(hints, elseNoneDiagnostics(snap.Content, snap.Analysis, snap.Nodes)...)
	hints = append(hints, interfaceValueDiagnostics(snap.URI, snapInterfaceValueHints(snap, tokens))...)
	if len(hints) > 0 {
		lines := newLineIndex(snap.Content)
		for _, d := range hints {
			d.Range = lines.utf16Range(d.Range)
			diags = append(diags, d)
		}
	}
	if d, ok := stdSyntaxDiagnostic(s.std); ok {
		diags = append([]protocol.Diagnostic{d}, diags...)
	}
	notify(protocol.ServerTextDocumentPublishDiagnostics, &protocol.PublishDiagnosticsParams{
		URI:         protocol.DocumentUri(snap.URI),
		Diagnostics: diags,
	})
	s.publishInputs(notify, snap.URI, snap.TypeErrors())
}

// programRefusesReservedName reports whether a file of snap's program, the
// document's own or another, declares a type under a reserved name.
func programRefusesReservedName(snap *analysis.DocSnapshot) bool {
	if len(analysis.ReservedNameRefusals(snap.TypeErrors())) > 0 {
		return true
	}
	for _, fa := range snap.Analysis.Program().Files() {
		if fa != nil && len(analysis.ReservedNameRefusals(fa.TypeErrors)) > 0 {
			return true
		}
	}
	return false
}

// stdSyntaxDiagnostic is an error on every document's first line when the
// std this server embeds does not parse (std.StdLib.SyntaxError) or, when it
// parses, does not check (std.StdLib.CheckError): every document is checked
// against that std, and what the analysis says about one follows from it.
// The message names each error's file, line and column.
func stdSyntaxDiagnostic(lib *std.StdLib) (protocol.Diagnostic, bool) {
	err := lib.SyntaxError()
	if err == nil {
		err = lib.CheckError()
	}
	if err == nil {
		return protocol.Diagnostic{}, false
	}
	severity := protocol.DiagnosticSeverityError
	source := serverName
	return protocol.Diagnostic{
		Range:    protocol.Range{},
		Severity: &severity,
		Source:   &source,
		Message:  err.Error() + "\nFix it and rebuild nomi-lsp.",
	}, true
}

// stdDiffersDiagnostic is the one diagnostic of an open std file whose text
// is not the std this server runs (analysis.Document.StdDiffers): another
// version's file, or one edited in the editor. Its own analysis would judge
// it against this server's std and report duplicate impls and missing names
// that are no fault of the text, so the note replaces them. It sits on the
// first line.
func stdDiffersDiagnostic() protocol.Diagnostic {
	severity := protocol.DiagnosticSeverityInformation
	source := serverName
	return protocol.Diagnostic{
		Range:    protocol.Range{},
		Severity: &severity,
		Source:   &source,
		Message: "This file differs from the std this language server runs, so it is not checked, " +
			"and edits to it have no effect on other files. It may come from another Nomi version; " +
			"restart the language server if Nomi was updated.",
	}
}

// dbgWarningDiagnostics reports every `dbg` as a warning: the program checks,
// runs and tests with it, and `nomi build` refuses it. The range is the
// keyword.
func dbgWarningDiagnostics(dbgs []*ast.Dbg) []protocol.Diagnostic {
	var diags []protocol.Diagnostic
	severity := protocol.DiagnosticSeverityWarning
	source := "nomi-dbg"
	code := "debug-expression"
	for _, dbg := range dbgs {
		line := uint32(0)
		if dbg.Line > 0 {
			line = uint32(dbg.Line - 1)
		}
		col := uint32(0)
		if dbg.Col > 0 {
			col = uint32(dbg.Col - 1)
		}
		diags = append(diags, protocol.Diagnostic{
			Range: protocol.Range{
				Start: protocol.Position{Line: line, Character: col},
				End:   protocol.Position{Line: line, Character: col + uint32(len("dbg"))},
			},
			Severity: &severity,
			Source:   &source,
			Code:     &protocol.IntegerOrString{Value: code},
			Message:  "`dbg` is debug-only code; remove it before production",
		})
	}
	return diags
}

// embedWarningDiagnostics reports each `embed` pattern whose base does not
// exist as a warning (analysis.EmbedInfo.Warnings): the program checks,
// runs and tests with an empty directory there, and `nomi build` refuses
// it. The range is the pattern.
func embedWarningDiagnostics(uri string, nodes []ast.Node) []protocol.Diagnostic {
	diags := typeErrorsToDiagnosticsIn(uri, analysis.EmbedWarnings(nodes))
	severity := protocol.DiagnosticSeverityWarning
	source := "nomi-embed"
	for i := range diags {
		diags[i].Severity = &severity
		diags[i].Source = &source
	}
	return diags
}

// todoWarningDiagnostics reports every `todo` as a warning, as
// dbgWarningDiagnostics reports every `dbg`: the program checks and runs with
// it, `nomi build` refuses it, and the warning is the list of what is left to
// write. The range is the keyword; the message carries the reason.
func todoWarningDiagnostics(todos []*ast.Todo) []protocol.Diagnostic {
	var diags []protocol.Diagnostic
	severity := protocol.DiagnosticSeverityWarning
	source := "nomi-todo"
	code := "todo-expression"
	for _, todo := range todos {
		line := uint32(0)
		if todo.Line > 0 {
			line = uint32(todo.Line - 1)
		}
		col := uint32(0)
		if todo.Col > 0 {
			col = uint32(todo.Col - 1)
		}
		diags = append(diags, protocol.Diagnostic{
			Range: protocol.Range{
				Start: protocol.Position{Line: line, Character: col},
				End:   protocol.Position{Line: line, Character: col + uint32(len("todo"))},
			},
			Severity: &severity,
			Source:   &source,
			Code:     &protocol.IntegerOrString{Value: code},
			Message:  todoMessage(todo),
		})
	}
	return diags
}

// todoMessage is `todo "reason"`, or a note that the code is not written yet
// for a bare `todo`.
func todoMessage(todo *ast.Todo) string {
	if todo.Reason == nil {
		return "`todo`: code not written yet; `nomi build` refuses it"
	}
	return "todo " + strconv.Quote(todo.Reason.Value)
}

func filterExpectedFixtureTypeErrors(uri string, content string, errs []analysis.TypeError) []analysis.TypeError {
	if len(errs) == 0 || !isExpectedDiagnosticFixture(uri) {
		return errs
	}
	directives := testdirectives.Parse(content)
	if len(directives.TypeErrors) == 0 {
		return errs
	}

	matchedErrs := make([]bool, len(errs))
	var out []analysis.TypeError
	for _, expected := range directives.TypeErrors {
		found := false
		for i, err := range errs {
			if matchedErrs[i] {
				continue
			}
			if diagnosticMatchesExpectedTypeError(err, expected.Text) {
				matchedErrs[i] = true
				found = true
				break
			}
		}
		if !found {
			out = append(out, analysis.TypeError{
				Line:    expected.Line,
				Col:     1,
				Message: fmt.Sprintf("expected type error did not occur: %s", expected.Text),
			})
		}
	}
	for i, err := range errs {
		if !matchedErrs[i] {
			out = append(out, err)
		}
	}
	return out
}

func diagnosticMatchesExpectedTypeError(err analysis.TypeError, expected string) bool {
	return strings.Contains(err.Error(), expected) || strings.Contains(err.Message, expected)
}

// isExpectedDiagnosticFixture names the paths whose files MAY declare an
// `// expect type-error:` directive and have the matching diagnostic
// suppressed.
//
// Both entries are fixtures that are deliberately not clean, and the gate is a
// path check rather than a blanket allowance because the directive must not
// become a way to silence a diagnostic in real source. It stays OPT-IN per
// file: a fixture under one of these paths is filtered only for the errors it
// spells out, and an unmatched expectation is itself reported.
//
//   - `internal/analysis/testdata/orphan_violator*` — orphan-rule fixtures that
//     the analyzer must reject.
//   - `internal/irbuild/testdata` — IR builder fixtures. Most are valid Nomi that
//     the BUILDER refuses, which publishes nothing; but a fixture can need
//     source the ANALYZER rejects. `appnostage/reader.nomi` reads an
//     application field with no entry boot that returns its type, which the
//     analyzer rejects.
func isExpectedDiagnosticFixture(uri string) bool {
	path := fileuri.ToPath(uri)
	path = strings.ReplaceAll(path, "\\", "/")
	return strings.Contains(path, "/internal/analysis/testdata/orphan_violator") ||
		strings.Contains(path, "/internal/irbuild/testdata/")
}

// widenParseErrors gives each parse error the extent of the token it is
// reported at, as analysis.CompleteSpans gives a type error.
func widenParseErrors(tokens func() []token.Token, diags []protocol.Diagnostic) {
	points := make([]analysis.TypeError, len(diags))
	for i, d := range diags {
		points[i] = analysis.TypeError{Line: int(d.Range.Start.Line) + 1, Col: int(d.Range.Start.Character) + 1}
	}
	for i, e := range analysis.CompleteSpansFrom(tokens, points) {
		diags[i].Range = errorRange(e.Line, e.Col, e.EndLine, e.EndCol)
	}
}

// snapInterfaceValueHints are the advice of snap's document that a type
// parameter can be an interface value (analysis.InterfaceValueHints, which
// gives a std file, the source tree's or a materialized copy, none).
// tokens, when not nil, answers the document's tokens.
func snapInterfaceValueHints(snap *analysis.DocSnapshot, tokens func() []token.Token) []analysis.TypeError {
	if snap == nil || snap.Analysis == nil {
		return nil
	}
	if tokens == nil {
		tokens = func() []token.Token { return lexer.Lex(snap.Content) }
	}
	return analysis.InterfaceValueHints(snap.Analysis, snap.Nodes, tokens)
}

// interfaceValueDiagnostics reports each type parameter that can be an
// interface value as a hint, not an error, since the program means the
// same either way. The range is the type parameter's name; the code action
// offers its fix (typeErrorFixes).
func interfaceValueDiagnostics(uri string, hints []analysis.TypeError) []protocol.Diagnostic {
	diags := typeErrorsToDiagnosticsIn(uri, hints)
	severity := protocol.DiagnosticSeverityHint
	source := "nomi"
	for i := range diags {
		diags[i].Severity = &severity
		diags[i].Source = &source
	}
	return diags
}

// restatedPathDiagnostics reports each operand in a field's new value that
// reads the field's current value by its path
// (analysis.FileAnalysis.RestatedPaths) as a hint that `..` writes it: the
// program means the same either way. The range is the path.
func restatedPathDiagnostics(fa *analysis.FileAnalysis, nodes []ast.Node) []protocol.Diagnostic {
	if fa == nil || len(fa.RestatedPaths) == 0 {
		return nil
	}
	var diags []protocol.Diagnostic
	severity := protocol.DiagnosticSeverityHint
	source := "nomi"
	code := "restated-current-value"
	for _, node := range nodes {
		ast.Inspect(node, func(n ast.Node) bool {
			p, ok := n.(*ast.FieldAccess)
			if !ok {
				return true
			}
			name, restated := fa.RestatedPaths[p]
			if !restated || p.Field == nil {
				return true
			}
			root := ast.Node(p)
			for {
				inner, ok := root.(*ast.FieldAccess)
				if !ok {
					break
				}
				root = inner.Object
			}
			id, ok := root.(*ast.Ident)
			if !ok || id.Line <= 0 || p.Field.Line != id.Line {
				return false
			}
			start := protocol.Position{Line: uint32(id.Line - 1), Character: uint32(id.Col - 1)}
			end := protocol.Position{Line: start.Line, Character: uint32(p.Field.Col - 1 + len(p.Field.Name))}
			diags = append(diags, protocol.Diagnostic{
				Range:    protocol.Range{Start: start, End: end},
				Severity: &severity,
				Source:   &source,
				Code:     &protocol.IntegerOrString{Value: code},
				Message:  fmt.Sprintf("this reads the value `%s` already holds here, which `..` writes", name),
			})
			return false
		})
	}
	return diags
}

// redundantAscriptionDiagnostics marks each `value as Type` of nodes whose
// value has the type without it (analysis.FileAnalysis.RedundantAscriptions)
// as unnecessary: a hint, not an error, since the program means the same.
// The range is `as Type`.
func redundantAscriptionDiagnostics(fa *analysis.FileAnalysis, nodes []ast.Node) []protocol.Diagnostic {
	if fa == nil || len(fa.RedundantAscriptions) == 0 {
		return nil
	}
	var diags []protocol.Diagnostic
	severity := protocol.DiagnosticSeverityHint
	source := "nomi"
	code := "redundant-ascription"
	for _, node := range nodes {
		ast.Inspect(node, func(n ast.Node) bool {
			a, ok := n.(*ast.Ascription)
			if !ok || !fa.RedundantAscriptions[a] || a.Line <= 0 {
				return true
			}
			text := a.Type.TypeString()
			start := protocol.Position{Line: uint32(a.Line - 1), Character: uint32(a.Col - 1)}
			end := protocol.Position{Line: start.Line, Character: start.Character + uint32(len("as ")+len(text))}
			diags = append(diags, protocol.Diagnostic{
				Range:    protocol.Range{Start: start, End: end},
				Severity: &severity,
				Source:   &source,
				Code:     &protocol.IntegerOrString{Value: code},
				Tags:     []protocol.DiagnosticTag{protocol.DiagnosticTagUnnecessary},
				Message:  fmt.Sprintf("`as %s` is redundant: the value already has type `%s`", text, text),
			})
			return true
		})
	}
	return diags
}
