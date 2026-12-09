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

type Tag Label end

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

// Who may write a missing impl is the orphan rule's answer (spec §12
// *Foreign Types*), the same at a bound and at a demand settled once every
// file is checked: the package itself for an interface it declares, whatever
// the type; the interface's package for a std type; the type's package under
// its own or std's interface; and either package when two dependencies each
// declare one. The impl the first help names compiles and runs.
func TestMissingImplHelp_WhoMayWriteTheImpl(t *testing.T) {
	const manifests = `// FILE: app/nomi.toml
[package]
name = "app"
entry_points = ["main"]

[dependencies]
shapes = { dir = "../shapes" }
fmtlib = { dir = "../fmtlib" }
// FILE: shapes/nomi.toml
[package]
name = "shapes"
// FILE: shapes/shapes.nomi
pub struct Label
    text: String
end

pub interface Named
    fn name(value: self) -> String
end
// FILE: fmtlib/nomi.toml
[package]
name = "fmtlib"
// FILE: fmtlib/fmtlib.nomi
pub interface Pretty
    fn pretty(value: self) -> String
end
`
	const head = `// FILE: app/main.nomi
import
    fmtlib.Pretty
    shapes.{Label, Named}
    std::duration.Duration
end

interface Show
    fn show(value: self) -> String
end

fn shown<T>(x: T) -> String where T: Show
    Show.show(x)
end

fn pretty<T>(x: T) -> String where T: Pretty
    Pretty.pretty(x)
end

fn named<T>(x: T) -> String where T: Named
    Named.name(x)
end

`
	const uses = `fn main()
    l = Label{text: "a"}
    d = Duration"15m"
    dbg shown(d)
    dbg Show.show(d)
    dbg pretty(d)
    dbg Pretty.pretty(d)
    dbg named(l)
    dbg Named.name(l)
    dbg pretty(l)
    dbg Pretty.pretty(l)
end
`
	entry, err := writeInput(t.TempDir(), head+uses+manifests)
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
	const wrap = "; wrap it in a type of your own that implements "
	want := map[string]string{
		"Duration does not implement Show (required by `where T: Show`)":            "write an `impl Show for Duration` block with `fn show(value: Duration) -> String`",
		"no impl of `Show` for `Duration` (required by the call `Show.show`)":       "write an `impl Show for Duration` block",
		"Duration does not implement Pretty (required by `where T: Pretty`)":        "only package `fmtlib` can implement `Pretty` for `Duration`" + wrap + "`Pretty`",
		"no impl of `Pretty` for `Duration` (required by the call `Pretty.pretty`)": "only package `fmtlib` can implement `Pretty` for `Duration`" + wrap + "`Pretty`",
		"Label does not implement Named (required by `where T: Named`)":             "only package `shapes` can implement `Named` for `Label`" + wrap + "`Named`",
		"no impl of `Named` for `Label` (required by the call `Named.name`)":        "only package `shapes` can implement `Named` for `Label`" + wrap + "`Named`",
		"Label does not implement Pretty (required by `where T: Pretty`)":           "only package `shapes` or package `fmtlib` can implement `Pretty` for `Label`" + wrap + "`Pretty`",
		"no impl of `Pretty` for `Label` (required by the call `Pretty.pretty`)":    "only package `shapes` or package `fmtlib` can implement `Pretty` for `Label`" + wrap + "`Pretty`",
	}
	if len(ds) != len(want) {
		t.Errorf("%d diagnostics, want %d: %v", len(ds), len(want), ds)
	}
	for _, d := range ds {
		help, ok := want[d.Message]
		if !ok {
			t.Errorf("unexpected diagnostic %q", d.Message)
			continue
		}
		if !slices.Contains(d.Hints, help) {
			t.Errorf("%q has the help %q, want %q", d.Message, d.Hints, help)
		}
		delete(want, d.Message)
	}
	for msg := range want {
		t.Errorf("no diagnostic reads %q", msg)
	}

	// The impl the help names for the package's own interface.
	const fixed = `// FILE: app/main.nomi
import std::duration.Duration

interface Show
    fn show(value: self) -> String
end

impl Show for Duration
    fn show(value: Duration) -> String
        "${Duration.as_minutes(value)}m"
    end
end

fn shown<T>(x: T) -> String where T: Show
    Show.show(x)
end

fn main()
    d = Duration"15m"
    dbg shown(d)
    dbg Show.show(d)
end
`
	entry, err = writeInput(t.TempDir(), fixed+manifests)
	if err != nil {
		t.Fatal(err)
	}
	p, err := Load(entry, WithOutput(io.Discard), WithErrorOutput(io.Discard))
	if err != nil {
		t.Fatalf("the front end rejects the impl the help names: %v", err)
	}
	var out bytes.Buffer
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatalf("run: %v\n%s", err, out.String())
	}
	if got := out.String(); !strings.Contains(got, `shown(d) = "15m"`) || !strings.Contains(got, `Show.show(d) = "15m"`) {
		t.Errorf("output:\n%s", got)
	}
}
