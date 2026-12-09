package vmhost

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// A pattern over an enum that embeds an opaque type reads the type's inside
// only in the type's file (spec §4 *Opaque distinct types*). Outside it, a
// pattern that tests the variant alone runs, the subject narrows to the
// embedded type, and each pattern that reads the inside is the
// destructuring error.
func TestOpaque_APatternReadsAnEmbeddedOpaqueTypeOnlyInItsFile(t *testing.T) {
	const lib = `pub opaque type Meters Int end

pub opaque struct Box
    w: Int
    h: Int
end

pub opaque type Ids List<Int> end

pub enum Own
    embeds Meters
    embeds Box
    embeds Ids
end

pub fn meters(n: Int) -> Meters
    Meters(n)
end

pub fn box(w: Int, h: Int) -> Box
    Box{w:, h:}
end

pub fn ids(xs: List<Int>) -> Ids
    Ids(xs)
end

pub fn inside(o: Own) -> Int
    case o
        .Meters(n)   -> n
        .Box{w:, h:} -> w * h
        .Ids[x, ..]  -> x
        .Ids[]       -> 0
    end
end
`
	const head = "import\n    std::io\n    lib.{self, Box, Ids, Meters}\nend\n\n" +
		"enum Len\n    embeds Meters\n    embeds Box\n    embeds Ids\n    Zero\nend\n\n"
	load := func(t *testing.T, body string) (*Program, error) {
		dir := t.TempDir()
		for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": head + body} {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		return Load(filepath.Join(dir, "main.nomi"))
	}
	p, err := load(t, `fn kind(l: Len) -> String
    case l
        .Meters(_) -> "meters"
        .Box{}     -> "box"
        .Ids(_)    -> "ids"
        .Zero      -> "zero"
    end
end

fn whole(l: Len) -> Option<Box>
    case l
        .Box(b) -> Some(b)
        _       -> None
    end
end

fn narrowed(value: Len) -> Meters
    case value
        .Meters(_) -> value
        _          -> lib.meters(0)
    end
end

fn main()
    io.inspect([kind(lib.meters(5)), kind(lib.box(2, 3)), kind(lib.ids([7])), kind(Len.Zero)])
    io.inspect(whole(lib.box(2, 3)))
    io.inspect(narrowed(lib.meters(4)) == lib.meters(4))
    io.inspect([lib.inside(lib.meters(6)), lib.inside(lib.box(2, 3)), lib.inside(lib.ids([7]))])
end
`)
	if err != nil {
		t.Fatalf("patterns that read nothing of the opaque types do not load: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := "[\"meters\", \"box\", \"ids\", \"zero\"]\nSome(<opaque Box>)\nTrue\n[6, 6, 7]\n"
	if got := out.String(); got != want {
		t.Errorf("output = %q, want %q", got, want)
	}

	for _, f := range []struct{ arm, name string }{
		{".Meters(n) -> n", "Meters"},
		{"Len.Meters(n) -> n", "Meters"},
		{".Box{w:} -> w", "Box"},
		{".Box({w:, h:}) -> w + h", "Box"},
		{".Ids[x, ..] -> x", "Ids"},
		{".Ids(xs) -> List.length(xs)", "Ids"},
	} {
		_, err := load(t, "fn read(l: Len) -> Int\n    case l\n        "+f.arm+"\n        _ -> 0\n    end\nend\n\n"+
			"fn main()\n    io.inspect(read(lib.meters(1)))\nend\n")
		if err == nil {
			t.Errorf("`%s` loads, and it reads inside an opaque type outside its file", f.arm)
			continue
		}
		var ds Diagnostics
		if !errors.As(err, &ds) {
			t.Errorf("`%s`: the load failed with %T %v; want diagnostics", f.arm, err, err)
			continue
		}
		msg := "cannot destructure opaque type '" + f.name + "' outside `lib.nomi`"
		if len(ds) != 1 || ds[0].Line != 15 || ds[0].Message != msg {
			t.Errorf("`%s`: diagnostics = %v, want one at line 15: %q", f.arm, ds, msg)
		}
	}
}
