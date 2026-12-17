package hoverdoc

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/std"
)

// The hover of a name an import binds, at the import or at a use, and of a
// segment of an import's path, says what the name is and where it comes
// from, from what the checker recorded for it (analysis.recordImportPath):
//
//   - a package (Symbol.ImportedPackage): `package `play`, from
//     `../play` (nomi.toml)`, from the importing package's entry for it,
//     then what the name also is, the file or the root directory;
//   - a file: `module `db::posts``, then the first paragraph of its `//#`
//     comment (Scope.ModuleDoc), and for a std module a link to its
//     reference page;
//   - a directory: `directory `views::admin``, then what it holds;
//   - each under an `as` alias says the alias.

// maxListed is how many of a directory's files and directories a hover
// names before it says how many more there are.
const maxListed = 8

// renderModuleHover is the hover of sym, a SymbolModule: an imported file,
// or one a path below an import's name reaches.
func renderModuleHover(sym *analysis.Symbol) string {
	path, alias := sym.Name, ""
	if imp, ok := sym.Node.(*ast.ImportStmt); ok {
		path = analysis.ImportSpelledPath(imp)
		if i := strings.Index(sym.Name, ast.PathSeparator); i >= 0 {
			// A file a path below an import's name reaches
			// (`admin::users`): the import's path with the use's segments
			// after it.
			path += sym.Name[i:]
		} else {
			alias = aliasOf(imp)
		}
	}
	head := "module `" + path + "`" + alias
	if sym.ImportedPackage != nil {
		head = packageLine(sym.ImportedPackage)
	}
	parts := []string{head}
	if sym.ModuleScope != nil {
		parts = appendNonEmpty(parts, FirstParagraph(sym.ModuleScope.ModuleDoc))
	}
	if name, ok := stdModuleName(sym, path); ok && analysis.IsPublicStdModule(name) {
		parts = append(parts, "More in the [reference]("+analysis.StdReferenceURL(name)+")")
	}
	return strings.Join(parts, "\n\n")
}

// renderDirectoryHover is the hover of sym, a SymbolDirectory: a directory
// an import binds, a package's root, or a directory a segment of an
// import's path names.
func renderDirectoryHover(sym *analysis.Symbol) string {
	d := sym.Directory
	if p := sym.ImportedPackage; p != nil {
		parts := []string{packageLine(p)}
		if p.Std {
			return strings.Join(append(parts, "More in the [reference](https://nomi-lang.org/reference/)"), "\n\n")
		}
		if d != nil {
			parts = appendNonEmpty(parts, listing(d.Listing))
		}
		return strings.Join(parts, "\n\n")
	}
	spelled, alias := sym.Name, ""
	imp, _ := sym.Node.(*ast.ImportStmt)
	if d != nil {
		spelled = d.Spelled
	}
	if imp != nil && spelled == analysis.ImportSpelledPath(imp) {
		alias = aliasOf(imp)
	}
	parts := []string{"directory `" + spelled + "`" + alias}
	if d != nil {
		parts = appendNonEmpty(parts, listing(d.Listing))
	}
	return strings.Join(parts, "\n\n")
}

// packageLine is the line that says p is a package and where the importing
// package takes it from, as its nomi.toml writes it.
func packageLine(p *analysis.ImportedPackage) string {
	head := "package `" + p.Name + "`"
	e := p.Entry
	switch {
	case p.Std:
		return head + ", the standard library"
	case p.Own:
		return head + ", the package this file is in"
	case e.Dir != "":
		return head + ", from `" + e.Dir + "` (nomi.toml)"
	case e.Repo != "":
		id := e.Repo
		if e.Subdir != "" {
			id += "/" + e.Subdir
		}
		head += ", from `" + id + "`"
		if e.Version != "" {
			head += " at `" + e.Version + "`"
		}
		return head + " (nomi.toml)"
	}
	return head
}

// aliasOf is ", imported as `name`" for a path-only import under an `as`
// alias, and "" for one without.
func aliasOf(imp *ast.ImportStmt) string {
	if imp.ModuleAlias == nil || len(imp.Names) > 0 {
		return ""
	}
	return ", imported as `" + ast.ImportNodeName(imp.ModuleAlias) + "`"
}

// listing names what a directory holds, its files and then its
// directories, at most maxListed of them. "" when nothing says.
func listing(dir *analysis.DirectoryError) string {
	if dir == nil {
		return ""
	}
	var names []string
	for _, f := range dir.Files {
		names = append(names, "`"+f+".nomi`")
	}
	for _, d := range dir.Dirs {
		names = append(names, "`"+d+"/`")
	}
	switch n := len(names); {
	case n == 0:
		return "Holds no files."
	case n > maxListed:
		return fmt.Sprintf("Holds %s and %d more.", strings.Join(names[:maxListed], ", "), n-maxListed)
	case n == 1:
		return "Holds " + names[0] + "."
	default:
		return "Holds " + strings.Join(names[:n-1], ", ") + " and " + names[n-1] + "."
	}
}

// FirstParagraph is the first paragraph of doc, a module's `//#` comment
// or the documentation completion gives an item (the tour's editors show
// it): the paragraph a reference page opens with, before any heading or
// code block.
func FirstParagraph(doc string) string {
	var para []string
	for _, line := range strings.Split(doc, "\n") {
		if strings.TrimSpace(line) == "" || strings.HasPrefix(line, "#") || strings.HasPrefix(line, "```") {
			if len(para) > 0 {
				break
			}
			continue
		}
		para = append(para, line)
	}
	return strings.Join(para, "\n")
}

// appendNonEmpty is parts with s after them, when s is not "".
func appendNonEmpty(parts []string, s string) []string {
	if s == "" {
		return parts
	}
	return append(parts, s)
}

// stdModuleName is the std module an import or implicit module reference
// names, as `std::io` names `io` and `std::http::testing` names
// `http/testing`; ok is false for a project module.
func stdModuleName(sym *analysis.Symbol, path string) (string, bool) {
	if _, isImport := sym.Node.(*ast.ImportStmt); !isImport {
		if _, ok := std.ReadFile(sym.Name); ok {
			return sym.Name, true
		}
		return "", false
	}
	name, ok := strings.CutPrefix(path, "std::")
	if !ok || strings.Contains(name, ".") {
		return "", false
	}
	name = strings.ReplaceAll(name, "::", "/")
	if strings.Contains(name, ":") {
		return "", false
	}
	return name, true
}
