package completion

import (
	"os"
	"path/filepath"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/fileuri"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// projectRoot is the root the document's imports resolve from.
func (r *completionRequest) projectRoot() string {
	return r.env.Docs.FindProjectRoot(fileuri.ClientPath(r.doc.URI))
}

// importPathCandidates offers the next segment of an import path: `std`,
// the packages the package's nomi.toml names under [dependencies] by the
// names its files import them by, and the project's top-level files and
// directories first, then the standard library's public files
// (analysis.IsPublicStdModule) after `std/`, or the files and directories
// of a project directory.
func (r *completionRequest) importPathCandidates() []candidate {
	stmt, seg := r.ctx.importStmt, r.ctx.importSeg
	var segs []string
	for i := 0; i < seg && i < len(stmt.ModulePath); i++ {
		segs = append(segs, ast.ImportNodeName(stmt.ModulePath[i]))
	}
	var out []candidate
	if seg == 0 {
		out = append(out, candidate{label: "std", kind: KindModule, detail: "the standard library", locality: 2})
		if m, err := analysis.LoadManifest(r.projectRoot()); err == nil && m != nil {
			for _, dep := range m.Dependencies {
				out = append(out, candidate{label: dep.Name, kind: KindModule, detail: "package " + dep.Name + " (nomi.toml)", locality: 2})
			}
		}
	}
	if len(segs) == 1 && segs[0] == "std" {
		if r.env.Std == nil {
			return nil
		}
		for name := range r.env.Std.Modules {
			if !analysis.IsPublicStdModule(name) {
				continue
			}
			out = append(out, candidate{label: name, kind: KindModule, detail: "std::" + name, locality: 2})
		}
		return out
	}
	if len(segs) > 0 && segs[0] == "std" {
		return out
	}
	self := fileuri.ClientPath(r.doc.URI)
	dir := filepath.Join(append([]string{r.projectRoot()}, segs...)...)
	entries, _ := os.ReadDir(dir)
	for _, e := range entries {
		name := e.Name()
		if strings.HasPrefix(name, ".") {
			continue
		}
		path := strings.Join(append(append([]string(nil), segs...), strings.TrimSuffix(name, ".nomi")), "/")
		switch {
		case e.IsDir():
			out = append(out, candidate{label: name, kind: KindFolder, detail: path + "/", locality: 1})
		case strings.HasSuffix(name, ".nomi") && filepath.Join(dir, name) != self:
			out = append(out, candidate{label: strings.TrimSuffix(name, ".nomi"), kind: KindFile, detail: path, locality: 1})
		}
	}
	return out
}

// importNameCandidates offers the public names of the imported file that
// its selector list does not name yet, and `self` when it is not there.
func (r *completionRequest) importNameCandidates() []candidate {
	stmt := r.ctx.importStmt
	var segs []string
	for _, n := range stmt.ModulePath {
		segs = append(segs, ast.ImportNodeName(n))
	}
	listed := map[string]bool{}
	for _, n := range stmt.Names {
		if name := ast.ImportNodeName(n); !strings.Contains(name, completionSentinel) {
			listed[name] = true
		}
	}
	var out []candidate
	if !stmt.IncludeParent {
		out = append(out, candidate{label: "self", kind: KindKeyword, detail: "the file itself", locality: 2})
	}
	for _, c := range r.filePublicNames(segs) {
		if !listed[c.label] {
			out = append(out, c)
		}
	}
	return out
}

// filePublicNames lists the public top-level names of the file a module path
// names: from the standard library's analyzed scopes, from a project file's
// analyzed snapshot when the manager tracks it, and otherwise from a parse
// of the file.
func (r *completionRequest) filePublicNames(segs []string) []candidate {
	if len(segs) == 0 {
		return nil
	}
	if segs[0] == "std" {
		if len(segs) == 2 && r.env.Std != nil {
			return r.scopeMemberCandidates(r.env.Std.Modules[segs[1]], func(*analysis.Symbol) bool { return true })
		}
		return nil
	}
	return r.filePublicNamesAt(filepath.Join(append([]string{r.projectRoot()}, segs...)...) + ".nomi")
}

// filePublicNamesAt is filePublicNames of the project file at path.
func (r *completionRequest) filePublicNamesAt(path string) []candidate {
	if snap := r.env.Docs.Snapshot(fileuri.FromPath(path)); snap != nil && snap.Analysis != nil {
		return r.scopeMemberCandidates(snap.Analysis.ModuleScope, func(*analysis.Symbol) bool { return true })
	}
	data, err := os.ReadFile(path)
	if err != nil {
		return nil
	}
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(string(data)))
	var out []candidate
	for _, d := range seenDecls(nodes, func(vis ast.Visibility) bool { return r.seesProjectDecl(vis, path) }) {
		out = append(out, candidate{label: d.name, kind: d.kind, locality: 2})
	}
	return out
}

type publicDecl struct {
	name string
	kind Kind
}

// seenDecls lists a file's top-level declarations by name, those whose
// level sees accepts.
func seenDecls(nodes []ast.Node, sees func(ast.Visibility) bool) []publicDecl {
	var out []publicDecl
	add := func(vis ast.Visibility, name string, kind Kind) {
		if sees(vis) && name != "" {
			out = append(out, publicDecl{name, kind})
		}
	}
	for _, n := range nodes {
		switch d := n.(type) {
		case *ast.FuncDef:
			add(d.Visibility, d.Name, KindFunction)
		case *ast.ExternFunc:
			add(d.Visibility, d.Name, KindFunction)
		case *ast.StructDef:
			add(d.Visibility, d.Name, KindStruct)
		case *ast.EnumDef:
			add(d.Visibility, d.Name, KindEnum)
		case *ast.TypeDef:
			add(d.Visibility, d.Name, KindClass)
		case *ast.ExternType:
			add(d.Visibility, d.Name, KindClass)
		case *ast.TypeAlias:
			add(d.Visibility, d.Name, KindClass)
		case *ast.InterfaceDef:
			add(d.Visibility, d.Name, KindInterface)
		case *ast.OnceBinding:
			add(d.Visibility, d.Name, KindConstant)
		}
	}
	sort.Slice(out, func(i, j int) bool { return out[i].name < out[j].name })
	return out
}

// pathSegmentCandidates offers the next segment of a path at a use: the
// files and the directories under the directory the path's first segment,
// a directory import's name, binds, below the segments written after it
// (`admin::` offers views/admin's files, `admin::reports::` those of
// views/admin/reports).
func (r *completionRequest) pathSegmentCandidates() []candidate {
	segs := r.ctx.pathSegs
	head := r.scope.Lookup(segs[0])
	if head == nil || head.Kind != analysis.SymbolDirectory || head.Directory == nil {
		return nil
	}
	listing := head.Directory.Listing
	if len(segs) > 1 {
		listing = nil
		if dir := head.Directory.Listing; dir != nil && dir.Dir != "" {
			listing = analysis.DiskDirectory(dir.Dir, segs[1:])
		}
	}
	if listing == nil {
		return nil
	}
	spelled := strings.Join(segs, ast.PathSeparator) + ast.PathSeparator
	self := fileuri.ClientPath(r.doc.URI)
	var out []candidate
	for _, f := range listing.Files {
		if listing.Dir != "" && filepath.Join(listing.Dir, f+".nomi") == self {
			continue
		}
		out = append(out, candidate{label: f, kind: KindFile, detail: spelled + f, locality: 1})
	}
	for _, d := range listing.Dirs {
		out = append(out, candidate{label: d, kind: KindFolder, detail: spelled + d + ast.PathSeparator, locality: 1})
	}
	return out
}

// reachedFileMembers lists the public names of the file a path at a use
// names below a directory import's name, when the analysis has not reached
// it yet: the path was typed after the document was last analyzed.
func (r *completionRequest) reachedFileMembers(fp *ast.FilePath) []candidate {
	if len(fp.Segments) < 2 {
		return nil
	}
	head := r.scope.Lookup(fp.Segments[0].Name)
	if head == nil || head.Kind != analysis.SymbolDirectory || head.Directory == nil {
		return nil
	}
	var rest []string
	for _, seg := range fp.Segments[1:] {
		rest = append(rest, seg.Name)
	}
	d := head.Directory
	if len(d.Path) == 1 && d.Path[0] == "std" {
		return r.filePublicNames(append([]string{"std"}, rest...))
	}
	if d.Listing == nil || d.Listing.Dir == "" {
		return nil
	}
	return r.filePublicNamesAt(filepath.Join(append([]string{d.Listing.Dir}, rest...)...) + ".nomi")
}
