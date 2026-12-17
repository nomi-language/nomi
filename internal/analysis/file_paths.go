package analysis

import (
	"errors"
	"fmt"
	"path/filepath"
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/suggest"
)

// Short names, paths below an import's name, and directory imports (spec
// §14 *Short names* and *Directory imports*).
//
// A path-only import binds one name: the last segment of its path or its
// `as` alias. A selective import with `self` binds its file's name too.
// When the path names a file, the name is the file's (`posts` for `import
// db::posts`), a SymbolModule. When it names a directory and no file, the
// name is the directory's (`admin` for `import views::admin`), a
// SymbolDirectory.
//
// Either way, after an import whose path is P and which binds the name B,
// a path `B::rest` written at a use names the file `import P::rest` names:
// after `import views::admin` (a directory), `admin::users` is
// views/admin/users.nomi; after `import std::jobs` (a file),
// `jobs::testing` is std::jobs::testing; after `import sqlite` (a
// dependency's file of its own name), `sqlite::jobs` is jobs.nomi at that
// package's root. `.` after a name reaches a member of the file, `::`
// another file. The binding's DirectoryBinding holds P, a directory's
// listing, and the file each path reaches. A file import has one only when
// a path is written below its name, and lists what is below the file only
// when a path names no file there (reachError) or the language server asks
// (BelowFile), so an import with no path below it reads no directory
// (TestFilePath_AnImportListsNothingBelowItsName).
//
// The import's PathUses, which the parser collects from the file's text,
// are the paths below the name. reachBelow resolves each of them as the
// import of P with the use's segments after it, and binds the file under
// the use's spelling, `admin::users`, in the import's scope and module
// tables; no identifier can spell that name, so nothing else takes it, and
// every pass that reads a qualifier by name reads a path as it reads a
// short name (ast.QualifierIdent). Only those files are loaded.
//
// A path at a use is checked where it is written (walkPath): its first
// segment must be a name an import binds, in the closest scope that binds
// the name. Anything else is an error that says what the file imports
// instead.
//
// Two imports may not bind one name: the second is an error that says to
// import what is above the two files and write the paths
// (`db::notifications`, `http::testing`), and to alias one only where
// nothing above a file can be named. Neither may an import bind a name a
// declaration of the file holds.

// ImportedPath is a path-only import at the top of a file: the path as
// written, the name it binds, and whether it names a directory.
type ImportedPath struct {
	Spelled string // `db::posts`
	Bound   string // `posts`, or the alias
	Dir     bool
	Line    int
	stmt    *ast.ImportStmt
}

// what is what imp's path names: "directory" or "file".
func (imp ImportedPath) what() string {
	if imp.Dir {
		return "directory"
	}
	return "file"
}

// DirectoryBinding is what is below the name a path-only or `self` import
// binds: a directory import's directory (SymbolDirectory), or what is below
// an imported file (SymbolModule). An import of a file has one only when
// its scope writes a path below its name (PathUses).
type DirectoryBinding struct {
	// Path is the import's path as resolution reads it: `views/admin`,
	// `std`, `std/jobs`, or a package's name.
	Path []string
	// Spelled is the path as written, `views::admin`.
	Spelled string
	// Listing is what a directory import's directory holds. Nil below a
	// file, where it is worked out from Path when an error or the language
	// server asks (BelowFile).
	Listing *DirectoryError
	// Reached maps each use path the import's scope writes (`users`,
	// `reports::daily`) to the binding of the file it reaches.
	Reached map[string]*Symbol
	// unreached holds the error for each use path that reaches no file:
	// its message and hint, placed at each use.
	unreached map[string]TypeError
}

// moduleComment is the `//#` module comment of the file whose top-level
// nodes are nodes: each `//#` line written above a declaration, in order,
// without its `//#` and the space after it (Scope.ModuleDoc).
func moduleComment(nodes []ast.Node) string {
	var lines []string
	for _, n := range nodes {
		carrier, ok := n.(ast.HasTrivia)
		if !ok {
			continue
		}
		for _, t := range carrier.GetLeading() {
			if rest, ok := strings.CutPrefix(t.Text, "//#"); ok && t.Kind == ast.TriviaComment {
				lines = append(lines, strings.TrimPrefix(rest, " "))
			}
		}
	}
	return strings.Join(lines, "\n")
}

// importedPackage is the package the first name of path, an import's path
// as this file writes it, names, or nil when that name is a file or a
// directory of the file's own package (spec §14 *Modules and packages*).
func (b *builder) importedPackage(path []string) *ImportedPackage {
	if len(path) == 0 {
		return nil
	}
	t := b.importDest(path)
	if !t.named {
		return nil
	}
	p := &ImportedPackage{Name: path[0]}
	switch t.pkg {
	case "std":
		p.Std = true
	case b.inPackage:
		p.Own = true
	default:
		p.Entry = b.packageIndex.Entries[b.inPackage][path[0]]
	}
	return p
}

// recordImportPath records, for hover and go-to-definition, what each
// segment of path, n's file path, names: the last one is file, the file or
// directory the path names, which a package's name alone also names
// (file.ImportedPackage); a first segment of a longer path that is a
// package's name is that package's root; and each other segment is the
// directory the path names up to it. A segment under an `as` alias is a
// copy of file under the segment's own name.
func (b *builder) recordImportPath(n *ast.ImportStmt, path []string, file *Symbol) {
	pkg := b.importedPackage(path)
	if len(path) == 1 {
		file.ImportedPackage = pkg
	}
	spelled := make([]string, len(path))
	for i, seg := range n.ModulePath[:len(path)] {
		name := ast.ImportNodeName(seg)
		spelled[i] = name
		pos := Pos{Line: seg.LineNum(), Col: b.nodeCol(seg)}
		switch {
		case i == len(path)-1 && pos == file.Pos:
			b.file.References[pos] = file
		case i == len(path)-1:
			at := *file
			at.Name, at.Pos = name, pos
			b.file.References[pos] = &at
		case i == 0 && pkg != nil:
			b.file.References[pos] = &Symbol{Name: name, Kind: SymbolDirectory, Pos: pos, Node: n, ImportedPackage: pkg}
		default:
			b.file.References[pos] = &Symbol{Name: name, Kind: SymbolDirectory, Pos: pos, Node: n,
				Directory: &DirectoryBinding{Path: path[:i+1], Spelled: strings.Join(spelled[:i+1], ast.PathSeparator)}}
		}
	}
}

// ImportSpelledPath is n's file path as written: `db::posts`, `io`.
func ImportSpelledPath(n *ast.ImportStmt) string {
	segs := n.ModulePath
	if n.FileSegments > 0 && n.FileSegments <= len(segs) {
		segs = segs[:n.FileSegments]
	}
	parts := make([]string, len(segs))
	for i, seg := range segs {
		parts[i] = ast.ImportNodeName(seg)
	}
	return strings.Join(parts, ast.PathSeparator)
}

// importParent is what to import so that a path at a use reaches what n
// imports: `db` for `db::posts`, `std::http` for `std::http::testing`, the
// package's name for a file at its root, "" when there is none to name.
func (b *builder) importParent(n *ast.ImportStmt) string {
	spelled := strings.Split(ImportSpelledPath(n), ast.PathSeparator)
	if len(spelled) > 1 {
		return strings.Join(spelled[:len(spelled)-1], ast.PathSeparator)
	}
	if t := b.importDest(spelled); t.named && t.pkg != b.inPackage {
		return spelled[0]
	}
	return b.packageIndex.selfName(b.inPackage, b.currentPackageName)
}

// bindShortName binds sym, a path-only import's file or directory, under
// its name in scope, and reports whether it took the name:
//
//   - another import binds the name to another file or directory: an
//     error at this import, and the first keeps the name;
//   - a declaration of the file holds the name: an error at this import,
//     and the declaration keeps it;
//   - otherwise sym takes the name.
func (b *builder) bindShortName(scope *Scope, sym *Symbol, n *ast.ImportStmt) bool {
	name := sym.Name
	if !IsSynthesizedLine(sym.Pos.Line) && scope == b.file.ModuleScope {
		b.file.ImportedPaths = append(b.file.ImportedPaths, ImportedPath{
			Spelled: ImportSpelledPath(n), Bound: name, Dir: sym.Kind == SymbolDirectory, Line: n.Line, stmt: n,
		})
	}
	prior := scope.LookupLocal(name)
	if prior == nil || IsSynthesizedLine(sym.Pos.Line) {
		scope.Define(sym)
		return true
	}
	if (prior.Kind == SymbolModule || prior.Kind == SymbolDirectory) && symbolCameFromImport(prior) && !IsSynthesizedLine(prior.Pos.Line) {
		if sameImportBinding(prior, sym) {
			// The same file imported twice is the unused-import check's
			// to report, and a file that did not resolve is already an
			// error at its path.
			scope.Define(sym)
			return true
		}
		b.file.TypeErrors = append(b.file.TypeErrors, b.twoImportsOneName(prior, sym, n))
		b.file.markUnbound(n)
		return false
	}
	if prior.Kind == SymbolModule || symbolCameFromImport(prior) ||
		prior.Kind == SymbolInterfaceMethod || isLocalVariant(prior) ||
		prior.Pos.Line <= 0 || IsSynthesizedLine(prior.Pos.Line) {
		scope.Define(sym)
		return true
	}
	b.file.TypeErrors = append(b.file.TypeErrors, b.importNameTaken(n, sym, kindLabel(prior), prior.Pos.Line))
	b.file.markUnbound(n)
	return false
}

// markUnbound notes n, a path-only import that binds nothing, since
// another import or a declaration holds its name: its error says so, and
// it is not also unused.
func (fa *FileAnalysis) markUnbound(n *ast.ImportStmt) {
	if fa.unboundImports == nil {
		fa.unboundImports = map[*ast.ImportStmt]bool{}
	}
	fa.unboundImports[n] = true
}

// sameImportBinding reports whether two path-only imports' bindings name
// one file or one directory, or one of them resolved to nothing.
func sameImportBinding(a, b *Symbol) bool {
	if a.Kind != b.Kind {
		return false
	}
	if a.Kind == SymbolDirectory {
		return a.Directory != nil && b.Directory != nil && a.Directory.Spelled == b.Directory.Spelled
	}
	return a.ModuleScope == b.ModuleScope || a.ModuleScope == nil || b.ModuleScope == nil
}

// twoImportsOneName is the error at n, the second of two imports that
// bind one name: `'notifications' is already imported on line 1 from
// db::notifications`. Its hint imports what is above the files and writes
// their paths. A top-level std module keeps its short name, since only
// `std` is above it, and so does a file with nothing above it to name; an
// alias is the hint only when both keep theirs.
func (b *builder) twoImportsOneName(prior, sym *Symbol, n *ast.ImportStmt) TypeError {
	first, _ := prior.Node.(*ast.ImportStmt)
	firstPath, firstParent := "", ""
	if first != nil {
		firstPath, firstParent = ImportSpelledPath(first), b.importParent(first)
	}
	path, parent := ImportSpelledPath(n), b.importParent(n)
	e := TypeError{
		Line:    sym.Pos.Line,
		Col:     sym.Pos.Col,
		EndLine: sym.Pos.Line,
		EndCol:  sym.Pos.Col + len(sym.Name),
		Message: fmt.Sprintf("'%s' is already imported on line %d from %s; two imports cannot bind one name", sym.Name, prior.Pos.Line, firstPath),
	}
	keeps := func(parent string) bool { return parent == "" || parent == "std" }
	below := func(parent, path string) string {
		return lastPathSegment(parent) + ast.PathSeparator + lastPathSegment(path)
	}
	switch {
	case first != nil && !keeps(firstParent) && !keeps(parent) && firstParent == parent:
		return e.WithHint(fmt.Sprintf("import `%s` and write `%s` and `%s`", parent, below(parent, firstPath), below(parent, path)))
	case first != nil && !keeps(firstParent) && !keeps(parent):
		return e.WithHint(fmt.Sprintf("import `%s` and `%s` and write `%s` and `%s`", firstParent, parent, below(firstParent, firstPath), below(parent, path)))
	case !keeps(parent):
		return e.WithHint(fmt.Sprintf("import `%s` in place of `%s` and write `%s`", parent, path, below(parent, path)))
	case first != nil && !keeps(firstParent):
		return e.WithHint(fmt.Sprintf("import `%s` in place of `%s` and write `%s`", firstParent, firstPath, below(firstParent, firstPath)))
	}
	return e.WithHint(fmt.Sprintf("import one under another name, as in `import %s as other_%s`", path, sym.Name))
}

// importNameTaken is the error at n, a path-only import whose name a
// declaration of the file, a what declared on line, holds.
func (b *builder) importNameTaken(n *ast.ImportStmt, sym *Symbol, what string, line int) TypeError {
	where := ""
	if line > 0 && !IsSynthesizedLine(line) {
		where = fmt.Sprintf(" on line %d", line)
	}
	path := ImportSpelledPath(n)
	e := TypeError{
		Line:    sym.Pos.Line,
		Col:     sym.Pos.Col,
		EndLine: sym.Pos.Line,
		EndCol:  sym.Pos.Col + len(sym.Name),
		Message: fmt.Sprintf("'%s' is already defined in this scope as a %s%s, so `import %s` cannot bind it", sym.Name, what, where, path),
	}
	if parent := b.importParent(n); parent != "" && n.ModuleAlias == nil {
		return e.WithHint(fmt.Sprintf("import `%s` in place of `%s` and write `%s::%s`", parent, path, lastPathSegment(parent), sym.Name))
	}
	return e.WithHint("import it under another name with `as`")
}

// lastPathSegment is the last `::` segment of a spelled path.
func lastPathSegment(spelled string) string {
	if i := strings.LastIndex(spelled, ast.PathSeparator); i >= 0 {
		return spelled[i+len(ast.PathSeparator):]
	}
	return spelled
}

// directoryOf answers what path, an import's path that resolved to no file,
// names when it names a directory, or nil: a directory of the package, the
// standard library's root (`std`), a dependency's root (its name, when it
// has no file of that name), or the importing package's root (its name).
func (b *builder) directoryOf(path []string, miss *importMiss) *DirectoryError {
	if miss == nil {
		return nil
	}
	if miss.dir != nil {
		if miss.dir.Package {
			return nil
		}
		return miss.dir
	}
	if miss.std && len(miss.path) == 0 {
		return b.stdDirectory(nil)
	}
	root := ""
	switch {
	case len(miss.path) == 0 && miss.dep != "":
		root = miss.root
	case len(path) == 1 && path[0] != "" && path[0] == b.packageIndex.selfName(b.inPackage, b.currentPackageName):
		root = b.projectRoot
	default:
		return nil
	}
	return b.listDirectory(root, nil)
}

// listDirectory is what the directory path below root holds: the
// loader's answer for the files it holds in memory, else the disk's. Nil
// when path names no directory.
func (b *builder) listDirectory(root string, path []string) *DirectoryError {
	if b.loader != nil {
		noteDirectoryListing()
		if _, err := b.loader(root, path); err != nil {
			var dir *DirectoryError
			if errors.As(err, &dir) {
				return dir
			}
		}
	}
	return DiskDirectory(root, path)
}

// stdDirectory is what is below the std path module (none for std's root)
// as a directory: the modules a program may import (publicStdModules)
// nested below it, each spelled from there with `::` (`storage::testing`
// below the root, `testing` below `storage`).
func (b *builder) stdDirectory(module []string) *DirectoryError {
	return stdDirectoryOf(b.publicStdModules(), module)
}

// stdDirectoryOf is stdDirectory over modules, the std modules a program
// may import.
func stdDirectoryOf(modules []string, module []string) *DirectoryError {
	noteDirectoryListing()
	prefix := ""
	if len(module) > 0 {
		prefix = strings.Join(module, ast.PathSeparator) + ast.PathSeparator
	}
	out := &DirectoryError{}
	for _, name := range modules {
		if rest, ok := strings.CutPrefix(name, prefix); ok {
			out.Files = append(out.Files, rest)
		}
	}
	return out
}

// belowFile is what is below path, an import's path that names a file
// (belowFileAt with the builder's package, loader and std).
func (b *builder) belowFile(path []string) *DirectoryError {
	return belowFileAt(b.packageIndex, b.inPackage, b.currentPackageName, b.projectRoot,
		b.stdlibSiblingPath(path), b.publicStdModules, b.listDirectory)
}

// BelowFile is what is below path, an import's path that names a file,
// in the program rooted at projectRoot, read from the disk: what the
// language server offers after `name::` (belowFileAt). stdNames are std's
// module names (`io`, `jobs/testing`).
func BelowFile(projectRoot string, path []string, stdNames []string) *DirectoryError {
	current := ""
	if m, err := LoadManifest(projectRoot); err == nil {
		current = m.Name
	}
	index, _ := BuildPackageIndex(projectRoot)
	return belowFileAt(index, "", current, projectRoot, path, func() []string { return publicStdModulesOf(stdNames) }, DiskDirectory)
}

// belowFileAt is what is below path, an import's path that names a file,
// in package in of the index: the directory where `import path::name`
// looks for name.nomi, or the std modules nested in a std module. Empty
// when there is nothing. list answers a directory, the loader's or the
// disk's; the directory beside a file of its name is the disk's, since a
// loader answers that path with the file.
func belowFileAt(ix PackageIndex, in, self, projectRoot string, path []string, stdModules func() []string, list func(root string, dir []string) *DirectoryError) *DirectoryError {
	if path[0] == "std" {
		return stdDirectoryOf(stdModules(), path[1:])
	}
	t := ix.target(in, self, projectRoot, append(slices.Clone(path), "_"))
	dir := t.rest[:len(t.rest)-1]
	var listing *DirectoryError
	if slices.Equal(dir, ix.target(in, self, projectRoot, path).rest) {
		listing = DiskDirectory(t.root, dir)
	} else {
		// A package's root, below its file of the package's name.
		listing = list(t.root, dir)
	}
	if listing == nil {
		return &DirectoryError{}
	}
	return listing
}

// publicStdModules is the std modules a program may import, sorted, each
// spelled from std's root with `::` (`io`, `storage::testing`): every
// module IsPublicStdModule answers for. A module of std's plumbing
// (`fs::host`) declares nothing public.
func (b *builder) publicStdModules() []string {
	return publicStdModulesOf(b.stdlibModuleNames())
}

// publicStdModulesOf is publicStdModules of names, std's module names.
func publicStdModulesOf(names []string) []string {
	var out []string
	for _, name := range names {
		if IsPublicStdModule(name) {
			out = append(out, strings.ReplaceAll(name, "/", ast.PathSeparator))
		}
	}
	return out
}

// defineDirectoryImport binds n, a path-only import whose path names the
// directory dir, under bindName, and the files its PathUses reach.
func (b *builder) defineDirectoryImport(n *ast.ImportStmt, scope *Scope, nested bool, path []string, dir *DirectoryError, bindName string, pos Pos) {
	sym := &Symbol{
		Name:      bindName,
		Kind:      SymbolDirectory,
		Pos:       pos,
		Node:      n,
		Directory: pathBinding(n, path, dir),
	}
	b.recordImportPath(n, path, sym)
	b.bindShortName(scope, sym, n)
	b.define(sym.Pos, sym)
	b.reachBelow(sym, n, scope, nested)
}

// pathBinding is the DirectoryBinding of n, an import whose path is path,
// with listing what is below the name it binds.
func pathBinding(n *ast.ImportStmt, path []string, listing *DirectoryError) *DirectoryBinding {
	return &DirectoryBinding{
		Path:      path,
		Spelled:   ImportSpelledPath(n),
		Listing:   listing,
		Reached:   map[string]*Symbol{},
		unreached: map[string]TypeError{},
	}
}

// reachBelow resolves each path n's scope writes below sym's name (its
// PathUses), sym being what n binds, a directory or a file.
func (b *builder) reachBelow(sym *Symbol, n *ast.ImportStmt, scope *Scope, nested bool) {
	for _, use := range n.PathUses {
		b.reachPath(sym, use, scope, nested)
	}
}

// reachPath resolves use, a path written below bound's name, to the file
// it names, and binds that file under the use's spelling. A use that names
// no file records the error each of its sites reports.
func (b *builder) reachPath(bound *Symbol, use string, scope *Scope, nested bool) {
	d := bound.Directory
	segs := strings.Split(use, ast.PathSeparator)
	full := append(slices.Clone(d.Path), segs...)
	spelled := bound.Name + ast.PathSeparator + use
	if msg := b.reachAccessError(full, spelled); msg != "" {
		d.unreached[use] = TypeError{Message: msg}
		return
	}
	var modScope *Scope
	var miss *importMiss
	if std := b.resolveStdlibImport(full); std != nil {
		modScope = std
	} else {
		modScope, _, miss = b.resolveImportOrMiss(full)
	}
	if modScope == nil && miss != nil {
		d.unreached[use] = b.reachError(bound, segs, miss)
		return
	}
	fileSym := &Symbol{Name: spelled, Kind: SymbolModule, Pos: bound.Pos, Node: bound.Node, ModuleScope: modScope}
	d.Reached[use] = fileSym
	scope.Define(fileSym)
	if nested || modScope == nil {
		return
	}
	if b.modules == nil {
		b.modules = make(map[string]*Scope)
	}
	if b.moduleSyms == nil {
		b.moduleSyms = make(map[string]*Symbol)
	}
	b.modules[spelled] = modScope
	b.moduleSyms[spelled] = fileSym
}

// reachAccessError is the message for a path at a use that reaches a file
// the file may not import: a file in another package's directory. "" when
// it may.
func (b *builder) reachAccessError(full []string, spelled string) string {
	if full[0] == "std" {
		return ""
	}
	// A directory holding a nomi.toml is another package's root.
	t := b.importDest(full)
	root, rel := t.root, t.rest
	if root == "" {
		return ""
	}
	for end := 1; end < len(rel); end++ {
		if isPackageRoot(filepath.Join(append([]string{root}, rel[:end]...)...)) {
			return fmt.Sprintf("`%s` is in another package's directory: %s/ holds a nomi.toml", spelled, strings.Join(rel[:end], "/"))
		}
	}
	return ""
}

// reachError is the error for segs, a path below bound's name whose file
// did not resolve: a directory, another package's directory, or no file,
// with what is below the name or the directory the path names.
func (b *builder) reachError(bound *Symbol, segs []string, miss *importMiss) TypeError {
	spell := func(parts ...string) string {
		return strings.Join(append([]string{bound.Name}, parts...), ast.PathSeparator)
	}
	written := spell(segs...)
	if miss.dir != nil && miss.dir.Package {
		return TypeError{Message: fmt.Sprintf("`%s` is another package's directory: it holds a nomi.toml", written)}.
			WithHint("a package is reached by its own name: add it with `nomi add` and import it by that name")
	}
	if miss.dir != nil {
		e := TypeError{Message: fmt.Sprintf("`%s` is a directory, not a file", written)}
		if len(miss.dir.Files) > 0 {
			return e.WithHint(fmt.Sprintf("name a file in it, as in `%s.name`", spell(append(slices.Clone(segs), miss.dir.Files[0])...)))
		}
		return e.WithHint("a path at a use names a .nomi file")
	}
	parent := segs[:len(segs)-1]
	leaf := segs[len(segs)-1]
	listing := bound.Directory.Listing
	if bound.Kind != SymbolDirectory {
		listing = b.belowFile(bound.Directory.Path)
	}
	if len(parent) > 0 {
		listing = nil
		if !miss.std {
			listing = b.listDirectory(miss.root, miss.path[:len(miss.path)-1])
		}
	}
	where := bound.Directory.Spelled
	if len(parent) > 0 {
		where += ast.PathSeparator + strings.Join(parent, ast.PathSeparator)
	}
	if listing == nil {
		return TypeError{Message: fmt.Sprintf("`%s` names no file: there is no directory %s", written, strings.ReplaceAll(where, ast.PathSeparator, "/")+"/")}
	}
	// Below a file, the files are below the file's name, not in it.
	belowFile := bound.Kind != SymbolDirectory && len(parent) == 0
	below := ""
	if belowFile {
		below = " below it"
	}
	e := TypeError{Message: fmt.Sprintf("`%s` names no file: %s has no %s.nomi%s", written, where, leaf, below)}
	if best := suggest.Closest(leaf, append(slices.Clone(listing.Files), listing.Dirs...)); best != "" {
		return e.WithHint(fmt.Sprintf("did you mean `%s`?", spell(append(slices.Clone(parent), best)...)))
	}
	var held []string
	for _, f := range listing.Files {
		if !strings.HasSuffix(f, "_test") {
			held = append(held, "`"+spell(append(slices.Clone(parent), f)...)+"`")
		}
	}
	for _, sub := range listing.Dirs {
		held = append(held, "the directory `"+spell(append(slices.Clone(parent), sub)...)+"`")
	}
	if len(held) > 6 {
		held = append(held[:6], "more")
	}
	switch {
	case belowFile && len(held) == 0:
		return e.WithHint(fmt.Sprintf("no file is below %s", where))
	case belowFile:
		return e.WithHint(fmt.Sprintf("%s has %s below it", where, joinList(held)))
	case len(held) == 0:
		return e.WithHint(fmt.Sprintf("%s holds no .nomi file", where))
	}
	return e.WithHint(fmt.Sprintf("%s holds %s", where, joinList(held)))
}

// joinList joins items as `a`, `b` and `c`.
func joinList(items []string) string {
	if len(items) == 1 {
		return items[0]
	}
	return strings.Join(items[:len(items)-1], ", ") + " and " + items[len(items)-1]
}

// walkFilePath resolves a path written as a member access's qualifier.
func (b *builder) walkFilePath(fp *ast.FilePath, scope *Scope, member string) {
	b.walkPath(fp.Segments, scope, member)
}

// walkPath resolves segs, a path written at a use (`admin::users`), to the
// file it reaches, recording a reference at each segment, and reports a
// path that reaches none. member is the name written after it, for the
// hints. Nil when the path reaches no file.
func (b *builder) walkPath(segs []ast.PathSegment, scope *Scope, member string) *Symbol {
	if len(segs) < 2 || IsSynthesizedLine(segs[0].Line) {
		return nil
	}
	at := Pos{Line: segs[0].Line, Col: segs[0].Col}
	if b.pathsWalked == nil {
		b.pathsWalked = map[Pos]bool{}
	}
	reported := b.pathsWalked[at]
	b.pathsWalked[at] = true
	spelled := ast.PathSpelling(segs)
	last := segs[len(segs)-1]
	report := func(e TypeError) {
		if reported {
			return
		}
		e.Line, e.Col = at.Line, at.Col
		e.EndLine, e.EndCol = last.Line, last.Col+len(last.Name)
		b.file.TypeErrors = append(b.file.TypeErrors, e)
		if b.file.pathErrors == nil {
			b.file.pathErrors = map[Pos]bool{}
		}
		b.file.pathErrors[at] = true
	}
	head := scope.Lookup(segs[0].Name)
	if head != nil && head.Directory != nil {
		// The head's record, which recordPathRefs replaces when the path
		// reaches a file, carries no members: the path names a file below
		// the head, never an imported file's own.
		headRef := *head
		headRef.Span = len(segs[0].Name)
		headRef.ModuleScope = nil
		b.file.References[at] = &headRef
		use := ast.PathSpelling(segs[1:])
		if file := head.Directory.Reached[use]; file != nil {
			b.recordPathRefs(segs, file)
			return file
		}
		if e, ok := head.Directory.unreached[use]; ok {
			report(e)
			return nil
		}
		report(TypeError{Message: fmt.Sprintf("`%s` is not reached through `import %s`", spelled, head.Directory.Spelled)})
		return nil
	}
	if head != nil && head.Kind == SymbolModule && head.ModuleScope == nil && symbolCameFromImport(head) {
		// The import of the name resolved to nothing, which is the error
		// at its path.
		if b.file.pathErrors == nil {
			b.file.pathErrors = map[Pos]bool{}
		}
		b.file.pathErrors[at] = true
		return nil
	}
	report(b.pathNotReachable(segs, head, member))
	return nil
}

// pathNotReachable is the error for segs, a path at a use whose first
// segment is no import's name here: head is what the name means instead,
// or nil.
func (b *builder) pathNotReachable(segs []ast.PathSegment, head *Symbol, member string) TypeError {
	spelled := ast.PathSpelling(segs)
	if member == "" {
		member = "name"
	}
	// A file import of this very path binds it under its short name.
	for _, imp := range b.file.ImportedPaths {
		if imp.Dir || imp.Spelled != spelled {
			continue
		}
		e := TypeError{Message: fmt.Sprintf("`%s` is not a name in this file: `import %s` binds the file as `%s`", spelled, imp.Spelled, imp.Bound)}
		if !b.file.unboundImports[imp.stmt] {
			e = e.withPathFix(segs, imp.Bound)
		}
		if dir := strings.Join(pathNames(segs[:len(segs)-1]), ast.PathSeparator); dir != "" {
			return e.WithHint(fmt.Sprintf("write `%s.%s`, or import its directory (`import %s`) and keep `%s.%s`", imp.Bound, member, dir, spelled, member))
		}
		return e.WithHint(fmt.Sprintf("write `%s.%s`", imp.Bound, member))
	}
	// An import above the path binds it under the import's own name.
	for _, imp := range b.file.ImportedPaths {
		if !strings.HasPrefix(spelled, imp.Spelled+ast.PathSeparator) {
			continue
		}
		rest := strings.TrimPrefix(spelled, imp.Spelled+ast.PathSeparator)
		e := TypeError{Message: fmt.Sprintf("`%s` is not a name in this file: `import %s` binds the %s as `%s`", spelled, imp.Spelled, imp.what(), imp.Bound)}
		if !b.file.unboundImports[imp.stmt] {
			e = e.withPathFix(segs, imp.Bound+ast.PathSeparator+rest)
		}
		return e.WithHint(fmt.Sprintf("write `%s::%s.%s`", imp.Bound, rest, member))
	}
	file := segs[len(segs)-1].Name
	// A local or a declaration shadows an import's name.
	if head != nil {
		for _, imp := range b.file.ImportedPaths {
			if imp.Bound == segs[0].Name {
				what := "the " + kindLabel(head)
				if head.Pos.Line > 0 && !IsSynthesizedLine(head.Pos.Line) {
					what += fmt.Sprintf(" on line %d", head.Pos.Line)
				}
				return TypeError{Message: fmt.Sprintf("`%s` here is %s, not the %s %s", segs[0].Name, what, imp.what(), imp.Spelled)}.
					WithHint(fmt.Sprintf("rename the %s, or import the %s under another name with `as`", kindLabel(head), imp.what()))
			}
		}
	}
	e := TypeError{Message: fmt.Sprintf("`%s` is not imported", spelled)}
	if len(segs) == 2 {
		return e.WithHint(fmt.Sprintf("import the file (`import %s`) and write `%s.%s`, or import its directory (`import %s`) and keep `%s.%s`",
			spelled, file, member, segs[0].Name, spelled, member))
	}
	parent := strings.Join(pathNames(segs[:len(segs)-1]), ast.PathSeparator)
	dirName := segs[len(segs)-2].Name
	return e.WithHint(fmt.Sprintf("import the file (`import %s`) and write `%s.%s`, or a directory above it (`import %s`) and write `%s::%s.%s`",
		spelled, file, member, parent, dirName, file, member))
}

// PathAtUseCode tags the error for a path at a use that a file or a
// directory import binds under another name, whose Fix writes that name:
// `db::posts.find` after `import db::posts` is `posts.find`. An editor's
// `source.fixAll` applies every one.
const PathAtUseCode = "path-at-use"

// withPathFix is e with the code and the fix that replace segs, a path at a
// use, with text.
func (e TypeError) withPathFix(segs []ast.PathSegment, text string) TypeError {
	last := segs[len(segs)-1]
	e.Code = PathAtUseCode
	e.Fix = &parser.Fix{
		Title: fmt.Sprintf("Write `%s`", text),
		Edits: []parser.Edit{{
			Start: parser.Pos{Line: segs[0].Line, Col: segs[0].Col},
			End:   parser.Pos{Line: last.Line, Col: last.Col + len(last.Name)},
			Text:  text,
		}},
	}
	return e
}

// pathNames are segs' names.
func pathNames(segs []ast.PathSegment) []string {
	out := make([]string, len(segs))
	for i, seg := range segs {
		out[i] = seg.Name
	}
	return out
}

// recordPathRefs records file, the file a path at a use reaches, at the
// path's first and last segments, and each segment between as the
// directory it names, for hover, go-to-definition and highlighting. The
// first segment holds the file, as a short name's position does, since
// passes after the builder read a qualifier's reference there; the
// directory import counts it as a use of itself (findUnusedImports). Each
// record spans its own segment.
func (b *builder) recordPathRefs(segs []ast.PathSegment, file *Symbol) {
	last := len(segs) - 1
	for i, seg := range segs {
		pos := Pos{Line: seg.Line, Col: seg.Col}
		if i == 0 || i == last {
			site := *file
			site.Span = len(seg.Name)
			b.file.References[pos] = &site
			continue
		}
		b.file.References[pos] = &Symbol{Name: seg.Name, Kind: SymbolDirectory, Pos: pos, Node: file.Node}
	}
}

// shadowedFileHint is the hint for a member access on name, which resolves
// to sym, a value or a declaration, when the file imports a file of that
// short name. "" when it imports none.
func (fa *FileAnalysis) shadowedFileHint(name, member string, sym *Symbol) string {
	if fa == nil {
		return ""
	}
	for _, imp := range fa.ImportedPaths {
		if imp.Dir || imp.Bound != name {
			continue
		}
		what := "a value"
		if sym != nil {
			what = "the " + kindLabel(sym)
			if sym.Pos.Line > 0 && !IsSynthesizedLine(sym.Pos.Line) {
				what += fmt.Sprintf(" on line %d", sym.Pos.Line)
			}
		}
		hint := fmt.Sprintf("`%s` here is %s, not the file %s; ", name, what, imp.Spelled)
		if i := strings.LastIndex(imp.Spelled, ast.PathSeparator); i >= 0 {
			parent := imp.Spelled[:i]
			return hint + fmt.Sprintf("import `%s` in place of `%s` and write `%s::%s.%s`",
				parent, imp.Spelled, lastPathSegment(parent), lastPathSegment(imp.Spelled), member)
		}
		return hint + "import the file under another name with `as`"
	}
	return ""
}
