package analysis

import "github.com/nomi-language/nomi/internal/ast"

// ImportsOfForTest is importsOf.
func ImportsOfForTest(nodes []ast.Node) [][]string { return importsOf(nodes) }

// ImportTarget is what an import path names (PackageIndex.target): the key
// name of the package it leads into, that package's root, the path inside it,
// and the key of the module.
type ImportTarget struct {
	Package, Root, Key string
	Path               []string
	Named              bool
}

// TargetForTest is ix.target of path, written in a file of the package keyed
// in, for the program rooted at root whose own package is named self.
func (ix PackageIndex) TargetForTest(in, self, root string, path []string) ImportTarget {
	t := ix.target(in, self, root, path)
	return ImportTarget{Package: t.pkg, Root: t.root, Key: t.key, Path: t.rest, Named: t.named}
}
