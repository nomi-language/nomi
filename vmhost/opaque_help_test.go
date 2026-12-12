package vmhost

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

// The help of a mismatch names only forms the file can write. A type that
// is opaque outside its file is built there alone, so the help for a value
// that is no such type, and for a type built from one, points at the
// functions that file exports, never at the type's call form or its
// `option_from`. A type the file may build keeps the help that names them.
func TestOpaque_AMismatchHelpNamesOnlyFormsTheFileCanWrite(t *testing.T) {
	const lib = `pub opaque type Secret Int end

pub opaque type Email String
    when fn s -> String.contains?(s, "@")
end

pub type Open Int end

pub fn secret(n: Int) -> Secret
    Secret(n)
end
`
	const decls = `import lib

type Mine lib.Secret
    when fn s -> s == s
end

subtype Few lib.Secret
    when fn s -> s == s
end

type Ours lib.Open
    when fn s -> s == s
end

subtype Some1 lib.Open
    when fn s -> s == s
end

`
	for _, tc := range []struct{ name, body, want, help string }{
		{"a type with a rule over an opaque type, the call form", "    dbg Mine(5)\n", "type mismatch: expected Mine, got Int",
			"Mine is built from a Secret, which is opaque outside `lib.nomi`: get a Secret from a function that file exports, and check it with `Mine.option_from(...)`"},
		{"a type with a rule over an opaque type, an annotation", "    m: Mine = 5\n    dbg m\n", "type mismatch: expected Mine, got Int",
			"Mine is built from a Secret, which is opaque outside `lib.nomi`: get a Secret from a function that file exports, and check it with `Mine.option_from(...)`"},
		{"a subtype of an opaque type, the call form", "    dbg Few(5)\n", "type mismatch: expected Few, got Int",
			"Few is a subtype of Secret, which is opaque outside `lib.nomi`: get a Secret from a function that file exports, and check it with `Few.option_from(...)`"},
		{"a subtype of an opaque type, an annotation", "    f: Few = 5\n    dbg f\n", "type mismatch: expected Few, got Int",
			"Few is a subtype of Secret, which is opaque outside `lib.nomi`: get a Secret from a function that file exports, and check it with `Few.option_from(...)`"},
		{"an opaque type with a rule", "    s = \"a@b\"\n    e: lib.Email = String.trim(s)\n    dbg e\n", "type mismatch: expected Email, got String",
			"Email is opaque outside `lib.nomi`: build one with a function that file exports"},
		{"a type with a rule over a type the file builds", "    dbg Ours(5)\n", "type mismatch: expected Ours, got Int",
			"Ours is built from an Open, so its call form takes Open's literal: write `Ours(Open(...))`, or check an Open with `Ours.option_from(...)`"},
		{"a subtype of a type the file builds", "    o: Some1 = 5\n    dbg o\n", "type mismatch: expected Some1, got Int",
			"Some1 is a subtype of Open, so its literal is Open's: write `Open(...)`, or check an Open with `Some1.option_from(...)`"},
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
	// is checked by the type's `option_from`.
	dir := t.TempDir()
	for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": decls + "fn main()\n    dbg Mine.option_from(lib.secret(5)) is Some(_)\n    dbg Few.option_from(lib.secret(5)) is Some(_)\nend\n"} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if _, err := Load(filepath.Join(dir, "main.nomi")); err != nil {
		t.Fatalf("the form the help names does not load: %v", err)
	}
}

// Every help that says how to build a value asks who may build it: a struct
// literal headed by a type that is no struct, a type named as a value, and
// a value of an opaque type where a type built from it is expected. The
// form each help names runs.
func TestOpaque_AHelpThatNamesAConstructionAsksWhoMayBuild(t *testing.T) {
	const lib = `pub opaque type Secret Int end

pub opaque enum Status
    Active
end

pub fn secret(n: Int) -> Secret
    Secret(n)
end
`
	const decls = `import lib
import lib.{Secret, Status}

type Mine Secret
    when fn s -> s == s
end

subtype Few Secret
    when fn s -> s == s
end

fn count(statuses: List<Status>) -> Int
    List.length(statuses)
end

`
	load := func(t *testing.T, body string) error {
		t.Helper()
		dir := t.TempDir()
		for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": decls + "fn main()\n    s = lib.secret(5)\n" + body + "    dbg s == s\n    dbg count([])\nend\n"} {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		p, err := Load(filepath.Join(dir, "main.nomi"))
		if err != nil {
			return err
		}
		var out strings.Builder
		return p.Run(context.Background(), &out, nil, false)
	}
	const opaque = " is opaque outside `lib.nomi`: build one with a function that file exports"
	for _, tc := range []struct{ name, body, want, help string }{
		{"a struct literal headed by an opaque type", "    dbg Secret{value: 1}\n",
			"`Secret` is a distinct type, not a struct, so a struct literal cannot build it", "Secret" + opaque},
		{"a struct literal headed by an opaque enum", "    dbg Status{code: 1}\n",
			"`Status` is an enum, not a struct, so a struct literal cannot build it", "Status" + opaque},
		{"a struct literal headed by a subtype of an opaque type", "    dbg Few{value: 1}\n",
			"`Few` is a subtype of Secret, not a struct, so a struct literal cannot build it",
			"Few is a subtype of Secret, which is opaque outside `lib.nomi`: get a Secret from a function that file exports, and check it with `Few.option_from(...)`"},
		{"a struct literal headed by a type built from an opaque type", "    dbg Mine{value: 1}\n",
			"`Mine` is a distinct type, not a struct, so a struct literal cannot build it",
			"Mine is built from a Secret, which is opaque outside `lib.nomi`: get a Secret from a function that file exports, and check it with `Mine.option_from(...)`"},
		{"a value of the opaque type where a type built from it is expected", "    m: Mine = s\n    dbg m\n",
			"type mismatch: expected Mine, got Secret",
			"Mine is built from a Secret, which is opaque outside `lib.nomi`: get a Secret from a function that file exports, and check it with `Mine.option_from(...)`"},
		{"an opaque enum called", "    dbg Status(1)\n", "`Status` is a type, not a function", "Status" + opaque},
	} {
		t.Run(tc.name, func(t *testing.T) {
			err := load(t, tc.body)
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
	if err := load(t, "    dbg Mine.option_from(s) is Some(_)\n    dbg Few.option_from(s) is Some(_)\n"); err != nil {
		t.Fatalf("the forms the helps name do not run: %v", err)
	}
}
