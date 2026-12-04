package lsp

import (
	"context"
	"github.com/nomi-language/nomi/internal/fileuri"
	"path/filepath"
	"testing"
)

func TestCompletion_PipeOffersFunctionsTakingTheValue(t *testing.T) {
	tests := []struct {
		name      string
		src       string
		want, not []string
	}{
		{
			"a List is an Iter",
			"fn f(xs: List<Int>) -> Int\n    xs |> " + cursorMark + "\nend\n",
			[]string{"Iter.map", "Iter.filter", "Iter.count", "List.first", "List.concat", "dbg"},
			[]string{"Iter.repeat", "Iter.iterate", "String.trim", "if_missing"},
		},
		{
			"a String",
			"fn f(s: String) -> String\n    s |> " + cursorMark + "\nend\n",
			[]string{"String.trim", "String.uppercase", "Display.to_string"},
			[]string{"List.first", "Duration.seconds"},
		},
		{
			"typed prefix filters on the function name",
			"fn f(s: String) -> String\n    s |> tri" + cursorMark + "\nend\n",
			[]string{"String.trim"},
			[]string{"String.uppercase"},
		},
		{
			"typed prefix of the module offers its functions that take the value",
			"import std::picture\n\nfn f() -> picture.Picture\n    picture.circle(60)\n    |> pictu" + cursorMark + "\nend\n",
			[]string{"picture.fill", "picture.move", "picture.steps"},
			[]string{"picture.circle", "Debug.inspect"},
		},
		{
			"one letter of the module offers them too",
			"import std::picture\n\nfn f() -> picture.Picture\n    picture.circle(60)\n    |> p" + cursorMark + "\nend\n",
			[]string{"picture.fill", "picture.move", "picture.steps"},
			nil,
		},
		{
			"the file's own functions whose first parameter fits",
			"fn double(n: Int) -> Int\n    n * 2\nend\n\nfn shout(s: String) -> String\n    s\nend\n\nfn f() -> Int\n    3 |> " + cursorMark + "\nend\n",
			[]string{"double", "Int.to_string"},
			[]string{"shout", "f"},
		},
		{
			"a recorded value type",
			"fn f(xs: List<Int>) -> Int\n    ys = xs |> Iter.map(fn x -> x + 1) |> Iter.to_list()\n    ys |> " + cursorMark + "\nend\n",
			[]string{"Iter.map", "List.first"},
			nil,
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			items := complete(t, tt.src)
			labelsInclude(t, items, tt.want...)
			labelsExclude(t, items, tt.not...)
		})
	}
}

func TestCompletion_PipeInsertsTheCallWithoutItsFirstArgument(t *testing.T) {
	tests := []struct {
		name, src, label, text string
	}{
		{"bare stage", "fn f(xs: List<Int>) -> List<Int>\n    xs |> ma" + cursorMark + "\nend\n", "Iter.map", "Iter.map(${1:f})$0"},
		{"no argument left", "fn f(xs: List<Int>) -> Int\n    xs |> cou" + cursorMark + "\nend\n", "Iter.count", "Iter.count()$0"},
		{"owner already written", "fn f(xs: List<Int>) -> List<Int>\n    xs |> Iter.ma" + cursorMark + "\nend\n", "map", "map(${1:f})$0"},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			it := mustItem(t, completeWith(t, true, tt.src), tt.label)
			if te := textEditOf(t, it); te.NewText != tt.text {
				t.Fatalf("insert = %q, want %q", te.NewText, tt.text)
			}
		})
	}
}

func TestCompletion_PipeOffersImportedFileFunctions(t *testing.T) {
	dir := writeProject(t, map[string]string{
		"text.nomi": "pub fn shout(s: String) -> String\n    s\nend\n\npub fn twice(n: Int) -> Int\n    n * 2\nend\n",
		"main.nomi": "fn main() end\n",
	})
	s := NewServer()
	uri := fileuri.FromPath(filepath.Join(dir, "main.nomi"))
	items := completeIn(t, s, uri, "import text\n\nfn main()\n    \"a\" |> "+cursorMark+"\nend\n").Items
	labelsInclude(t, items, "text.shout")
	labelsExclude(t, items, "text.twice")
}

// A closed project file is an import source with index declarations and no
// analyzed scope; looking up an owner the document does not name reads it.
func TestCompletion_PipeOwnerLookupReadsClosedFiles(t *testing.T) {
	dir := writeProject(t, map[string]string{
		"lib.nomi":  "import std::duration.Duration\n\npub fn pause() -> Duration\n    Duration.seconds(1)\nend\n",
		"main.nomi": "fn main() end\n",
	})
	s := NewServer()
	s.docs.SetEditorFolder(dir)
	s.docs.IndexEditorFolder(context.Background())
	uri := fileuri.FromPath(filepath.Join(dir, "main.nomi"))
	items := completeIn(t, s, uri, "import lib\n\nfn main()\n    lib.pause() |> "+cursorMark+"\nend\n").Items
	labelsInclude(t, items, "Duration.as_seconds")
}

// `dbg` is a stage anywhere in a pipe, offered after the functions that
// take the value; `assert` and `refute`, which a stage cannot be, are not.
func TestCompletion_PipeKeywordStages(t *testing.T) {
	items := complete(t, "fn f(xs: List<Int>) -> Int\n    xs |> "+cursorMark+"\nend\n")
	labelsInclude(t, items, "dbg", "if", "case", "then", "tap")
	labelsExclude(t, items, "assert", "refute")
	labelsBefore(t, items, "Iter.count", "dbg")
	labelsBefore(t, items, "List.first", "dbg")

	// Mid-chain, and on a new line.
	items = complete(t, "fn f(xs: List<Int>) -> Int\n    xs\n    |> List.tail()\n    |> "+cursorMark+"\n    |> Iter.count()\nend\n")
	labelsInclude(t, items, "dbg")
	labelsBefore(t, items, "Option.map", "dbg")

	// Typed, it matches as any word does.
	items = complete(t, "fn f(xs: List<Int>) -> Int\n    xs |> db"+cursorMark+"\nend\n")
	if len(items) == 0 || items[0].Label != "dbg" {
		t.Errorf("want dbg first after `db`, got %v", itemLabels(items))
	}

	// A function whose type fits the expected type ranks first; dbg after.
	items = complete(t, "fn double(n: Int) -> Int\n    n * 2\nend\n\nfn f(n: Int) -> Int\n    n |> "+cursorMark+"\nend\n")
	labelsBefore(t, items, "double", "dbg")

	// An imported file's function, whose label sorts after `dbg`.
	dir := writeProject(t, map[string]string{
		"lib.nomi":  "pub fn shout(s: String) -> String\n    s\nend\n",
		"main.nomi": "fn main() end\n",
	})
	s := NewServer()
	s.docs.SetEditorFolder(dir)
	s.docs.IndexEditorFolder(context.Background())
	uri := fileuri.FromPath(filepath.Join(dir, "main.nomi"))
	items = completeIn(t, s, uri, "import lib\n\nfn main()\n    _ = \"a\" |> "+cursorMark+"\nend\n").Items
	labelsBefore(t, items, "lib.shout", "dbg")
}
