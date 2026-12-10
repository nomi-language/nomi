package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A variant named outside a pattern builds a value (spec §4 *Opaque distinct
// types*): a value of its enum, and for an `embeds` variant a value of the
// type it embeds. Outside an opaque type's file every spelling of the name
// is refused once, at the name, with the construction error.

// opaqueVariantForms checks main, whose body's lines from line 4 on are the
// forms, one per line, against lib, and requires one construction error per
// form, in order, naming want[i] at line 4+i and column cols[i].
func opaqueVariantForms(t *testing.T, lib, head string, forms []string, want []string, cols []int) {
	t.Helper()
	var main strings.Builder
	main.WriteString(head)
	for i, form := range forms {
		fmt.Fprintf(&main, "    v%d = %s\n", i, form)
	}
	main.WriteString("end\n")
	first := strings.Count(head, "\n") + 1
	_, errs := opaqueProject(t, map[string]string{"lib.nomi": lib, "main.nomi": main.String()})
	errs = withoutUnusedBindingErrors(errs)
	if len(errs) != len(forms) {
		msgs := make([]string, len(errs))
		for i, e := range errs {
			msgs[i] = fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message)
		}
		t.Fatalf("%d errors for %d forms, and each form is refused once:\n  %s", len(errs), len(forms), strings.Join(msgs, "\n  "))
	}
	for i, e := range errs {
		msg := "constructor of opaque type '" + want[i] + "' is private to `lib.nomi` — use an exported constructor function"
		if e.Line != first+i || e.Col != cols[i] || e.Message != msg || e.Code != analysis.OpaqueConstructionCode {
			t.Errorf("`%s`: %d:%d %q (%s), want %d:%d %q", forms[i], e.Line, e.Col, e.Message, e.Code, first+i, cols[i], msg)
		}
	}
}

const opaqueEmbedLib = `pub opaque type Meters Int end

pub opaque type Pct Int
    when fn n -> n >= 0 and n <= 100
end

pub opaque struct Box
    w: Int
end

pub opaque type Pair (Int, Int) end

pub opaque type Ids List<Int> end

pub fn meters(n: Int) -> Meters
    Meters(n)
end
`

// An enum that embeds an opaque type builds none of it outside the type's
// file: the call form prefix and piped, qualified and dot-leading, the
// variant as a function value, a struct's literal and record call, a
// tuple's elements and a collection's named literal. A rule the opaque type
// has is reached by none of them.
func TestOpaque_AnEmbeddingEnumBuildsNoOpaqueTypeOutsideItsFile(t *testing.T) {
	head := `import lib.{Meters, Pct, Box, Pair, Ids}

enum Len
    embeds Meters
    embeds Pct
    embeds Box
    embeds Pair
    embeds Ids
    Zero
end

fn take(l: Len) -> Len
    l
end

fn main()
    n = 7
`
	forms := []string{
		"Len.Meters(5)",
		"5 |> Len.Meters()",
		"take(.Meters(5))",
		"take(5 |> .Meters())",
		"Iter.map([1, 2], Len.Meters)",
		"Len.Pct(500)",
		"Len.Pct(n)",
		"n |> Len.Pct()",
		"Len.Box{w: 1}",
		"Len.Box({w: 1})",
		"{w: 1} |> Len.Box()",
		"take(.Box{w: 2})",
		"take(.Box({w: 2}))",
		"Len.Pair(1, 2)",
		"Len.Pair((1, 2))",
		"Len.Ids([1, 2])",
		"Len.Ids[1, 2]",
	}
	want := []string{"Meters", "Meters", "Meters", "Meters", "Meters", "Pct", "Pct", "Pct", "Box", "Box", "Box", "Box", "Box", "Pair", "Pair", "Ids", "Ids"}
	// Each form is `    vN = <form>`: the name's column is where it starts
	// in the form, past the 9 or 10 characters before it.
	cols := make([]int, len(forms))
	for i, form := range forms {
		at := strings.Index(form, "Len.")
		if at >= 0 && !strings.HasPrefix(form[at:], "Len.Ids[") {
			at += len("Len.")
		} else if at < 0 {
			at = strings.Index(form, ".")
		}
		cols[i] = len(fmt.Sprintf("    v%d = ", i)) + at + 1
	}
	opaqueVariantForms(t, opaqueEmbedLib, head, forms, want, cols)
}

// The same forms build the type in its own file, and a value the file's
// constructor built widens into the enum anywhere.
func TestOpaque_AnEmbeddingEnumBuildsAnOpaqueTypeInItsFile(t *testing.T) {
	_, errs := opaqueProject(t, map[string]string{
		"lib.nomi": opaqueEmbedLib + `
pub enum Len
    embeds Meters
    embeds Pct
    embeds Box
    embeds Pair
    embeds Ids
    Zero
end

fn take(l: Len) -> Len
    l
end

pub fn all() -> List<Len>
    [
        Len.Meters(5),
        5 |> Len.Meters(),
        take(.Meters(5)),
        Len.Pct(50),
        Len.Box{w: 1},
        Len.Box({w: 1}),
        {w: 1} |> Len.Box(),
        take(.Box{w: 2}),
        Len.Pair((1, 2)),
        Len.Ids([1, 2]),
        Len.Ids[1, 2],
    ]
end

pub fn each() -> List<Len>
    Iter.map([1, 2], Len.Meters) |> Iter.to_list()
end
`,
		"main.nomi": `import lib.{Meters, meters, all, each}

enum Mine
    embeds Meters
    Nothing
end

fn main()
    m: Mine = meters(4)
    dbg (m, all(), each())
end
`,
	})
	if errs = withoutUnusedBindingErrors(errs); len(errs) > 0 {
		t.Fatalf("an opaque type's file builds it through an enum that embeds it, and a built value widens anywhere; got %v", errs)
	}
}

// Every spelling of an opaque enum's variant is construction outside the
// enum's file: bare, called, piped, dot-leading where the enum is
// expected, as a function value, and in front of a struct or collection
// literal.
func TestOpaque_EveryVariantSpellingIsConstruction(t *testing.T) {
	const lib = `pub opaque enum Status
    Active
    Wrap(Int)
    Rec{w: Int}
    Items(List<Int>)
    Path(Vector<Int>)
    Kv(Map<String, Int>)
end

pub fn active() -> Status
    Status.Active
end
`
	head := `import lib.{Status}

fn take(s: Status) -> Status
    s
end

fn main()
`
	forms := []string{
		"Status.Active",
		"Status.Wrap(1)",
		"1 |> Status.Wrap()",
		"take(.Active)",
		"take(.Wrap(2))",
		"take(2 |> .Wrap())",
		"Iter.map([1, 2], Status.Wrap)",
		"Status.Rec{w: 1}",
		"Status.Rec({w: 1})",
		"{w: 1} |> Status.Rec()",
		"take(.Rec{w: 1})",
		"Status.Items[1, 2]",
		"Status.Path[1, 2]",
		`Status.Kv{"a" => 1}`,
		"take(.Items[1])",
	}
	want := make([]string, len(forms))
	cols := make([]int, len(forms))
	for i, form := range forms {
		want[i] = "Status"
		at := strings.Index(form, "Status.")
		switch {
		case at < 0:
			at = strings.Index(form, ".")
		case strings.ContainsAny(form[at:], "[="):
			// a collection literal is refused at its head's start
		default:
			at += len("Status.")
		}
		cols[i] = len(fmt.Sprintf("    v%d = ", i)) + at + 1
	}
	opaqueVariantForms(t, lib, head, forms, want, cols)
}
