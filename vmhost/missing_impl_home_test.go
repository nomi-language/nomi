package vmhost

import (
	"bytes"
	"context"
	"errors"
	"io"
	"slices"
	"strings"
	"testing"
)

// The help for a missing impl says where its fix goes: a derive on a type
// another file of the package declares names that file, and a type another
// package declares is offered no derive, since its declaration is not the
// reader's. What each help names compiles and runs.

const implHomeUses = `fn show<T>(x: T) -> String where T: Display
    Display.to_string(x)
end

fn main()
    l = Label{text: "a"}
    dbg show(l)
    dbg "${l}"
    dbg l < l
end
`

func implHomeHelps(t *testing.T, program string) map[string]string {
	t.Helper()
	entry, err := writeInput(t.TempDir(), program)
	if err != nil {
		t.Fatal(err)
	}
	_, err = Load(entry, WithOutput(io.Discard), WithErrorOutput(io.Discard))
	if err == nil {
		t.Fatal("the program loads; want its missing impls reported")
	}
	var ds Diagnostics
	if !errors.As(err, &ds) {
		t.Fatalf("the load failed with %T %v; want diagnostics", err, err)
	}
	helps := map[string]string{}
	for _, d := range ds {
		helps[d.Message] = strings.Join(d.Hints, "\n")
	}
	if len(ds) != 3 || len(helps) != 3 {
		t.Fatalf("diagnostics = %v, want the three missing impls", ds)
	}
	return helps
}

func TestMissingImplHelp_ATypeInAnotherFileOfThePackage(t *testing.T) {
	const lib = "pub struct Label\n    text: String\nend\n"
	helps := implHomeHelps(t, "// FILE: main.nomi\nimport lib.Label\n\n"+implHomeUses+"// FILE: lib.nomi\n"+lib)
	for msg, want := range map[string]string{
		"Label does not implement Display (required by `where T: Display`)":        "add `derive Display` to `Label` in `lib.nomi` or write an `impl Display for Label` block with `fn to_string(value: Label) -> String`",
		"no impl of `Display` for `Label` (required to interpolate it)":            "add `derive Display` to `Label` in `lib.nomi` or write an `impl Display for Label` block",
		"no impl of `Comparable` for `Label` (required via ordering operator `<`)": "add `derive Comparable` to `Label` in `lib.nomi` or write an `impl Comparable for Label` block",
	} {
		if got, ok := helps[msg]; !ok || !slices.Contains(strings.Split(got, "\n"), want) {
			t.Errorf("%q has the help %q, want %q", msg, got, want)
		}
	}

	// The derives the help names, written in the file it names.
	const derived = "pub struct Label\n    text: String\nend\n\nderive Display for Label\n\nderive Comparable for Label\n"
	entry, err := writeInput(t.TempDir(), "// FILE: main.nomi\nimport lib.Label\n\n"+implHomeUses+"// FILE: lib.nomi\n"+derived)
	if err != nil {
		t.Fatal(err)
	}
	p, err := Load(entry, WithOutput(io.Discard), WithErrorOutput(io.Discard))
	if err != nil {
		t.Fatalf("the front end rejects the derives the help names: %v", err)
	}
	var out bytes.Buffer
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v\n%s", err, out.String())
	}
	if !strings.Contains(out.String(), "l < l = False") {
		t.Errorf("output:\n%s", out.String())
	}
}

func TestMissingImplHelp_ATypeOfAnotherPackage(t *testing.T) {
	const manifests = `// FILE: app/nomi.toml
[package]
name = "app"
entry_points = ["main"]

[dependencies]
shapes = { dir = "../shapes" }
// FILE: shapes/nomi.toml
[package]
name = "shapes"
// FILE: shapes/shapes.nomi
pub struct Label
    text: String
end
`
	helps := implHomeHelps(t, "// FILE: app/main.nomi\nimport shapes.Label\n\n"+implHomeUses+manifests)
	for msg, want := range map[string]string{
		"Label does not implement Display (required by `where T: Display`)":        "only package `shapes` can implement `Display` for `Label`; wrap it in a type of your own that implements `Display`",
		"no impl of `Display` for `Label` (required to interpolate it)":            "only package `shapes` can implement `Display` for `Label`; wrap it in a type of your own that implements `Display`",
		"no impl of `Comparable` for `Label` (required via ordering operator `<`)": "only package `shapes` can implement `Comparable` for `Label`; wrap it in a type of your own that implements `Comparable`",
	} {
		got, ok := helps[msg]
		if !ok || !slices.Contains(strings.Split(got, "\n"), want) {
			t.Errorf("%q has the help %q, want %q", msg, got, want)
		}
		if strings.Contains(got, "derive") {
			t.Errorf("%q is helped with a derive on a type the package cannot edit: %q", msg, got)
		}
	}

	// The wrapper the help names: a type of the package's own.
	const wrapped = `// FILE: app/main.nomi
import shapes.Label

type Tag Label

impl Display for Tag
    fn to_string(value: Tag) -> String
        Tag(l) = value
        l.text
    end
end

fn show<T>(x: T) -> String where T: Display
    Display.to_string(x)
end

fn main()
    t = Tag(Label{text: "a"})
    dbg show(t)
    dbg "${t}"
end
`
	entry, err := writeInput(t.TempDir(), wrapped+manifests)
	if err != nil {
		t.Fatal(err)
	}
	p, err := Load(entry, WithOutput(io.Discard), WithErrorOutput(io.Discard))
	if err != nil {
		t.Fatalf("the front end rejects the wrapper the help names: %v", err)
	}
	var out bytes.Buffer
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v\n%s", err, out.String())
	}
	if want := "dbg line 18: show(t) = \"a\"\ndbg line 19: \"${t}\" = \"a\"\n"; out.String() != want {
		t.Errorf("output:\n%s\nwant:\n%s", out.String(), want)
	}
}
