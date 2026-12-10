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

// The named literal of an opaque type over a collection is construction
// (spec §4 *Opaque distinct types*): outside the type's file it is refused
// for a list and a map as for a vector and a set, and inside it builds the
// type.
func TestOpaque_ANamedCollectionLiteralIsPrivateToItsFile(t *testing.T) {
	const lib = `pub opaque type Ids List<Int> end

pub opaque type Kvs Map<String, Int> end

pub opaque type Path Vector<Int> end

pub opaque type Tags Set<String> end

pub fn all() -> (Ids, Kvs, Kvs, Path, Tags)
    (Ids[1, 2], Kvs{"a" => 1}, Kvs{}, Path[3], Tags["t"])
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
	_, err := load(t, "import\n    std::io\n    lib.{Ids, Kvs, Path, Tags}\nend\n\nfn main()\n"+
		"    io.inspect(Ids[1, 2])\n    io.inspect(Kvs{\"a\" => 1})\n    io.inspect(Kvs{})\n    io.inspect(Path[3])\n    io.inspect(Tags[\"t\"])\nend\n")
	if err == nil {
		t.Fatal("the program loads, and an opaque type is built only in its own file")
	}
	var ds Diagnostics
	if !errors.As(err, &ds) {
		t.Fatalf("the load failed with %T %v; want diagnostics", err, err)
	}
	want := []string{"Ids", "Kvs", "Kvs", "Path", "Tags"}
	if len(ds) != len(want) {
		t.Fatalf("diagnostics = %v, want %d", ds, len(want))
	}
	for i, name := range want {
		msg := "constructor of opaque type '" + name + "' is private to `lib.nomi` — use an exported constructor function"
		if d := ds[i]; d.Line != 7+i || d.Message != msg || d.Code != analysis.OpaqueConstructionCode {
			t.Errorf("diagnostic %d = line %d: %q (%s), want line %d: %q", i, d.Line, d.Message, d.Code, 7+i, msg)
		}
	}

	p, err := load(t, "import\n    std::io\n    lib\nend\n\nfn main()\n    io.inspect(lib.all())\nend\n")
	if err != nil {
		t.Fatalf("the type's own file builds it, and that does not load: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	if got, want := out.String(), "(<opaque Ids>, <opaque Kvs>, <opaque Kvs>, <opaque Path>, <opaque Tags>)\n"; got != want {
		t.Errorf("output = %q, want %q", got, want)
	}
}
