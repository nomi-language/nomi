package tourpackages

//go:generate go run ./gen

import (
	"errors"
	"fmt"
	"path"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/pkgcache"
	"github.com/nomi-language/nomi/internal/virtualproject"
)

// Package is one package the tour links for its blocks.
type Package struct {
	// Name is the package's name, its nomi.toml's, which a block imports
	// (`import sqlite`, `import sqlite::describe`).
	Name string
	// Dir is its directory in this repository, slash-separated.
	Dir string
	// Requires is the names of the tour packages its nomi.toml names, which
	// Source attaches with it (sqlkit's generate tool imports sqlite).
	Requires []string
	// Files is the text of its nomi.toml and Nomi files, its tests left
	// out, by their path in Dir: packages_sources_gen.go's copy of the tree.
	Files map[string]string
	// Embedded is the files its `embed` declarations name, by their path
	// in Dir, each in base64 as its `// FILE: <path> (base64)` section
	// holds it, so a file that is not text reaches the block unchanged.
	Embedded map[string]string
}

// Packages is every package the tour links.
var Packages = []Package{
	// sqlkit's generate tool imports postgres/describe beside
	// sqlite/describe. The driver is Nomi alone over std::net, which has no
	// sockets in the browser, so there every call answers that Postgres
	// cannot be reached.
	{Name: "postgres", Dir: "lib/sql/postgres", Files: packageSources["postgres"], Embedded: packageEmbedded["postgres"]},
	{Name: "sqlite", Dir: "lib/sql/sqlite", Files: packageSources["sqlite"], Embedded: packageEmbedded["sqlite"]},
	// migrate is sqlkit's migration runner. Its nomi.toml also names the
	// postgres driver, for its tools and tests.
	{Name: "migrate", Dir: "lib/sql/migrate", Requires: []string{"postgres", "sqlite"}, Files: packageSources["migrate"], Embedded: packageEmbedded["migrate"]},
	{Name: "sqlkit", Dir: "lib/sql/sqlkit", Requires: []string{"migrate", "postgres", "sqlite"}, Files: packageSources["sqlkit"], Embedded: packageEmbedded["sqlkit"]},
	// play is the book's companion library for pictures and small games,
	// over std::canvas.
	{Name: "play", Dir: "lib/play", Files: packageSources["play"], Embedded: packageEmbedded["play"]},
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

// bookPages is where the pages of the beginners' book are, as a page's path
// under the tour's docs names it. Its blocks import play with no nomi.toml:
// a first chapter shows a program as the one file a beginner writes, before
// the book has said what a project is. This is the one rule that decides
// which blocks get a package they name no entry for (attachesUnnamed).
const bookPages = "book/"

// attachesUnnamed reports whether Source attaches a tour package that a
// block on page imports and names no entry for, and writes the entry for
// it, out of the reader's sight.
func attachesUnnamed(page string) bool {
	return strings.HasPrefix(strings.TrimPrefix(page, "/"), bookPages)
}

// Source is a tour block's source as the tour loads it. page is the
// block's page, by its path under the tour's docs: the path of its source
// under tour/src/content/docs (`databases.md`), or its URL's path
// (`/databases/`), which name the same page.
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
// in any of its nomi.toml files, is an error that gives the entry to add,
// except on a page of the beginners' book (attachesUnnamed) for a block
// that names no packages of its own: there Source writes the entry, in the
// block's nomi.toml or in one it adds that names the package `tour`, and
// a single-file block becomes main.nomi.
func Source(page, src string) (string, error) {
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
	var out strings.Builder
	switch {
	case len(unnamed) > 0 && (!attachesUnnamed(page) || virtualproject.NamesPackages(b.files)):
		return src, b.unnamedError(unnamed)
	case len(unnamed) > 0:
		if b.single {
			out.WriteString("// FILE: " + b.entry + "\n")
		}
		out.WriteString(src)
		if !strings.HasSuffix(src, "\n") {
			out.WriteString("\n")
		}
		deps := "[dependencies]\n"
		for _, m := range unnamed {
			deps += Entry(m.Name) + "\n"
			need(m.Name)
		}
		text := out.String()
		out.Reset()
		if _, ok := b.files["nomi.toml"]; ok {
			out.WriteString(appendToSection(text, "nomi.toml", "\n"+deps))
		} else {
			out.WriteString(text + "\n// FILE: nomi.toml\n[package]\nname = \"tour\"\nentry_points = [\"" + strings.TrimSuffix(b.entry, ".nomi") + "\"]\n\n" + deps)
		}
	case len(needed) == 0:
		return src, nil
	default:
		out.WriteString(src)
		if !strings.HasSuffix(src, "\n") {
			out.WriteString("\n")
		}
	}
	for _, m := range Packages {
		if !needed[m.Name] {
			continue
		}
		dir := PackagesDir + "/" + m.Name
		for _, name := range sortedKeys(m.Files) {
			text := m.Files[name]
			out.WriteString("\n// FILE: " + dir + "/" + name + "\n")
			out.WriteString(text)
			if len(text) > 0 && text[len(text)-1] != '\n' {
				out.WriteString("\n")
			}
		}
		for _, name := range sortedKeys(m.Embedded) {
			out.WriteString("\n// FILE: " + dir + "/" + name + " (base64)\n" + m.Embedded[name])
		}
	}
	return out.String(), nil
}

// block is a tour block's files as Source reads them.
type block struct {
	// files is every section by its path from the block's root, a
	// single-file block's as entry.
	files map[string]string
	// single is set for a block of one file with no `// FILE:` line.
	single bool
	// entry is the path of the block's entry, main.nomi for a single-file
	// block.
	entry string
}

// readBlock is src's files, or false for a block whose sections do not
// split, which the loader reports.
func readBlock(src string) (block, bool) {
	project, err := virtualproject.FromMarkedSourceAsPackages(src)
	if err != nil {
		return block{}, false
	}
	if project.Files == nil {
		entry := project.EntryName + ".nomi"
		return block{files: map[string]string{entry: src}, single: true, entry: entry}, true
	}
	return block{files: project.Files, entry: project.EntryName}, true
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

// appendToSection is src, a marked source, with text added at the end of
// its section named name.
func appendToSection(src, name, text string) string {
	lines := strings.SplitAfter(src, "\n")
	in := false
	for i, line := range lines {
		names := virtualproject.FileNames(strings.TrimRight(line, "\n"))
		ok := len(names) == 1
		switch {
		case ok && in:
			return strings.Join(lines[:i], "") + text + "\n" + strings.Join(lines[i:], "")
		case ok && names[0] == name:
			in = true
		}
	}
	return src + text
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
