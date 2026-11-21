package main

import (
	"path/filepath"
	"strings"
	"testing"
)

// TestArtifactCache_AFileWhereADirectoryImportWasIsReadAgain adds
// views/admin.nomi beside the directory views/admin/ that main.nomi
// imports, with an edit to lib.nomi's body: the import now names the file
// (spec §14 *Directory imports*), and the program's uses of it are errors.
// A relink that read only the files the kept interfaces import ran the
// program as it was.
func TestArtifactCache_AFileWhereADirectoryImportWasIsReadAgain(t *testing.T) {
	if testing.Short() {
		t.Skip("runs nomi several times per edit; -short")
	}
	dir := t.TempDir()
	mustWrite(t, filepath.Join(dir, "views", "admin", "users.nomi"), "pub fn index() -> Int\n    1\nend\n")
	mustWrite(t, filepath.Join(dir, "lib.nomi"), "pub fn two() -> Int\n    2\nend\n")
	mustWrite(t, filepath.Join(dir, "main.nomi"), "import\n    std::io\n    views::admin\n    lib\nend\n\nfn main()\n    io.print(\"${admin::users.index() + lib.two()}\")\nend\n")
	cache := newCacheDir(t)
	if read, _ := requireCachedMatchesFresh(t, dir, "main.nomi", cache, "writing the project"); read == 0 {
		t.Fatal("no command read a kept program, so the comparisons say nothing about the cache")
	}
	mustWrite(t, filepath.Join(dir, "views", "admin.nomi"), "pub fn other() -> Int\n    3\nend\n")
	mustWrite(t, filepath.Join(dir, "lib.nomi"), "pub fn two() -> Int\n    20\nend\n")
	requireCachedMatchesFresh(t, dir, "main.nomi", cache, "views/admin.nomi added and lib.nomi edited")
	fresh := runFreshIn(t, dir, cache, "run", "main.nomi")
	if fresh.exit == 0 || !strings.Contains(fresh.stderr, "`admin::users` is not imported: `admin` here is the file views::admin, not a directory") {
		t.Fatalf("with views/admin.nomi added, a fresh `nomi run` does not report the import that names the file:\n%s", fresh)
	}
}
