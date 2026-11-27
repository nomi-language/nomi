package vmhost

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// A construction of an opaque type outside its file is one diagnostic,
// whatever else is wrong with the form: its arguments, its fields, or the
// type its position expected. The function the type's file exports builds
// the value, and the program runs.
func TestOpaque_ARefusedConstructionIsOneDiagnostic(t *testing.T) {
	const lib = `pub opaque type Meters Int

pub opaque type Date (Int, Int)

pub opaque enum Status
    Active
    Boxed(Int)
end

pub opaque struct Span
    low: Int
    high: Int
end

pub fn meters(n: Int) -> Meters
    Meters(n)
end

pub fn span(low: Int, high: Int) -> Span
    Span{low:, high:}
end

pub fn width(s: Span) -> Int
    s.high - s.low
end
`
	load := func(t *testing.T, body string) error {
		t.Helper()
		dir := t.TempDir()
		main := "import lib\n\nfn main()\n" + body + "end\n"
		for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": main} {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		p, err := Load(filepath.Join(dir, "main.nomi"))
		if err != nil {
			return err
		}
		var out strings.Builder
		if err := p.Run(context.Background(), &out, nil, false); err != nil {
			t.Fatal(err)
		}
		if got, want := out.String(), "dbg line 5: m = <opaque Meters>\ndbg line 6: lib.width(lib.span(1, 4)) = 3\n"; got != want {
			t.Errorf("output =\n%s\nwant\n%s", got, want)
		}
		return nil
	}
	if err := load(t, "    m = lib.meters(5)\n    dbg m\n    dbg lib.width(lib.span(1, 4))\n"); err != nil {
		t.Fatalf("the front end rejects the exported constructors: %v", err)
	}
	for _, tc := range []struct{ name, body, ty string }{
		{"a call form with no argument", "    dbg lib.Meters()\n", "Meters"},
		{"a call form with two arguments", "    dbg lib.Meters(1, 2)\n", "Meters"},
		{"a call form over a tuple, given one element", "    dbg lib.Date(1)\n", "Date"},
		{"a variant given a value of another type", "    dbg lib.Status.Boxed(\"x\")\n", "Status"},
		{"a struct literal that leaves a field out", "    dbg lib.Span{low: 1}\n", "Span"},
		{"a value piped into the call form", "    dbg \"x\" |> lib.Meters()\n", "Meters"},
		{"where another type is expected", "    n: Int = lib.Meters(1)\n    dbg n\n", "Meters"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			err := load(t, tc.body)
			if err == nil {
				t.Fatalf("the program loads; want the construction of %s refused", tc.ty)
			}
			var ds Diagnostics
			if !errors.As(err, &ds) {
				t.Fatalf("the load failed with %T %v; want diagnostics", err, err)
			}
			want := "constructor of opaque type '" + tc.ty + "' is private to `lib.nomi` — use an exported constructor function"
			if len(ds) != 1 || ds[0].Message != want {
				t.Fatalf("diagnostics = %v, want one reading %q", ds, want)
			}
		})
	}
}
