package main

import (
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"
)

// TestExamplePagesAreCurrent holds the committed Examples pages to what
// `nomi-docgen -examples` writes from tests/exercism: a page per exercise
// and the intro, each byte for byte, and no other page.
func TestExamplePagesAreCurrent(t *testing.T) {
	want, err := examplePages(filepath.Join("..", "..", "tests", "exercism"))
	if err != nil {
		t.Fatal(err)
	}
	dir := filepath.Join("..", "..", "tour", "src", "content", "docs", "examples")
	const fix = "go run ./cmd/nomi-docgen -examples tests/exercism tour/src/content/docs/examples"
	var names []string
	for name := range want {
		names = append(names, name)
	}
	sort.Strings(names)
	for _, name := range names {
		got, err := os.ReadFile(filepath.Join(dir, name))
		if err != nil {
			t.Errorf("examples/%s is missing; run %s", name, fix)
			continue
		}
		if string(got) != want[name] {
			t.Errorf("examples/%s is stale; run %s", name, fix)
		}
	}
	have, err := filepath.Glob(filepath.Join(dir, "*"))
	if err != nil {
		t.Fatal(err)
	}
	for _, path := range have {
		if _, ok := want[filepath.Base(path)]; !ok {
			t.Errorf("examples/%s is no exercise's page; run %s", filepath.Base(path), fix)
		}
	}
}

// TestExampleChaptersComeFromTheCode pins the chapter derivation on two
// solutions whose features are known.
func TestExampleChaptersComeFromTheCode(t *testing.T) {
	for _, tc := range []struct {
		src  string
		want string
	}{
		{"pub fn two_fer(name: String = \"you\") -> String {\n    \"One for ${name}, one for me.\"\n}\n",
			"Functions & Lambdas, Scalars & Strings"},
		{"pub fn total(xs: List<Int>) -> Int {\n    xs |> Iter.map(&(&1 * 2)) |> Iter.sum()\n}\n",
			"Functions & Lambdas, Pipes, Iteration & Loops"},
		{"pub enum Size {\n    Small\n    Large\n}\n\nimpl Display for Size {\n    fn to_string(size: self) -> String {\n        case size {\n            .Small -> \"S\"\n            .Large -> \"L\"\n        }\n    }\n}\n",
			"Structs, Enums, Distinct Types, Pattern Matching, Interfaces & Dispatch"},
	} {
		var titles []string
		for _, c := range chaptersOf([]exerciseFile{{name: "x.nomi", text: tc.src}}) {
			titles = append(titles, c.title)
		}
		if got := strings.Join(titles, ", "); got != tc.want {
			t.Errorf("chapters of\n%s= %q, want %q", tc.src, got, tc.want)
		}
	}
}
