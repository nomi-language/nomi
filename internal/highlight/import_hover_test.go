package highlight_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/highlight"
	"github.com/nomi-language/nomi/internal/tourpackages"
	"github.com/nomi-language/nomi/std"
)

// A tour block's `import play`, where play is a dependency the block's
// nomi.toml names by dir, hovers as the tour's nomiHoverIn answers it
// (tourpackages.Source, then Program.HoverIn): the package, the entry it
// comes from as the block writes it, and the first paragraph of its
// play.nomi's `//#` comment; a use of the name answers the same.
func TestHover_ATourBlocksPackageImport(t *testing.T) {
	src := "// FILE: main.nomi\nimport play\n\nfn main()\n    play.circle(60) |> play.show()\nend\n" +
		"// FILE: nomi.toml\n[package]\nname = \"tour\"\n\n[dependencies]\n" + tourpackages.Entry("play") + "\n"
	attached, err := tourpackages.Source("/packages/", src)
	if err != nil {
		t.Fatal(err)
	}
	prog := highlight.AnalyzeProgram(attached, t.TempDir(), std.Shared())
	const head = "package `play`, from `tour_packages/play` (nomi.toml)\n\n"
	for _, at := range []struct{ line, col int }{{1, colOf(t, prog, "main.nomi", 1, "play")}, {4, colOf(t, prog, "main.nomi", 4, "play")}} {
		got := prog.HoverIn("main.nomi", at.line, at.col, nil)
		// The paragraph is lib/play's to word; it is one paragraph.
		para, ok := strings.CutPrefix(got, head)
		if !ok || para == "" || strings.Contains(para, "\n\n") {
			t.Errorf("hover on play at %d:%d = %q; want %q and one paragraph", at.line, at.col, got, head)
		}
	}
}

// The same hover in a block whose package is one of its own tabs: two
// Nomi files and their two nomi.toml files, the paragraph the package's
// file writes.
func TestHover_ABlocksOwnPackageImport(t *testing.T) {
	src := "// FILE: main.nomi\nimport shapes\n\nfn main()\n    _ = shapes.area(2)\nend\n" +
		"// FILE: nomi.toml\n[package]\nname = \"app\"\n\n[dependencies]\nshapes = { dir = \"./shapes\" }\n" +
		"// FILE: shapes/shapes.nomi\n//# Areas of shapes.\n//#\n//# Every side is a whole number.\n\npub fn area(side: Int) -> Int\n    side * side\nend\n" +
		"// FILE: shapes/nomi.toml\n[package]\nname = \"shapes\"\n"
	prog := highlight.AnalyzeProgram(src, t.TempDir(), std.Shared())
	const want = "package `shapes`, from `./shapes` (nomi.toml)\n\nAreas of shapes."
	if got := prog.HoverIn("main.nomi", 1, colOf(t, prog, "main.nomi", 1, "shapes"), nil); got != want {
		t.Errorf("hover on the import = %q; want %q", got, want)
	}
	if got := prog.HoverIn("main.nomi", 4, colOf(t, prog, "main.nomi", 4, "shapes"), nil); got != want {
		t.Errorf("hover on the use = %q; want %q", got, want)
	}
}
