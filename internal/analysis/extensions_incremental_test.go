package analysis_test

import (
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// extensionsProject is the extension fixture (testdata/extensions): module
// rates, whose tables.nomi declares two `const_table`s, and module
// constkit, which declares the extension, copied to a directory a check
// reads them from. Its inputs are in texts too, by their path from rates'
// root: the two tables and the extension's own source.
func extensionsProject(tb testing.TB) incrementalProject {
	dir := tb.TempDir()
	src := filepath.Join("..", "..", "testdata", "extensions")
	err := filepath.WalkDir(src, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(src, path)
		if d.IsDir() {
			return os.MkdirAll(filepath.Join(dir, rel), 0o755)
		}
		data, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		return os.WriteFile(filepath.Join(dir, rel), data, 0o644)
	})
	if err != nil {
		tb.Fatal(err)
	}
	root := filepath.Join(dir, "rates")
	p := incrementalProject{name: "extensions", entry: "main", dir: root, texts: map[string]string{}}
	for _, key := range []string{"main", "tables", "data/rates.csv", "data/names.csv", "../constkit/constkit.nomi"} {
		name := key
		if !isInputKey(key) {
			name += ".nomi"
		}
		data, err := os.ReadFile(filepath.Join(root, filepath.FromSlash(name)))
		if err != nil {
			tb.Fatal(err)
		}
		p.texts[key] = string(data)
	}
	return p
}

// extensionsEdits edit a table, a declaration and the extension's code. An
// edit to a table or to a declaration's body that keeps what the
// expansion declares rebuilds the declaring file's bodies alone.
var extensionsEdits = []editStep{
	replace("input body only: a value", "data/rates.csv", "usd,9200", "usd,9300"),
	replace("input body only: a row more", "data/rates.csv", "jpy,61\n", "jpy,61\nchf,10400\n"),
	restore("input body only: back", "data/rates.csv"),
	replace("input: a bad row", "data/rates.csv", "gbp,11700", "gbp,11700,1"),
	restore("input: good rows again", "data/rates.csv"),
	replace("input body only: a value of the wrong type", "data/names.csv", "Yen ${not interpolated}", "Yen"),
	replace("declaration body only: another table", "tables", "`names.csv`", "`rates.csv`"),
	restore("declaration body only: back", "tables"),
	replace("declaration signature", "tables", "-> Int `rates.csv`", "-> Float `rates.csv`"),
	restore("declaration signature back", "tables"),
	replace("extension source: what it writes", "../constkit/constkit.nomi", `"Some(${value})"`, `"Maybe.Some(${value})"`),
	restore("extension source back", "../constkit/constkit.nomi"),
}

// TestOpenDocumentExtensionEditsMatchFreshBuilds: with the declaring file
// and its importer open, an edit to a table or to the extension's source on
// disk (the server's watched-file event, InputsChanged) and an edit to the
// declaring document each leave every open document with what a fresh
// analysis of it gives.
func TestOpenDocumentExtensionEditsMatchFreshBuilds(t *testing.T) {
	p := extensionsProject(t)
	uri := func(key string) string { return "file://" + filepath.Join(p.dir, filepath.FromSlash(key)+".nomi") }
	dm := newManager()
	cur := map[string]string{}
	for key, text := range p.texts {
		cur[key] = text
		if !isInputKey(key) {
			dm.Open(uri(key), text)
		}
	}
	for _, key := range []string{"main", "tables"} {
		dm.UpdateImportEdges(uri(key))
	}
	for i, s := range extensionsEdits {
		text, ok := s.change(cur[s.key], p.texts[s.key])
		if !ok {
			t.Fatalf("step %d (%s) does not apply to %s", i+1, s.kind, s.key)
		}
		cur[s.key] = text
		if isInputKey(s.key) {
			path := filepath.Join(p.dir, filepath.FromSlash(s.key))
			if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
				t.Fatal(err)
			}
			if !dm.IsInput(path) {
				t.Fatalf("step %d (%s): %s is not an input the manager knows", i+1, s.kind, s.key)
			}
			dm.InputsChanged(path)
		} else {
			if err := os.WriteFile(strings.TrimPrefix(uri(s.key), "file://"), []byte(text), 0o644); err != nil {
				t.Fatal(err)
			}
			dm.Update(uri(s.key), text)
			dm.UpdateImportEdges(uri(s.key))
			dm.PropagateChange(uri(s.key))
		}
		for _, key := range []string{"main", "tables"} {
			got := renderBuild(analysis.InstalledForTest(dm, uri(key)))
			want := renderBuild(analysis.BuildForTest(newManager(), uri(key), cur[key], false))
			if got != want {
				t.Fatalf("step %d (%s, editing %s): %s gets\n%s\nand a fresh analysis of it gives\n%s", i+1, s.kind, s.key, key, got, want)
			}
		}
	}
}
