package vmhost

import (
	"errors"
	"os"
	"path/filepath"
	"slices"
	"testing"
)

// The help of a mismatch names only forms the file can write. A type that
// is opaque outside its file is built there alone, so the help for a value
// that is no such type, and for a type built from one, points at the
// functions that file exports, never at the type's call form or its
// `try_from`. A type the file may build keeps the help that names them.
func TestOpaque_AMismatchHelpNamesOnlyFormsTheFileCanWrite(t *testing.T) {
	const lib = `pub opaque type Secret Int

pub opaque type Email String when fn s -> String.contains(s, "@")

pub type Open Int

pub fn secret(n: Int) -> Secret
    Secret(n)
end
`
	const decls = `import lib

type Mine lib.Secret when fn s -> s == s

subtype Few lib.Secret when fn s -> s == s

type Ours lib.Open when fn s -> s == s

subtype Some1 lib.Open when fn s -> s == s

`
	for _, tc := range []struct{ name, body, want, help string }{
		{"a type with a rule over an opaque type, the call form", "    dbg Mine(5)\n", "type mismatch: expected Mine, got Int",
			"Mine is built from a Secret, which is opaque outside `lib.nomi`: get a Secret from a function that file exports, and check it with `Mine.try_from(...)`"},
		{"a type with a rule over an opaque type, an annotation", "    m: Mine = 5\n    dbg m\n", "type mismatch: expected Mine, got Int",
			"Mine is built from a Secret, which is opaque outside `lib.nomi`: get a Secret from a function that file exports, and check it with `Mine.try_from(...)`"},
		{"a subtype of an opaque type, the call form", "    dbg Few(5)\n", "type mismatch: expected Few, got Int",
			"Few is a subtype of Secret, which is opaque outside `lib.nomi`: get a Secret from a function that file exports, and check it with `Few.try_from(...)`"},
		{"a subtype of an opaque type, an annotation", "    f: Few = 5\n    dbg f\n", "type mismatch: expected Few, got Int",
			"Few is a subtype of Secret, which is opaque outside `lib.nomi`: get a Secret from a function that file exports, and check it with `Few.try_from(...)`"},
		{"an opaque type with a rule", "    s = \"a@b\"\n    e: lib.Email = String.trim(s)\n    dbg e\n", "type mismatch: expected Email, got String",
			"Email is opaque outside `lib.nomi`: build one with a function that file exports"},
		{"a type with a rule over a type the file builds", "    dbg Ours(5)\n", "type mismatch: expected Ours, got Int",
			"Ours is built from an Open, so its call form takes Open's literal: write `Ours(Open(...))`, or check an Open with `Ours.try_from(...)`"},
		{"a subtype of a type the file builds", "    o: Some1 = 5\n    dbg o\n", "type mismatch: expected Some1, got Int",
			"Some1 is a subtype of Open, so its literal is Open's: write `Open(...)`, or check an Open with `Some1.try_from(...)`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": decls + "fn main()\n" + tc.body + "end\n"} {
				if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
					t.Fatal(err)
				}
			}
			_, err := Load(filepath.Join(dir, "main.nomi"))
			if err == nil {
				t.Fatalf("the program loads; want %q", tc.want)
			}
			var ds Diagnostics
			if !errors.As(err, &ds) {
				t.Fatalf("the load failed with %T %v; want diagnostics", err, err)
			}
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Fatalf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
			if !slices.Contains(ds[0].Hints, tc.help) {
				t.Errorf("help = %q, want %q", ds[0].Hints, tc.help)
			}
		})
	}
	// What the help names works: a Secret a function of its file returns
	// is checked by the type's `try_from`.
	dir := t.TempDir()
	for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": decls + "fn main()\n    dbg Mine.try_from(lib.secret(5)) is Some(_)\n    dbg Few.try_from(lib.secret(5)) is Some(_)\nend\n"} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if _, err := Load(filepath.Join(dir, "main.nomi")); err != nil {
		t.Fatalf("the form the help names does not load: %v", err)
	}
}
