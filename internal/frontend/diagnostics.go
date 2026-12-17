package frontend

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/rt"
	"github.com/nomi-language/nomi/std"
)

// Diagnostic is one error the front end found in a file, or, with
// Warning, one it reports and goes on past.
type Diagnostic struct {
	// Warning marks a diagnostic the program compiles and runs with (an
	// `embed` pattern whose base does not exist yet), which is shown as a
	// warning rather than an error.
	Warning bool
	// Hint marks, beside Warning, advice the program means the same
	// without (analysis.FileHints): a redundant `as Type`, a restated
	// current value. A host reports it only when asked (`nomi check
	// --hints`), shown as a hint.
	Hint bool
	// Path is the file's absolute path, or an in-memory file's name
	// ("main.nomi").
	Path string
	// Line and Col are 1-based and start the span the error is about. Col
	// is 0 when only the line is known. EndLine and EndCol are one past the
	// span's last byte; EndLine is 0 when the error names only a point.
	// Columns count bytes.
	Line, Col       int
	EndLine, EndCol int
	// Message is the error's primary sentence.
	Message string
	// Hints are standalone suggestions ("did you mean 'count'?").
	Hints []string
	// Related are other locations the error refers to.
	Related []Related
	// SourceLine is the text of line Line, so the error can be shown with
	// its source without reading the file. Empty when the file was not
	// available.
	SourceLine string
	// Code is an optional machine-readable class, for a host that reports
	// the error under one (the language server): "invalid-literal" for a
	// backtick typed literal that fails its compile-time check. Empty for
	// the rest.
	Code string
	// Args are what the message names that a reader of Code acts on
	// (analysis.TypeError.Args): the name of an "unknown-type".
	Args []string
	// Fix, when set, is the edit that repairs the error (parser.Fix): text
	// edits an agent or an editor applies as they are.
	Fix *parser.Fix
}

// Related is a location a diagnostic refers to: the declaration a
// requirement comes from, the first definition of a redeclared name.
type Related struct {
	Path            string
	Line, Col       int
	EndLine, EndCol int
	Message         string
}

// String is the diagnostic in its short form, the `path:line:col: message`
// compilers use, so a terminal or an editor can jump to it. Each hint
// follows on a line of its own as `path:line:col: help: ...` and each
// related location as `path:line:col: note: ...`, so every line of the form
// parses the same way. An absolute path is shown relative to the working
// directory when it is under it.
func (d Diagnostic) String() string {
	var b strings.Builder
	at := location(d.Path, d.Line, d.Col)
	if d.Hint {
		b.WriteString(at + ": hint: " + d.Message)
	} else if d.Warning {
		b.WriteString(at + ": warning: " + d.Message)
	} else {
		b.WriteString(at + ": " + d.Message)
	}
	for _, h := range d.Hints {
		b.WriteString("\n" + at + ": help: " + OneLineHint(h))
	}
	for _, r := range d.Related {
		b.WriteString("\n" + location(r.Path, r.Line, r.Col) + ": note: " + r.Message)
	}
	return b.String()
}

// OneLineHint is hint on one line, for the short form: its lines trimmed and
// joined with "; ", except that a line ending in ':' or '{', or a line that
// is only '}', joins with a space. The import-block hint reads
// `... an import block: import; std::io; std::regex.Regex; end`, which
// parses as the block it stands for.
func OneLineHint(hint string) string {
	var b strings.Builder
	prev := ""
	for _, line := range strings.Split(hint, "\n") {
		line = strings.TrimSpace(line)
		if line == "" {
			continue
		}
		if prev != "" {
			if strings.HasSuffix(prev, ":") || strings.HasSuffix(prev, "{") || line == "}" {
				b.WriteString(" ")
			} else {
				b.WriteString("; ")
			}
		}
		b.WriteString(line)
		prev = line
	}
	return b.String()
}

// location is `path:line:col`, with the parts that are known.
func location(path string, line, col int) string {
	if filepath.IsAbs(path) {
		path = rt.DisplayPath(path)
	}
	switch {
	case line <= 0:
		return path
	case col <= 0:
		return fmt.Sprintf("%s:%d", path, line)
	}
	return fmt.Sprintf("%s:%d:%d", path, line, col)
}

// Diagnostics is the error the front end answers for a program it rejects:
// every diagnostic, in its short form, one after another.
type Diagnostics []Diagnostic

func (ds Diagnostics) Error() string {
	lines := make([]string, len(ds))
	for i, d := range ds {
		lines[i] = d.String()
	}
	return strings.Join(lines, "\n")
}

// OwnLines marks the error's text as lines that each stand on their own, so
// a report prints them below the failing file's name (rt.TestReporter).
func (ds Diagnostics) OwnLines() bool { return true }

// typeDiagnostics are errs, found in the file at path, whose text src is
// when known ("" otherwise).
func typeDiagnostics(path, src string, errs []analysis.TypeError) Diagnostics {
	if src != "" {
		errs = analysis.CompleteSpans(src, errs)
	}
	lines := sourceLines(src)
	ds := make(Diagnostics, len(errs))
	for i, e := range errs {
		d := Diagnostic{
			Path: path, Line: e.Line, Col: e.Col, EndLine: e.EndLine, EndCol: e.EndCol,
			Message: e.Message, Hints: e.Hints, Code: e.Code, Args: e.Args, Fix: e.Fix,
		}
		for _, r := range e.Related {
			rp := r.File
			if rp == "" {
				rp = path
			}
			d.Related = append(d.Related, Related{Path: rp, Line: r.Line, Col: r.Col, EndLine: r.EndLine, EndCol: r.EndCol, Message: r.Message})
		}
		if e.Line >= 1 && e.Line <= len(lines) {
			d.SourceLine = lines[e.Line-1]
		}
		ds[i] = d
	}
	return ds
}

// NewDiagnostic is one error at line and col of the file at path, with its
// span and source line completed from the file's text as the front end's own
// diagnostics are: src when given, and otherwise the file as fileSource reads
// it. For an error found past the front end, such as a body the compiler
// accepted and cannot lower (vmhost.Program.Unsupported).
func NewDiagnostic(path, src string, line, col int, message string) Diagnostic {
	if src == "" {
		src = fileSource(path)
	}
	return typeDiagnostics(path, src, []analysis.TypeError{{Line: line, Col: col, Message: message}})[0]
}

// WarningDiagnostics are warns, found in the file at path, as warnings,
// with their spans and source lines completed from src, or from the file
// when src is "".
func WarningDiagnostics(path, src string, warns []analysis.TypeError) Diagnostics {
	if len(warns) == 0 {
		return nil
	}
	if src == "" {
		src = fileSource(path)
	}
	ds := typeDiagnostics(path, src, warns)
	for i := range ds {
		ds[i].Warning = true
	}
	return ds
}

// HintDiagnostics are hints, found in the file at path, as warnings marked
// Hint, completed from src as WarningDiagnostics completes them.
func HintDiagnostics(path, src string, hints []analysis.TypeError) Diagnostics {
	ds := WarningDiagnostics(path, src, hints)
	for i := range ds {
		ds[i].Hint = true
	}
	return ds
}

// parseDiagnostics are a parse's errors in the file at path, whose text src
// is when known.
func parseDiagnostics(path, src string, errs []parser.ParseError) Diagnostics {
	tes := make([]analysis.TypeError, len(errs))
	for i, e := range errs {
		tes[i] = analysis.TypeError{Line: e.Line, Col: e.Col, Code: e.Code, Message: e.Message, Hints: e.Hints, Fix: e.Fix}
	}
	return typeDiagnostics(path, src, tes)
}

// stdDefectDiagnostics are the syntax errors lib's embedded modules recorded
// (std.StdLib.SyntaxErrors), each at "std/<module>.nomi", or, when they
// parse, their check errors (std.StdLib.Errors), or nil when the stdlib
// parses and checks. What the checker says about a file recovery read only
// part of follows from the syntax error, so those come alone.
func stdDefectDiagnostics(lib *std.StdLib) Diagnostics {
	if lib == nil {
		return nil
	}
	var ds Diagnostics
	hint := "this file is the standard library built into this nomi, which does not parse; fix it and rebuild nomi"
	for _, name := range lib.SyntaxErrorModules() {
		path := "std/" + name + ".nomi"
		ds = append(ds, parseDiagnostics(path, fileSource(path), lib.SyntaxErrors[name])...)
	}
	if ds == nil {
		hint = "this file is the standard library built into this nomi, which does not check; fix it and rebuild nomi"
		for _, name := range lib.ErrorModules() {
			path := "std/" + name + ".nomi"
			ds = append(ds, typeDiagnostics(path, fileSource(path), lib.Errors[name])...)
		}
	}
	for i := range ds {
		ds[i].Hints = append(ds[i].Hints, hint)
	}
	return ds
}

// sourceLines splits src into lines, without their line endings.
func sourceLines(src string) []string {
	if src == "" {
		return nil
	}
	lines := strings.Split(src, "\n")
	for i, l := range lines {
		lines[i] = strings.TrimSuffix(l, "\r")
	}
	return lines
}

// fileSource is the text of the file a diagnostic names: a stdlib module
// ("std/<name>.nomi") from the embedded library, any other path from disk.
// "" when it cannot be read.
func fileSource(path string) string {
	if rest, ok := strings.CutPrefix(path, "std/"); ok && !filepath.IsAbs(path) {
		if data, ok := std.ReadFile(strings.TrimSuffix(rest, ".nomi")); ok {
			return string(data)
		}
		return ""
	}
	if !filepath.IsAbs(path) {
		return ""
	}
	data, err := os.ReadFile(path)
	if err != nil {
		return ""
	}
	return string(data)
}

// located gives err the file at path, whose text is src, when it is a
// positioned parse error, with every other syntax error the file holds
// (parser.ParseAll), so one run reports them all; any other error is
// answered as it is.
func located(path, src string, err error) error {
	var pe parser.ParseError
	if errors.As(err, &pe) {
		return parseDiagnostics(path, src, allSyntaxErrors(src, pe))
	}
	return err
}

// allSyntaxErrors are the syntax errors of src, in source order, first
// among them the error first a strict parse stopped at. When ParseAll
// answers that error itself, its list is the answer, with any second error
// it keeps on that line (two fields written `P{x, y}`); otherwise first
// stands for its line.
func allSyntaxErrors(src string, first parser.ParseError) []parser.ParseError {
	_, all := parser.ParseAll(lexer.Lex(src))
	answered := false
	for _, e := range all {
		if e.Line == first.Line && e.Col == first.Col && e.Message == first.Message {
			answered = true
		}
	}
	out := []parser.ParseError{first}
	for _, e := range all {
		if e.Line == first.Line && (!answered || e.Col == first.Col && e.Message == first.Message) {
			continue
		}
		out = append(out, e)
	}
	sort.SliceStable(out, func(i, j int) bool {
		return out[i].Line < out[j].Line || out[i].Line == out[j].Line && out[i].Col < out[j].Col
	})
	return out
}
