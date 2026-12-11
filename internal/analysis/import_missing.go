package analysis

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/pkgcache"
	"github.com/nomi-language/nomi/internal/suggest"
)

// importMiss is an import path the loader has no file for.
type importMiss struct {
	// root is the directory the path was resolved against: the project
	// root, a dependency's root, or the standard library's.
	root string
	// path is the path below root, without the module head a self-name or
	// cross-module import starts with.
	path []string
	// dep is the cross-module short name the import started with, or "".
	dep string
	// std is set for a `std/...` import.
	std bool
	// dir is the loader's answer when the path names a directory and no
	// file: a directory import (spec §14 *Directory imports*).
	dir *DirectoryError
}

// reportMissingModule records the error for an import whose file part (the
// path segments naming the file, written as segs) resolved to no file. A nil
// miss reports nothing.
func (b *builder) reportMissingModule(n *ast.ImportStmt, segs []ast.Node, miss *importMiss) {
	if miss == nil || len(segs) == 0 || (len(miss.path) == 0 && miss.dep == "") {
		return
	}
	written := make([]string, len(segs))
	for i, seg := range segs {
		written[i] = ast.ImportNodeName(seg)
	}
	name := strings.Join(written, ast.PathSeparator)

	var msg, hint string
	if len(miss.path) == 0 {
		msg, hint = b.packageRootImport(n, name, miss)
		b.file.TypeErrors = append(b.file.TypeErrors, importPathError(n, segs, msg).WithHint(hint))
		return
	}
	if miss.dir != nil && miss.dir.Package {
		dir := "./" + strings.Join(miss.path, "/")
		b.file.TypeErrors = append(b.file.TypeErrors, importPathError(n, segs,
			fmt.Sprintf("`%s` is another package's directory: it holds a nomi.toml", name)).
			WithHint(fmt.Sprintf("a package is reached by its own name: run `nomi add %s` and import it by that name", dir)))
		return
	}
	leaf := miss.path[len(miss.path)-1]
	file := leaf + ".nomi"

	switch {
	case miss.std:
		rel := strings.Join(miss.path, "/")
		msg = fmt.Sprintf("no module `%s`: the standard library has no %s.nomi", name, rel)
		if best := suggest.Closest(strings.Join(miss.path, ast.PathSeparator), b.publicStdModules()); best != "" {
			hint = "did you mean 'std::" + best + "'?"
		}
	default:
		dir := filepath.Join(append([]string{miss.root}, miss.path[:len(miss.path)-1]...)...)
		switch {
		case miss.dep != "":
			msg = fmt.Sprintf("no module `%s`: package `%s` has no file %s", name, miss.dep,
				filepath.ToSlash(filepath.Join(append(miss.path[:len(miss.path)-1:len(miss.path)-1], file)...)))
		case miss.root == "":
			msg = fmt.Sprintf("no module `%s`: no file %s", name, file)
		default:
			msg = fmt.Sprintf("no module `%s`: no file %s in %s", name, file, b.describeDir(dir))
		}
		if miss.root != "" {
			hint = missingModuleHint(dir, leaf, written)
		}
		// The import's head may name no dependency of the project, or
		// one whose directory is not a package.
		if miss.dep == "" && b.projectRoot != "" {
			problem, modHint, unlisted := pkgcache.ImportProblem(b.projectRoot, written[0])
			switch {
			case problem != "" && !unlisted:
				msg, hint = fmt.Sprintf("no module `%s`: %s", written[0], problem), modHint
			case problem != "" && hint == "" && !localHead(miss):
				msg, hint = msg+", and "+problem, modHint
			}
		}
		// The path may name a module the project needs that is not
		// downloaded yet: the language server never downloads, so it says
		// how to.
		if miss.dep == "" && b.projectRoot != "" {
			if fetch := pkgcache.MissingHint(b.projectRoot); fetch != "" {
				hint = fetch
			}
		}
	}

	b.file.TypeErrors = append(b.file.TypeErrors, importPathError(n, segs, msg).WithHint(hint))
}

// localHead reports whether the first name of miss's path is a file or a
// directory where the import looked, so the path means a project file and
// a dependency nomi.toml lacks is beside the point.
func localHead(miss *importMiss) bool {
	if miss.root == "" || len(miss.path) == 0 {
		return false
	}
	head := filepath.Join(miss.root, miss.path[0])
	if _, err := os.Stat(head); err == nil {
		return true
	}
	_, err := os.Stat(head + ".nomi")
	return err == nil
}

// importPathError is msg at the import path written as segs.
func importPathError(n *ast.ImportStmt, segs []ast.Node, msg string) TypeError {
	e := TypeError{Line: n.Line, Col: n.Col, Message: msg}
	if first, ok := spanOf(segs[0]); ok {
		e.Line, e.Col, e.EndLine, e.EndCol = first.StartLine, first.StartCol, first.EndLine, first.EndCol
		if last, ok := spanOf(segs[len(segs)-1]); ok {
			e.EndLine, e.EndCol = last.EndLine, last.EndCol
		}
	}
	return e
}

// packageRootImport is the error and hint for an import whose file part is a
// package's short name alone (`import std`, `import std.io`). A package is a
// directory, so there is no file to import. When the import selects a name
// that is a file in that package, the hint spells the file import: `std.io`
// is `std::io`.
func (b *builder) packageRootImport(n *ast.ImportStmt, name string, miss *importMiss) (string, string) {
	msg := fmt.Sprintf("`%s` is a package, not a file; an import names a file in it", name)
	if len(n.Names) == 0 {
		return msg, fmt.Sprintf("import a file in it, such as `%s::%s`", name, b.exampleFile(miss))
	}
	selected := ast.ImportNodeName(n.Names[0])
	if b.packageHasFile(miss, selected) {
		spelled := name + ast.PathSeparator + selected
		if !n.Braced && len(n.Names) == 1 && len(n.Aliases) == 1 && n.Aliases[0] != nil {
			spelled += " as " + ast.ImportNodeName(n.Aliases[0])
		}
		return msg, fmt.Sprintf("did you mean try `import %s`", spelled)
	}
	return msg, fmt.Sprintf("import a file in it, such as `%s::%s`", name, b.exampleFile(miss))
}

// packageHasFile reports whether file.nomi is at the root of the package miss
// names.
func (b *builder) packageHasFile(miss *importMiss, file string) bool {
	if miss.std {
		for _, name := range b.stdlibModuleNames() {
			if name == file {
				return true
			}
		}
		return false
	}
	if miss.root == "" {
		return false
	}
	info, err := os.Stat(filepath.Join(miss.root, file+".nomi"))
	return err == nil && !info.IsDir()
}

// exampleFile is a file at the root of the module miss names, for a hint.
func (b *builder) exampleFile(miss *importMiss) string {
	if miss.std {
		return "io"
	}
	if miss.root != "" {
		entries, _ := os.ReadDir(miss.root)
		for _, e := range entries {
			if !e.IsDir() && strings.HasSuffix(e.Name(), ".nomi") && !strings.HasSuffix(e.Name(), "_test.nomi") {
				return strings.TrimSuffix(e.Name(), ".nomi")
			}
		}
	}
	return "file"
}

// describeDir names dir for a diagnostic in the file being built: relative
// to that file's directory, or "this file's directory" when it is that
// directory.
func (b *builder) describeDir(dir string) string {
	base := b.projectRoot
	if b.file != nil && b.file.FilePath != "" {
		base = filepath.Dir(b.file.FilePath)
	}
	rel, err := filepath.Rel(base, dir)
	if err != nil {
		return dir
	}
	if rel == "." {
		return "this file's directory"
	}
	return filepath.ToSlash(rel) + "/"
}

// missingModuleHint is the hint for an import of leaf, a file missing from
// dir, written as the path segments written: that leaf is a directory, or
// the sibling file its name is a misspelling of.
func missingModuleHint(dir, leaf string, written []string) string {
	spell := func(name string) string {
		return strings.Join(append(append([]string(nil), written[:len(written)-1]...), name), ast.PathSeparator)
	}
	entries, err := os.ReadDir(dir)
	if err != nil {
		return ""
	}
	var files []string
	for _, e := range entries {
		if !e.IsDir() && strings.HasSuffix(e.Name(), ".nomi") && !strings.HasSuffix(e.Name(), "_test.nomi") {
			files = append(files, strings.TrimSuffix(e.Name(), ".nomi"))
		}
	}
	if info, err := os.Stat(filepath.Join(dir, leaf)); err == nil && info.IsDir() {
		inner, _ := os.ReadDir(filepath.Join(dir, leaf))
		for _, e := range inner {
			if !e.IsDir() && strings.HasSuffix(e.Name(), ".nomi") && !strings.HasSuffix(e.Name(), "_test.nomi") {
				return fmt.Sprintf("`%s` is a directory; import a file in it, such as `%s::%s`",
					spell(leaf), spell(leaf), strings.TrimSuffix(e.Name(), ".nomi"))
			}
		}
		return fmt.Sprintf("`%s` is a directory, and an import names a .nomi file", spell(leaf))
	}
	if best := suggest.Closest(leaf, files); best != "" {
		return "did you mean '" + spell(best) + "'?"
	}
	return ""
}

// stdlibModuleNames are the standard library's module paths below `std/`:
// every module, when the build was handed a stdlib built a module at a time
// (stdModuleNamesOf).
func (b *builder) stdlibModuleNames() []string {
	return stdModuleNamesOf(b.stdlibFAs)
}
