package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A construction of an opaque type outside its file is refused, and the
// refusal is the one error for that form: nothing is said of the arguments
// it has or lacks, the fields it writes or leaves out, or the type its
// position expected. An operand with an error of its own still reports it.

const refusedFormLib = `pub opaque type Meters Int end

pub opaque type Date (Int, Int) end

pub opaque type Tagged<T> List<T> end

pub struct Inner
    n: Int
end

pub opaque enum Status
    Active
    Boxed(Int)
    Rec{n: Int}
    embeds Inner
end

pub opaque struct Span
    low: Int
    high: Int
end

pub fn meters(n: Int) -> Meters
    Meters(n)
end
`

func TestOpaque_ARefusedConstructionIsItsFormsOneError(t *testing.T) {
	const head = "import lib.{Meters, Date, Status, Span, Tagged}\n\nfn f(n: Int, s: String)\n"
	cases := []struct{ form, at, want string }{
		// The call form: its arity and its argument.
		{"Meters()", "Meters", "Meters"},
		{"Meters(1, 2)", "Meters", "Meters"},
		{"Meters(s)", "Meters", "Meters"},
		{"Meters(n: 1)", "Meters", "Meters"},
		{"Date(1)", "Date", "Date"},
		{"Date(1, 2, 3)", "Date", "Date"},
		{"Date(s, 1)", "Date", "Date"},
		{"Tagged([s], 2)", "Tagged", "Tagged"},
		// Piped.
		{"s |> Meters()", "Meters", "Meters"},
		{"n |> Meters(2)", "Meters", "Meters"},
		// A variant of an opaque enum.
		{"Status.Boxed(s)", "Boxed", "Status"},
		{"Status.Boxed()", "Boxed", "Status"},
		{"Status.Boxed(1, 2)", "Boxed", "Status"},
		{"Status.Active(1)", "Active", "Status"},
		{"s |> Status.Boxed()", "Boxed", "Status"},
		{"Status.Rec{n: s}", "Rec", "Status"},
		{"Status.Rec{}", "Rec", "Status"},
		{"Status.Rec(1)", "Rec", "Status"},
		{"Status.Inner{n: s}", "Inner", "Status"},
		{"Status.Inner(1)", "Inner", "Status"},
		// A struct's literal and call form.
		{"Span{low: 1}", "Span", "Span"},
		{"Span{low: s, high: 1}", "Span", "Span"},
		{"Span{lo: 1, high: 2}", "Span", "Span"},
		{"Span(1)", "Span", "Span"},
		{"Span({low: 1})", "Span", "Span"},
		{"{low: s} |> Span()", "Span", "Span"},
		// A named literal.
		{"Tagged[s, 1]", "Tagged", "Tagged"},
	}
	forms, want, cols := make([]string, len(cases)), make([]string, len(cases)), make([]int, len(cases))
	for i, tc := range cases {
		forms[i], want[i] = tc.form, tc.want
		cols[i] = len(fmt.Sprintf("    v%d = ", i)) + strings.Index(tc.form, tc.at) + 1
	}
	opaqueVariantForms(t, refusedFormLib, head, forms, want, cols)
}

// The refused form has no type, so the position that holds it reports no
// mismatch, and an operand's own error is kept beside the refusal.
func TestOpaque_ARefusedConstructionHasNoTypeAndItsOperandsAreChecked(t *testing.T) {
	const refusal = "constructor of opaque type '%s' is private to `lib.nomi` — use an exported constructor function"
	for _, tc := range []struct {
		name, body string
		want       []string
	}{
		{"an annotation of another type", "    _a: Int = Meters(1)\n", []string{fmt.Sprintf(refusal, "Meters")}},
		{"an annotation of another type, a struct literal", "    _a: Int = Span{low: 1, high: 2}\n", []string{fmt.Sprintf(refusal, "Span")}},
		{"an argument of another type", "    _a = String.length(Meters(1))\n", []string{fmt.Sprintf(refusal, "Meters")}},
		{"an operand that is not bound", "    _a = Meters(nope)\n", []string{fmt.Sprintf(refusal, "Meters"), "undefined variable 'nope'"}},
		{"a field's value that is not bound", "    _a = Span{low: nope, high: 1}\n", []string{fmt.Sprintf(refusal, "Span"), "undefined variable 'nope'"}},
		{"an operand that is itself refused", "    _a = Span{low: Meters(1, 2), high: 1}\n", []string{fmt.Sprintf(refusal, "Span"), fmt.Sprintf(refusal, "Meters")}},
		{"a piped value that is not bound", "    _a = nope |> Meters()\n", []string{"undefined variable 'nope'", fmt.Sprintf(refusal, "Meters")}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var names []string
			for _, name := range []string{"Meters", "Span"} {
				if strings.Contains(tc.body, name) {
					names = append(names, name)
				}
			}
			_, errs := opaqueProject(t, map[string]string{
				"lib.nomi":  refusedFormLib,
				"main.nomi": "import lib.{" + strings.Join(names, ", ") + "}\n\nfn main()\n" + tc.body + "end\n",
			})
			var got []string
			for _, e := range withoutUnusedBindingErrors(errs) {
				got = append(got, e.Message)
			}
			if len(got) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if strings.Join(got, "\n") != strings.Join(tc.want, "\n") {
				t.Fatalf("errors:\n  %s\nwant:\n  %s", strings.Join(got, "\n  "), strings.Join(tc.want, "\n  "))
			}
		})
	}
}

// Inside the type's file every one of those forms is judged as before: the
// refusal alone ends a form's check.
func TestOpaque_AFormTheFileMayWriteIsStillJudged(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"no argument", "    _a = Meters()\n", "Meters wraps Int, so Meters(...) takes one argument, an Int; got 0"},
		{"an argument of another type", "    _a = Meters(\"x\")\n", "Meters wraps Int, so Meters(...) takes an Int; got String"},
		{"a field left out", "    _a = Span{low: 1}\n", "missing field 'high' of Span"},
		{"a position of another type", "    _a: Int = Meters(1)\n", "type mismatch: expected Int, got Meters"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := opaqueProject(t, map[string]string{"main.nomi": refusedFormLib + "\nfn main()\n" + tc.body + "end\n"})
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want || errs[0].Code == analysis.OpaqueConstructionCode {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
}
