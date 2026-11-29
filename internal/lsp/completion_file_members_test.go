package lsp

import (
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/std"
)

// playPackage is a project whose nomi.toml names a package play by dir,
// whose play.nomi declares public functions, a type, an enum with
// variants and a `once`, a private function, and imports of its own.
func playPackage(main string) map[string]string {
	return map[string]string{
		"nomi.toml":           "[package]\nname = \"picture\"\nentry_points = [\"main\"]\n\n[dependencies]\nplay = { dir = \"deps/play\" }\n",
		"main.nomi":           main,
		"deps/play/nomi.toml": "[package]\nname = \"play\"\n",
		"deps/play/play.nomi": "import std::io\nimport std::calendar.{Date}\n\n" +
			"pub enum Color\n    Red\n    Blue\nend\n\n" +
			"pub struct Picture\n    color: Color\nend\n\n" +
			"pub once width: Int = 400\n\n" +
			"pub fn circle(radius: Int) -> Picture\n    Picture{color: .Red}\nend\n\n" +
			"pub fn fill(picture: Picture, color: Color) -> Picture\n    {..picture, color:}\nend\n\n" +
			"fn helper() -> Int\n    1\nend\n",
	}
}

// completeInProject opens main.nomi of files, with its cursor mark, and
// answers the labels completion offers at the mark, sorted.
func completeInProject(t *testing.T, files map[string]string) []string {
	t.Helper()
	content, _ := splitCursor(t, files["main.nomi"])
	marked := files["main.nomi"]
	files["main.nomi"] = content
	root := writeProject(t, files)
	s := NewServer()
	s.docs.SetEditorFolder(root)
	labels := itemLabels(completeIn(t, s, pathToURI(filepath.Join(root, "main.nomi")), marked).Items)
	sort.Strings(labels)
	return labels
}

// After a package's name and a dot, completion offers the package file's
// public functions, types and `once` values and nothing else: no prelude
// name, no local, no keyword, no private function, no variant (reached
// through its enum) and no name the file imports.
func TestCompletion_APackagesMembersAfterItsName(t *testing.T) {
	got := completeInProject(t, playPackage("import play\n\nfn main()\n    radius = 3\n    play.‸\nend\n"))
	want := []string{"Color", "Picture", "circle", "fill", "width"}
	if !slices.Equal(got, want) {
		t.Errorf("play. offers %v; want %v", got, want)
	}
}

// After a std module's name, its own public declarations, the set a parse
// of its source declares public; after an alias of it the same.
func TestCompletion_AStdModulesMembersAfterItsNameOrAlias(t *testing.T) {
	src, ok := std.ReadFile("io")
	if !ok {
		t.Fatal("no std/io")
	}
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(string(src)))
	var want []string
	for _, n := range nodes {
		name, vis := "", ast.Visibility(0)
		switch d := n.(type) {
		case *ast.FuncDef:
			name, vis = d.Name, d.Visibility
		case *ast.ExternFunc:
			name, vis = d.Name, d.Visibility
		case *ast.StructDef:
			name, vis = d.Name, d.Visibility
		case *ast.EnumDef:
			name, vis = d.Name, d.Visibility
		case *ast.TypeDef:
			name, vis = d.Name, d.Visibility
		case *ast.ExternType:
			name, vis = d.Name, d.Visibility
		case *ast.TypeAlias:
			name, vis = d.Name, d.Visibility
		case *ast.InterfaceDef:
			name, vis = d.Name, d.Visibility
		case *ast.OnceBinding:
			name, vis = d.Name, d.Visibility
		}
		if name != "" && vis == ast.Public && !strings.HasPrefix(name, "__") {
			want = append(want, name)
		}
	}
	sort.Strings(want)
	for _, main := range []string{
		"import std::io\n\nfn main()\n    total = 3\n    io.‸\nend\n",
		"import std::io as out\n\nfn main()\n    total = 3\n    out.‸\nend\n",
		"import std::io.{self, print}\n\nfn main()\n    total = 3\n    io.‸\nend\n",
	} {
		items := complete(t, main)
		got := itemLabels(items)
		sort.Strings(got)
		if !slices.Equal(got, want) {
			t.Errorf("in\n%s\noffers %v; want std/io's public declarations %v", main, got, want)
		}
		labelsExclude(t, items, "Ok", "Option", "total", "if", "standard_output", "Stdout")
	}
}

// The first segment of an import path offers the packages nomi.toml names
// under [dependencies], beside `std` and the package's own files.
func TestCompletion_AnImportPathOffersTheDependencies(t *testing.T) {
	got := completeInProject(t, playPackage("import pl‸\n\nfn main()\nend\n"))
	if !slices.Contains(got, "play") || slices.Contains(got, "Ok") || slices.Contains(got, "helper") {
		t.Errorf("import pl offers %v; want play, and no prelude name or private function", got)
	}
	got = completeInProject(t, playPackage("import ‸\n\nfn main()\nend\n"))
	if want := []string{"deps", "play", "std"}; !slices.Equal(got, want) {
		t.Errorf("import offers %v; want %v", got, want)
	}
}
