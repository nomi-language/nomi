package tourpackages

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"path"
	"sort"
	"strconv"
	"strings"
	"sync"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/pkgcache"
	"github.com/nomi-language/nomi/internal/virtualproject"
	"github.com/nomi-language/nomi/lib"
)

// Package is one package the tour links for its blocks.
type Package struct {
	// Name is the package's name, its nomi.toml's, which a block imports
	// (`import sqlite`, `import sqlite::describe`).
	Name string
	// Dir is its directory in this repository, slash-separated, under
	// lib/, whose files the tour reads from lib.Files.
	Dir string
	// Requires is the names of the tour packages its nomi.toml names, which
	// Source attaches with it (sqlkit's generate tool imports sqlite).
	Requires []string
}

// Packages is every package the tour links.
var Packages = []Package{
	// sqlkit's generate tool imports postgres/describe beside
	// sqlite/describe. The driver is Nomi alone over std::net, which has no
	// sockets in the browser, so there every call answers that Postgres
	// cannot be reached.
	{Name: "postgres", Dir: "lib/sql/postgres"},
	{Name: "sqlite", Dir: "lib/sql/sqlite"},
	// migrate is sqlkit's migration runner. Its nomi.toml also names the
	// postgres driver, for its tools and tests.
	{Name: "migrate", Dir: "lib/sql/migrate", Requires: []string{"postgres", "sqlite"}},
	{Name: "sqlkit", Dir: "lib/sql/sqlkit", Requires: []string{"migrate", "postgres", "sqlite"}},
	// sqlitejobs is std::jobs' store in a SQLite database.
	{Name: "sqlitejobs", Dir: "lib/jobs/sqlite", Requires: []string{"sqlite"}},
	// play is the book's companion library for animations and small games,
	// over std::picture and std::canvas.
	{Name: "play", Dir: "lib/play"},
}

// PackagesDir is the directory of a block's project that holds the tour's
// packages, one directory each, named by the package: a block names one
// as `play = { dir = "tour_packages/play" }`.
const PackagesDir = "tour_packages"

// Entry is the [dependencies] line that names the tour package name in a
// block's root nomi.toml.
func Entry(name string) string {
	return name + " = { dir = \"" + PackagesDir + "/" + name + "\" }"
}

// Source is a tour block's source as the tour loads it.
//
// A block names a tour package as a project on disk names a package in a
// directory: an entry of its nomi.toml's [dependencies] whose dir is the
// package's directory under PackagesDir (Entry), from the root or from a
// directory of the block's own (`../tour_packages/play`). Source answers
// src with each package an entry names there, and each tour package those
// name, put at that directory: the package's files, its embedded ones as
// base64 sections. An entry whose dir is anywhere else names a package of
// the block's own, which Source leaves alone, and a block that names no
// tour package is src unchanged.
//
// A tour package a block's Nomi files import, with no entry of that name
// in any of its nomi.toml files, is an error that gives the entry to add.
func Source(src string) (string, error) {
	b, ok := readBlock(src)
	if !ok {
		return src, nil
	}
	needed := map[string]bool{}
	var need func(name string)
	need = func(name string) {
		if needed[name] {
			return
		}
		needed[name] = true
		for _, dep := range packageNamed(name).Requires {
			need(dep)
		}
	}
	named := map[string]bool{}
	for _, toml := range b.manifests() {
		mf, err := pkgcache.ParseManifest([]byte(b.files[toml]))
		if err != nil {
			// The loader reports the file's error at its line.
			continue
		}
		for _, r := range mf.Requires {
			named[r.Name] = true
			if m, ok := b.packageAt(toml, r.Dir); ok {
				need(m.Name)
			}
		}
	}
	var unnamed []Package
	for _, m := range Packages {
		if !named[m.Name] && b.importer(m.Name) != "" {
			unnamed = append(unnamed, m)
		}
	}
	if len(unnamed) > 0 {
		return src, b.unnamedError(unnamed)
	}
	if len(needed) == 0 {
		return src, nil
	}
	var out strings.Builder
	out.WriteString(src)
	if !strings.HasSuffix(src, "\n") {
		out.WriteString("\n")
	}
	for _, m := range Packages {
		if !needed[m.Name] {
			continue
		}
		text, err := sections[m.Name]()
		if err != nil {
			return src, err
		}
		out.WriteString(text)
	}
	return out.String(), nil
}

// sections is each tour package's `// FILE:` sections, by its name, as
// Source appends them, read from lib.Files once (packageSections).
var sections = func() map[string]func() (string, error) {
	out := map[string]func() (string, error){}
	for _, m := range Packages {
		out[m.Name] = sync.OnceValues(func() (string, error) {
			text, err := packageSections(m)
			if err != nil {
				return "", fmt.Errorf("the tour package %s: %w", m.Name, err)
			}
			return text, nil
		})
	}
	return out
}()

// packageSections is m's files as `// FILE:` sections under its directory
// in PackagesDir: its nomi.toml and Nomi files, its tests left out
// (packageSources), then the files its `embed` declarations name
// (packageEmbedded), each in base64 so a file that is not text reaches
// the block's project byte for byte.
func packageSections(m Package) (string, error) {
	// lib.Files holds each directory at its path from lib/.
	fsys, err := fs.Sub(lib.Files, strings.TrimPrefix(m.Dir, "lib/"))
	if err != nil {
		return "", err
	}
	sources, err := packageSources(fsys)
	if err != nil {
		return "", err
	}
	embedded, err := packageEmbedded(fsys, sources)
	if err != nil {
		return "", err
	}
	dir := PackagesDir + "/" + m.Name
	var out strings.Builder
	for _, name := range sources {
		text, err := fs.ReadFile(fsys, name)
		if err != nil {
			return "", err
		}
		if name == pkgcache.ManifestName {
			if text, err = placedManifest(m, text); err != nil {
				return "", err
			}
		}
		out.WriteString("\n// FILE: " + dir + "/" + name + "\n")
		out.Write(text)
		if len(text) > 0 && text[len(text)-1] != '\n' {
			out.WriteString("\n")
		}
	}
	for _, name := range embedded {
		data, err := fs.ReadFile(fsys, name)
		if err != nil {
			return "", err
		}
		out.WriteString("\n// FILE: " + dir + "/" + name + " (base64)\n" + virtualproject.Base64Body(data))
	}
	return out.String(), nil
}

// placedManifest is m's nomi.toml with each entry that names a tour package
// by its directory in this repository naming it by its directory beside m's
// under PackagesDir: lib/jobs/sqlite's `../../sql/sqlite` is `../sqlite`
// there.
func placedManifest(m Package, text []byte) ([]byte, error) {
	mf, err := pkgcache.ParseManifest(text)
	if err != nil {
		return nil, err
	}
	for _, r := range mf.Requires {
		for _, other := range Packages {
			if r.Dir != "" && path.Join(m.Dir, r.Dir) == other.Dir {
				text = bytes.ReplaceAll(text, []byte(strconv.Quote(r.Dir)), []byte(strconv.Quote("../"+other.Name)))
			}
		}
	}
	return text, nil
}

// packageSources is the paths, in fsys, of the files of the package at its
// root that a program importing it reads: its nomi.toml and its Nomi
// files, not its tests, nor any file under a directory that holds a
// nomi.toml of its own (another package), or whose name starts with `.`
// or is testdata. They are in path order.
func packageSources(fsys fs.FS) ([]string, error) {
	var out []string
	err := fs.WalkDir(fsys, ".", func(name string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			if name == "." {
				return nil
			}
			if strings.HasPrefix(d.Name(), ".") || d.Name() == "testdata" {
				return fs.SkipDir
			}
			if _, err := fs.Stat(fsys, path.Join(name, pkgcache.ManifestName)); err == nil {
				return fs.SkipDir
			}
			return nil
		}
		base := d.Name()
		if name == pkgcache.ManifestName || (strings.HasSuffix(base, ".nomi") && !strings.HasSuffix(base, "_test.nomi")) {
			out = append(out, name)
		}
		return nil
	})
	sort.Strings(out)
	return out, err
}

// packageEmbedded is the paths, in fsys, of the files the `embed`
// declarations of the package's Nomi files sources name, as the front end
// resolves them (analysis.EmbeddedPaths), each once, in path order.
func packageEmbedded(fsys fs.FS, sources []string) ([]string, error) {
	seen := map[string]bool{}
	var out []string
	for _, name := range sources {
		if !strings.HasSuffix(name, ".nomi") {
			continue
		}
		text, err := fs.ReadFile(fsys, name)
		if err != nil {
			return nil, err
		}
		nodes, err := parser.Parse(lexer.Lex(string(text)))
		if err != nil {
			return nil, fmt.Errorf("%s: %w", name, err)
		}
		for _, n := range nodes {
			d, ok := n.(*ast.EmbedDecl)
			if !ok {
				continue
			}
			paths, err := analysis.EmbeddedPaths(fsys, d)
			if err != nil {
				return nil, fmt.Errorf("%s: %w", name, err)
			}
			for _, p := range paths {
				if !seen[p] {
					seen[p] = true
					out = append(out, p)
				}
			}
		}
	}
	sort.Strings(out)
	return out, nil
}

// block is a tour block's files as Source reads them.
type block struct {
	// files is every section by its path from the block's root, a
	// single-file block's as its entry's file, main.nomi.
	files map[string]string
}

// readBlock is src's files, or false for a block whose sections do not
// split, which the loader reports.
func readBlock(src string) (block, bool) {
	project, err := virtualproject.FromMarkedSourceAsPackages(src)
	if err != nil {
		return block{}, false
	}
	if project.Files == nil {
		return block{files: map[string]string{project.EntryName + ".nomi": src}}, true
	}
	return block{files: project.Files}, true
}

// manifests is the paths of the block's nomi.toml files, in order.
func (b block) manifests() []string {
	var out []string
	for _, name := range sortedKeys(b.files) {
		if path.Base(name) == pkgcache.ManifestName {
			out = append(out, name)
		}
	}
	return out
}

// packageAt is the tour package at dir, a [dependencies] entry's directory
// in the nomi.toml at toml, when dir is that package's directory under
// PackagesDir and the block holds no file of its own there.
func (b block) packageAt(toml, dir string) (Package, bool) {
	if dir == "" {
		return Package{}, false
	}
	at := path.Join(path.Dir(toml), dir)
	for _, m := range Packages {
		if at != PackagesDir+"/"+m.Name {
			continue
		}
		for name := range b.files {
			if strings.HasPrefix(name, at+"/") {
				return Package{}, false
			}
		}
		return m, true
	}
	return Package{}, false
}

// importer is the position of the block's first import of the package
// named name, `main.nomi:1:8`, or "" when none of its Nomi files imports it.
func (b block) importer(name string) string {
	for _, file := range sortedKeys(b.files) {
		if !strings.HasSuffix(file, ".nomi") {
			continue
		}
		if line, col, ok := importOf(b.files[file], name); ok {
			return fmt.Sprintf("%s:%d:%d", file, line, col)
		}
	}
	return ""
}

// unnamedError is the error for a block that imports the tour packages
// unnamed and names none of them in a nomi.toml: where each is imported,
// and the lines that name them.
func (b block) unnamedError(unnamed []Package) error {
	var msg strings.Builder
	for _, m := range unnamed {
		fmt.Fprintf(&msg, "%s: no nomi.toml of this example names the package %s in its [dependencies]\n", b.importer(m.Name), m.Name)
	}
	at := b.importer(unnamed[0].Name)
	_, hasRoot := b.files["nomi.toml"]
	switch {
	case !hasRoot:
		fmt.Fprintf(&msg, "%s: help: add a nomi.toml that names it, a section `// FILE: nomi.toml` holding:\n[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[dependencies]\n", at)
	case analysis.ManifestTableLayout([]byte(b.files["nomi.toml"]), "dependencies").Header > 0:
		fmt.Fprintf(&msg, "%s: help: add to the [dependencies] of nomi.toml:\n", at)
	default:
		fmt.Fprintf(&msg, "%s: help: add to nomi.toml:\n[dependencies]\n", at)
	}
	for _, m := range unnamed {
		msg.WriteString(Entry(m.Name) + "\n")
	}
	return errors.New(strings.TrimSuffix(msg.String(), "\n"))
}

// Imported is the names of the tour packages src's Nomi files import.
func Imported(src string) []string {
	b, ok := readBlock(src)
	names := []string{}
	if !ok {
		return names
	}
	for _, m := range Packages {
		if b.importer(m.Name) != "" {
			names = append(names, m.Name)
		}
	}
	return names
}

// packageNamed is the package of Packages named name.
func packageNamed(name string) Package {
	for _, m := range Packages {
		if m.Name == name {
			return m
		}
	}
	panic("tourpackages: no tour package " + name)
}

// sortedKeys is files' paths, in order.
func sortedKeys(files map[string]string) []string {
	out := make([]string, 0, len(files))
	for name := range files {
		out = append(out, name)
	}
	sort.Strings(out)
	return out
}

// importOf is the position of the first import in the Nomi source text of
// a file of the package named name: an import whose path starts with that
// segment (`sqlite`, `sqlite::describe`, `sqlite.{memory}`). A file that
// does not parse is read as far as it does, so an example being edited
// keeps its packages.
func importOf(text, name string) (line, col int, ok bool) {
	if !strings.Contains(text, name) {
		return 0, 0, false
	}
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(text))
	var stmts []*ast.ImportStmt
	for _, n := range nodes {
		switch x := n.(type) {
		case *ast.ImportStmt:
			stmts = append(stmts, x)
		case *ast.ImportBlock:
			stmts = append(stmts, x.Entries...)
		}
	}
	for _, s := range stmts {
		if len(s.ModulePath) == 0 {
			continue
		}
		if id, isIdent := s.ModulePath[0].(*ast.Ident); isIdent && id.Name == name {
			return id.Line, id.Col, true
		}
	}
	return 0, 0, false
}
