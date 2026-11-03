package frontend_test

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/frontend"
)

// A top-level declaration may not share a name with the name a file import
// binds (spec §14 *Import forms*). The error is at the declaration, and it is the
// only one: the declaration keeps its name, so a caller in another file still
// finds it, and the import it collides with is not also reported unused.
// Checked with the colliding file as the entry and as a file the entry
// imports, since a file built on its own defines its imports before its
// declarations and a project build the other way round.
func TestDeclarationNamedLikeAFileImportIsReportedAtTheDeclaration(t *testing.T) {
	for _, c := range []struct {
		name, imp, decl string
		col             int
		hint            string
	}{
		{"one segment", "import b", "b", 8, "`import b as other_b`"},
		{"nested path", "import jobs/b", "b", 8, "`import jobs/b as other_b`"},
		{"alias", "import jobs/notifications as b", "b", 8, "`import jobs/notifications as other_b`"},
	} {
		t.Run(c.name, func(t *testing.T) {
			dir := t.TempDir()
			files := map[string]string{
				"a.nomi":                  c.imp + "\n\npub fn b() -> Int { 1 }\n",
				"b.nomi":                  "pub fn x() -> Int { 2 }\n",
				"jobs/b.nomi":             "pub fn x() -> Int { 2 }\n",
				"jobs/notifications.nomi": "pub fn x() -> Int { 2 }\n",
				"main.nomi":               "import a\n\nfn main() { dbg a.b() }\n",
			}
			for name, src := range files {
				path := filepath.Join(dir, filepath.FromSlash(name))
				if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(path, []byte(src), 0o644); err != nil {
					t.Fatal(err)
				}
			}
			const want = "'b' is already defined in this scope as a module"
			for _, entry := range []string{"main.nomi", "a.nomi"} {
				t.Run(entry, func(t *testing.T) {
					path := filepath.Join(dir, entry)
					_, err := frontend.New(frontend.Config{}).CheckFileSource(path, files[entry], frontend.Mode{})
					ds, ok := err.(frontend.Diagnostics)
					if !ok {
						t.Fatalf("the front end accepts a function named like an import: %v", err)
					}
					if len(ds) != 1 {
						t.Fatalf("got %d diagnostics, want the collision alone:\n%v", len(ds), ds)
					}
					d := ds[0]
					if d.Message != want || filepath.Base(d.Path) != "a.nomi" || d.Line != 3 || d.Col != c.col {
						t.Fatalf("got %s:%d:%d %q, want a.nomi:3:%d %q", d.Path, d.Line, d.Col, d.Message, c.col, want)
					}
					if !strings.Contains(strings.Join(d.Hints, "\n"), c.hint) {
						t.Errorf("hints %q do not name the alias %s", d.Hints, c.hint)
					}
				})
			}
		})
	}
}
