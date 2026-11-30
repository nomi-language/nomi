package highlight_test

import (
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/highlight"
	"github.com/nomi-language/nomi/internal/textpos"
	"github.com/nomi-language/nomi/internal/tourpackages"
)

// cursor marks the cursor in a tab of a completion test's block.
const cursor = "‸"

// playToml is the nomi.toml tab of a block that draws with play.
const playToml = "// FILE: nomi.toml\n[package]\nname = \"picture\"\nentry_points = [\"main\"]\n\n[dependencies]\nplay = { dir = \"tour_packages/play\" }\n"

// completeAt answers the completions at the cursor in main.nomi, the
// block's first tab, as nomiCompleteIn answers them: the block with the
// packages the tour links attached, the position 1-based in UTF-16 code
// units. It answers the cursor's 0-based offset into its line too.
func completeAt(t *testing.T, c *highlight.Completer, block string) (highlight.Completions, int) {
	t.Helper()
	at := strings.Index(block, cursor)
	if at < 0 {
		t.Fatalf("no cursor in\n%s", block)
	}
	src := block[:at] + block[at+len(cursor):]
	tab := strings.Index(src, "\n") + 1 // main.nomi's text starts after its marker
	before := src[tab:at]
	line := strings.Count(before, "\n") + 1
	offset := textpos.UTF16Len(before[strings.LastIndex(before, "\n")+1:])
	attached, err := tourpackages.Source(src)
	if err != nil {
		t.Fatal(err)
	}
	return c.CompleteIn(attached, "main.nomi", line, offset+1), offset
}

func labels(res highlight.Completions) []string {
	out := make([]string, len(res.Items))
	for i, it := range res.Items {
		out[i] = it.Label
	}
	return out
}

// drawing is the book's first pipeline with its second stage replaced by
// stage, a line being typed, and the stages after it left in place.
func drawing(stage string) string {
	return "import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    picture.circle(40)\n" + stage +
		"    |> picture.move(150, 100)\n    |> canvas.show()\nend\n"
}

// colors are std::picture's Color variants a completion lists after a dot.
var colors = []string{"Black", "Blue", "Brown", "Gray", "Green", "Orange", "Pink", "Purple", "Red", "Rgb", "White", "Yellow"}

// Completion in a tour block answers from a cold start, on text that does
// not parse, what the language server answers: the members of a package
// after its name and a dot, the names in scope for a bare prefix, a
// struct's fields after a value and a dot, and an enum's variants after a
// dot where the enum is expected, with nothing typed after the dot as with
// a letter. Each item replaces the part of the word already typed.
func TestCompleteIn_ATextBeingTyped(t *testing.T) {
	tests := []struct {
		name, main    string
		want, notWant []string
		typed         int
	}{
		{"a package and a dot at the end of a line", "import play\n\nfn main()\n    play." + cursor + "\nend\n",
			[]string{"animate", "game", "idle", "Input", "width"}, []string{"Add", "Ok", "main", "stage", "input_of", "canvas"}, 0},
		{"a package member's first letters", "import play\n\nfn main()\n    play.ga" + cursor + "\nend\n",
			[]string{"game"}, []string{"animate", "idle"}, 2},
		{"a std module member's first letters", "import std::io\n\nfn main()\n    io.pr" + cursor + "\nend\n",
			[]string{"print"}, []string{"stdout", "main"}, 2},
		{"a local's first letters", "import play\n\nfn main()\n    radius = 3\n    rad" + cursor + "\nend\n",
			[]string{"radius"}, []string{"main", "circle"}, 3},
		{"a function's first letters", "import play\n\nfn helper() -> Int\n    1\nend\n\nfn main()\n    hel" + cursor + "\nend\n",
			[]string{"helper"}, []string{"main", "radius"}, 3},
		{"a struct value and a dot", "import play\n\nstruct Point\n    x: Int\n    y: Int\nend\n\nfn main()\n    p = Point{x: 1, y: 2}\n    p." + cursor + "\nend\n",
			[]string{"x", "y"}, []string{"circle", "main", "Point"}, 0},
		{"a dot where a color is expected, the call unclosed", "import std::picture\n\nfn main()\n    picture.circle(40) |> picture.fill(." + cursor + "\nend\n",
			[]string{"Yellow", "Red", "Gray"}, []string{"circle", "main"}, 0},
		{"a dot where a color is expected, in a middle stage", drawing("    |> picture.fill(." + cursor + ")\n"),
			colors, []string{"circle", "main"}, 0},
		{"a module and a dot as a middle stage", drawing("    |> picture." + cursor + "\n"),
			[]string{"circle", "fill", "move"}, []string{"Yellow", "main", "show"}, 0},
		{"a module member's first letter as a middle stage", drawing("    |> picture.f" + cursor + "\n"),
			[]string{"fade", "fill"}, []string{"circle", "move"}, 1},
		{"a dot as a call's second argument", "import std::picture\n\nfn main()\n    picture.fill(picture.circle(40), ." + cursor + ")\nend\n",
			colors, []string{"circle", "main"}, 0},
		{"a dot as an annotated binding's value", "import std::picture\n\nfn main()\n    c: picture.Color = ." + cursor + "\nend\n",
			colors, []string{"circle", "main"}, 0},
		{"a dot as a case arm's pattern", "import std::picture\n\nfn name(c: picture.Color) -> String\n    case c\n        ." + cursor + "\n    end\nend\n",
			colors, []string{"circle", "name"}, 0},
	}
	c := highlight.NewCompleter(filepath.Join(t.TempDir(), "block"))
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			res, offset := completeAt(t, c, "// FILE: main.nomi\n"+tt.main+"\n"+playToml)
			got := labels(res)
			for _, w := range tt.want {
				if !slices.Contains(got, w) {
					t.Errorf("no %q among %v", w, got)
				}
			}
			for _, u := range tt.notWant {
				if slices.Contains(got, u) {
					t.Errorf("%q offered among %v", u, got)
				}
			}
			for _, it := range res.Items {
				if it.From != offset-tt.typed || it.To != offset {
					t.Errorf("%q replaces %d to %d, want %d to %d", it.Label, it.From, it.To, offset-tt.typed, offset)
				}
				if it.Kind == "" {
					t.Errorf("%q has no kind", it.Label)
				}
			}
		})
	}
}

// An item carries its kind's word, its signature as detail, the first
// paragraph of its documentation, and its text: a function is inserted by
// its name, since the page writes no snippets.
func TestCompleteIn_AnItemsFields(t *testing.T) {
	c := highlight.NewCompleter(filepath.Join(t.TempDir(), "block"))
	res, _ := completeAt(t, c, "// FILE: main.nomi\nimport play\n\nfn main()\n    play.anim"+cursor+"\nend\n\n"+playToml)
	i := slices.IndexFunc(res.Items, func(it highlight.Completion) bool { return it.Label == "animate" })
	if i < 0 {
		t.Fatalf("no animate among %v", labels(res))
	}
	it := res.Items[i]
	if it.Kind != "function" || !strings.HasPrefix(it.Detail, "fn animate(") || it.Insert != "animate" || it.Doc == "" || strings.Contains(it.Doc, "\n\n") {
		t.Errorf("animate = %+v; want a function, its signature, its name and one paragraph", it)
	}
}

// A single-file editor sends its one file marked as main.nomi with no
// nomi.toml, and so does a block that imports only std; a source with no
// marker at all is that file too.
func TestCompleteIn_ASingleFile(t *testing.T) {
	c := highlight.NewCompleter(filepath.Join(t.TempDir(), "block"))
	for _, block := range []string{
		"// FILE: main.nomi\nfn main()\n    total = 3\n    to" + cursor + "\nend\n",
		"// FILE: main.nomi\nimport std::io\n\nfn main()\n    total = 3\n    io.print(to" + cursor + "\nend\n",
	} {
		res, _ := completeAt(t, c, block)
		if !slices.Contains(labels(res), "total") {
			t.Errorf("no total among %v in\n%s", labels(res), block)
		}
	}
	res := c.CompleteIn("fn main()\n    total = 3\n    to\nend\n", "main.nomi", 3, 7)
	if !slices.Contains(labels(res), "total") {
		t.Errorf("unmarked source: no total among %v", labels(res))
	}
}

// The list is cut at MaxCompletions, and says so.
func TestCompleteIn_TheListIsCut(t *testing.T) {
	c := highlight.NewCompleter(filepath.Join(t.TempDir(), "block"))
	res, _ := completeAt(t, c, "// FILE: main.nomi\nimport play\n\nfn main()\n    x = "+cursor+"\nend\n\n"+playToml)
	if len(res.Items) != highlight.MaxCompletions || !res.Cut {
		t.Errorf("a binding's value answers %d items, cut %v; want %d, cut", len(res.Items), res.Cut, highlight.MaxCompletions)
	}
	res, _ = completeAt(t, c, "// FILE: main.nomi\nimport play\n\nfn main()\n    play.ga"+cursor+"\nend\n\n"+playToml)
	if res.Cut {
		t.Errorf("play.ga answers %d items and says it was cut", len(res.Items))
	}
}

// A tab that is not one of the block's answers nothing.
func TestCompleteIn_ATabTheBlockLacks(t *testing.T) {
	c := highlight.NewCompleter(filepath.Join(t.TempDir(), "block"))
	res := c.CompleteIn("// FILE: main.nomi\nfn main()\n    x = 1\nend\n", "other.nomi", 1, 1)
	if len(res.Items) != 0 || res.Cut {
		t.Errorf("other.nomi answers %v", labels(res))
	}
}
