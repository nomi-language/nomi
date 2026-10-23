package analysis

import (
	"fmt"
	"path/filepath"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
)

// An extension's ProgramCheck and Navigation, over the declarations its
// expansions keep (extensionExpansion.call).

// CheckExtensionPrograms runs, for each extension the declarations of
// files (by module key) were expanded with, its ProgramCheck once over all
// of them, and answers the diagnostics by the module key of the file each
// is in. One in an input file, or in no file of files, is under "", for
// the entry to report.
func CheckExtensionPrograms(files map[string][]ast.Node) map[string][]TypeError {
	type group struct {
		exps []*extensionExpansion
		keys []string
	}
	groups := map[string]*group{}
	var order []string
	keys := make([]string, 0, len(files))
	for key := range files {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	for _, key := range keys {
		for _, n := range files[key] {
			kd, ok := n.(*ast.KeywordDecl)
			if !ok {
				continue
			}
			e := extensionExpansionOf(kd)
			if e == nil || e.call == nil || e.host == nil {
				continue
			}
			id := e.call.File + "\x00" + e.call.Name + "\x00" + e.root
			g := groups[id]
			if g == nil {
				g = &group{}
				groups[id] = g
				order = append(order, id)
			}
			g.exps = append(g.exps, e)
			g.keys = append(g.keys, key)
		}
	}
	var out map[string][]TypeError
	add := func(key string, te TypeError) {
		if out == nil {
			out = map[string][]TypeError{}
		}
		out[key] = append(out[key], te)
	}
	for _, id := range order {
		g := groups[id]
		first := g.exps[0]
		call := &ExtensionCheckCall{File: first.call.File, Root: first.call.Root, Module: first.call.Module, Name: first.call.Name, Config: first.call.Config}
		seen := map[string]bool{}
		for _, e := range g.exps {
			call.Decls = append(call.Decls, e.call.Decl)
			for _, in := range e.requested {
				if !seen[in.Path] {
					seen[in.Path] = true
					call.Inputs = append(call.Inputs, in)
				}
			}
		}
		sort.Slice(call.Inputs, func(i, j int) bool { return call.Inputs[i].Path < call.Inputs[j].Path })
		diags, failure := first.host.CheckAll(call)
		if failure != "" {
			kd := first.decl
			add(g.keys[0], TypeError{Line: kd.Line, Col: kd.Col, EndLine: kd.Line, EndCol: kd.Col + len(kd.Keyword),
				Message: fmt.Sprintf("the extension `%s` (module %s) could not check its declarations: %s", first.name, first.module, failure)})
			continue
		}
		for _, d := range diags {
			key, e := "", first
			for i, x := range g.exps {
				if filepath.ToSlash(filepath.Clean(d.Span.File)) == x.file {
					key, e = g.keys[i], x
					break
				}
			}
			te := e.diagnosticError(d)
			if key == "" && te.File == "" {
				// A span in the module's files that no declaration is in.
				te.File = filepath.Join(e.root, filepath.FromSlash(d.Span.File))
			}
			add(key, te)
		}
	}
	return out
}

// ExtensionDeclAt is the declaration of nodes an extension expanded whose
// body holds line and col, or nil.
func ExtensionDeclAt(nodes []ast.Node, line, col int) *ast.KeywordDecl {
	for _, n := range nodes {
		kd, ok := n.(*ast.KeywordDecl)
		if !ok || kd.Body == nil || extensionExpansionOf(kd) == nil {
			continue
		}
		sl, sc := kd.Body.Line, kd.Body.Col
		el, ec := kd.BodyPosition(len(kd.Body.Value))
		if kd.Body.Triple {
			el, ec = kd.Body.EndLine, kd.Body.EndCol
		}
		after := line > sl || line == sl && col >= sc
		before := line < el || line == el && col <= ec
		if after && before {
			return kd
		}
	}
	return nil
}

// ExtensionNavigate asks the extension that expanded kd, through its
// Navigation impl, about the position line and col of its body: op is
// "hover", "definition", "complete" or "actions", and diag the diagnostic
// an action is for. A definition's span is answered as a file path, absolute,
// and a position there. Nil when the extension answers nothing.
func ExtensionNavigate(kd *ast.KeywordDecl, op string, line, col int, diag *TypeError) *ExtensionAnswer {
	e := extensionExpansionOf(kd)
	if e == nil || e.call == nil || e.host == nil {
		return nil
	}
	nav := &ExtensionNavigation{
		File: e.call.File, Root: e.call.Root, Module: e.call.Module, Name: e.call.Name,
		Decl: e.call.Decl, Inputs: e.requested, Op: op, Line: line, Col: col,
	}
	if diag != nil {
		file := e.file
		if diag.File != "" {
			if rel, err := filepath.Rel(e.root, diag.File); err == nil {
				file = filepath.ToSlash(rel)
			}
		}
		nav.Diagnostic = ExtensionDiagnostic{
			Span:    ExtensionSpan{File: file, Line: diag.Line, Col: diag.Col, EndLine: diag.EndLine, EndCol: diag.EndCol},
			Message: diag.Message, Hints: diag.Hints,
		}
	}
	return e.host.Navigate(nav)
}

// ExtensionSpanPath is the absolute path of the file a span an extension
// answered names, under the declaring module's root of kd, and whether it
// stays under that root.
func ExtensionSpanPath(kd *ast.KeywordDecl, span ExtensionSpan) (string, bool) {
	e := extensionExpansionOf(kd)
	if e == nil {
		return "", false
	}
	file := filepath.ToSlash(filepath.Clean(span.File))
	if file == ".." || strings.HasPrefix(file, "../") || filepath.IsAbs(span.File) {
		return "", false
	}
	return filepath.Join(e.root, filepath.FromSlash(file)), true
}

// ExtensionRoot is the root of the module that declares kd, where a tool
// an action of its extension names runs; ok is false when no extension
// expanded kd.
func ExtensionRoot(kd *ast.KeywordDecl) (root string, ok bool) {
	e := extensionExpansionOf(kd)
	if e == nil {
		return "", false
	}
	return e.root, true
}

// ExtensionFailed reports whether an extension declined a declaration among
// the files' nodes: it ran, reported an error and declared nothing. What
// that declaration would have declared is missing from its file, so the
// program's other errors follow from the failure (a name another file
// imports, a type a signature names, a call's result) and say nothing the
// extension's own error does not. Like a syntax error in an imported file,
// the failure is reported alone (ExtensionErrorsAlone). An extension that
// could not run, or wrote ill-formed code, is not a declined declaration:
// the program's errors, the extension's own file's among them, say why.
func ExtensionFailed(files map[string][]ast.Node) bool {
	for key, nodes := range files {
		if IsStdlibKey(key) {
			continue
		}
		for _, n := range nodes {
			kd, ok := n.(*ast.KeywordDecl)
			if !ok {
				continue
			}
			if e := extensionExpansionOf(kd); e != nil && e.declined {
				return true
			}
		}
	}
	return false
}

// ExtensionErrorsAlone is what a file reports when an extension declaration
// of its program failed (ExtensionFailed): the errors its own extension
// declarations report, then checks, its extensions' ProgramCheck
// diagnostics.
func ExtensionErrorsAlone(nodes []ast.Node, checks []TypeError) []TypeError {
	var out []TypeError
	for _, n := range nodes {
		if kd, ok := n.(*ast.KeywordDecl); ok {
			out = append(out, ExtensionErrors(kd)...)
		}
	}
	return append(out, checks...)
}

// ExtensionErrors are the errors kd's expansion reports about the
// declaration and its inputs, before its code is checked.
func ExtensionErrors(kd *ast.KeywordDecl) []TypeError {
	if e := extensionExpansionOf(kd); e != nil {
		return e.errs
	}
	return nil
}

// ExtensionOf names the extension that expanded kd, as `name` (module m),
// and whether one did.
func ExtensionOf(kd *ast.KeywordDecl) (name, module string, ok bool) {
	e := extensionExpansionOf(kd)
	if e == nil {
		return "", "", false
	}
	return e.name, e.module, true
}
