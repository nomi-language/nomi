package vmhost

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// An enum that embeds an opaque type builds it only in the type's file
// (spec §4 *Opaque distinct types*): there every embedded spelling runs,
// and outside it each is the construction error, so an opaque validated
// type's rule is not skipped through the enum.
func TestOpaque_AnEmbeddingEnumBuildsItOnlyInItsFile(t *testing.T) {
	const lib = `pub opaque type Meters Int end

pub opaque type Pct Int
    when fn n -> n >= 0 and n <= 100
end

pub opaque struct Box
    w: Int
end

pub opaque type Pair (Int, Int) end

pub enum Len
    embeds Meters
    embeds Pct
    embeds Box
    embeds Pair
    Zero
end

pub fn meters(n: Int) -> Meters
    Meters(n)
end

fn widen(l: Len) -> Len
    l
end

pub fn all() -> List<Len>
    [
        Len.Meters(5),
        6 |> Len.Meters(),
        widen(.Meters(7)),
        Len.Pct(50),
        Len.Box{w: 1},
        Len.Box({w: 2}),
        {w: 3} |> Len.Box(),
        Len.Pair((1, 2)),
        Len.Zero,
    ]
end

pub fn each() -> List<Len>
    Iter.map([8, 9], Len.Meters) |> Iter.to_list()
end

fn size(l: Len) -> Int
    case l
        .Meters(n) -> n
        .Pct(n)    -> n
        .Box{w:}   -> w
        _          -> 0
    end
end

pub fn total(ls: List<Len>) -> Int
    Iter.map(ls, size) |> Iter.sum()
end
`
	load := func(t *testing.T, main string) (*Program, error) {
		dir := t.TempDir()
		for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": main} {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		return Load(filepath.Join(dir, "main.nomi"))
	}

	p, err := load(t, `import
    std::io
    lib
    lib.{Meters}
end

enum Mine
    embeds Meters
    Nothing
end

fn main()
    m: Mine = lib.meters(4)
    io.inspect(m)
    io.inspect(lib.all())
    io.inspect(lib.total(lib.all()) + lib.total(lib.each()))
end
`)
	if err != nil {
		t.Fatalf("the type's own file builds it through the enum, and that does not load: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := "<opaque Meters>\n" +
		"[<opaque Meters>, <opaque Meters>, <opaque Meters>, <opaque Pct>, <opaque Box>, <opaque Box>, <opaque Box>, <opaque Pair>, Zero]\n" +
		"91\n"
	if got := out.String(); got != want {
		t.Errorf("output = %q, want %q", got, want)
	}

	forms := []struct{ form, name string }{
		{"Mine.Meters(5)", "Meters"},
		{"5 |> Mine.Meters()", "Meters"},
		{"widen(.Meters(5))", "Meters"},
		{"Iter.map([1, 2], Mine.Meters) |> Iter.to_list()", "Meters"},
		{"Mine.Pct(500)", "Pct"},
		{"500 |> Mine.Pct()", "Pct"},
		{"Mine.Box{w: 1}", "Box"},
		{"Mine.Box({w: 1})", "Box"},
		{"Mine.Pair((1, 2))", "Pair"},
		{"Mine.Pair(1, 2)", "Pair"},
	}
	for _, f := range forms {
		_, err := load(t, "import\n    std::io\n    lib.{Meters, Pct, Box, Pair}\nend\n\n"+
			"enum Mine\n    embeds Meters\n    embeds Pct\n    embeds Box\n    embeds Pair\nend\n\n"+
			"fn widen(m: Mine) -> Mine\n    m\nend\n\n"+
			"fn main()\n    io.inspect(widen)\n    io.inspect("+f.form+")\nend\n")
		if err == nil {
			t.Errorf("`%s` loads, and an opaque type is built only in its own file", f.form)
			continue
		}
		var ds Diagnostics
		if !errors.As(err, &ds) {
			t.Errorf("`%s`: the load failed with %T %v; want diagnostics", f.form, err, err)
			continue
		}
		msg := "constructor of opaque type '" + f.name + "' is private to `lib.nomi` — use an exported constructor function"
		if len(ds) != 1 || ds[0].Line != 19 || ds[0].Message != msg || ds[0].Code != analysis.OpaqueConstructionCode {
			t.Errorf("`%s`: diagnostics = %v, want one at line 19: %q", f.form, ds, msg)
		}
	}
}
