package analysis_test

import (
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// macrosProject is the macro fixture (testdata/macros): module
// rates, whose tables.nomi declares two `table`s, and module
// csvdata, which declares the macro, copied to a directory a check
// reads them from. Its inputs are in texts too, by their path from rates'
// root: the two tables and the macro's own source.
func macrosProject(tb testing.TB) incrementalProject {
	dir := tb.TempDir()
	src := filepath.Join("..", "..", "testdata", "macros")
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
	p := incrementalProject{name: "macros", entry: "main", dir: root, texts: map[string]string{}}
	for _, key := range []string{"main", "tables", "data/rates.csv", "data/names.csv", "../csvdata/csvdata.nomi"} {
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

// macrosEdits edit a table, a declaration and the macro's code. An
// edit to a table or to a declaration's body that keeps what the
// expansion declares rebuilds the declaring file's bodies alone.
var macrosEdits = []editStep{
	replace("input body only: a value", "data/rates.csv", "usd,9200", "usd,9300"),
	replace("input body only: a row more", "data/rates.csv", "jpy,61\n", "jpy,61\nchf,10400\n"),
	restore("input body only: back", "data/rates.csv"),
	replace("input: a bad row", "data/rates.csv", "gbp,11700", "gbp,11700,1"),
	restore("input: good rows again", "data/rates.csv"),
	replace("input body only: a value of the wrong type", "data/names.csv", "Yen ${not interpolated}", "Yen"),
	replace("declaration body only: another table", "tables", "`names.csv`", "`rates.csv`"),
	restore("declaration body only: back", "tables"),
	replace("declaration signature", "tables", "-> Maybe<Int> `rates.csv`", "-> Maybe<Float> `rates.csv`"),
	restore("declaration signature back", "tables"),
	replace("macro source: what it writes", "../csvdata/csvdata.nomi", `"Some(${value})"`, `"Maybe.Some(${value})"`),
	restore("macro source back", "../csvdata/csvdata.nomi"),
	{"macro source: an effect, which is refused", "../csvdata/csvdata.nomi", withEffect},
	restore("macro source without the effect", "../csvdata/csvdata.nomi"),
}

// withEffect makes csvdata's `expand` print, which the compiler refuses
// before it runs: every declaration declares nothing, and the program
// reports the refusals alone.
func withEffect(cur, _ string) (string, bool) {
	if !strings.Contains(cur, "    std/json.Json\n") || !strings.Contains(cur, "        decl = call.decl\n") {
		return "", false
	}
	cur = strings.Replace(cur, "    std/json.Json\n", "    std/io\n    std/json.Json\n", 1)
	return strings.Replace(cur, "        decl = call.decl\n", "        decl = call.decl\n        io.print(\"expanding\")\n", 1), true
}

// TestOpenDocumentMacroEditsMatchFreshBuilds: with the declaring file
// and its importer open, an edit to a table or to the macro's source on
// disk (the server's watched-file event, InputsChanged) and an edit to the
// declaring document each leave every open document with what a fresh
// analysis of it gives.
func TestOpenDocumentMacroEditsMatchFreshBuilds(t *testing.T) {
	p := macrosProject(t)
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
	for i, s := range macrosEdits {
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
