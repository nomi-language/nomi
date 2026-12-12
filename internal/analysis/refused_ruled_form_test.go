package analysis_test

import (
	"strings"
	"testing"
)

// A refused construction of an opaque type with a rule is its form's one
// error, as one of an opaque type with none is, and it records no literal:
// the form builds nothing, so no rule is checked on it and no check call of
// the type's `option_from`, which is refused too, stands at the literal.

const refusedRuledLib = `pub opaque type Percent Int
    when fn n -> n <= 100
end

pub opaque type Meters Int end

pub opaque struct Span
    low:  Int
    high: Int
    when fn span -> span.low <= span.high
end

pub enum Amount
    embeds Percent
    embeds Span
end

pub fn percent() -> Percent
    Percent(5)
end
`

func TestOpaque_ARefusedConstructionOfATypeWithARuleRecordsNothing(t *testing.T) {
	for _, tc := range []struct{ form, opaque string }{
		{"Percent(150)", "Percent"},
		{"Percent(5)", "Percent"},
		{"Percent(n)", "Percent"},
		{"150 |> Percent()", "Percent"},
		{"n |> Percent()", "Percent"},
		{"Iter.map([n], &Percent(&1))", "Percent"},
		{"Iter.map([n], Percent)", "Percent"},
		{"Iter.map([n], &Meters(&1))", "Meters"},
		{"Amount.Percent(150)", "Percent"},
		{"150 |> Amount.Percent()", "Percent"},
		{"Span{low: 3, high: 1}", "Span"},
		{"Span{low: 1, high: 3}", "Span"},
		{"Span{low: n, high: 1}", "Span"},
		{"Span({low: 3, high: 1})", "Span"},
		{"Amount.Span{low: 3, high: 1}", "Span"},
		{"Amount.Span({low: 3, high: 1})", "Span"},
	} {
		t.Run(tc.form, func(t *testing.T) {
			// The file imports the one name the form writes.
			name := tc.opaque
			if strings.Contains(tc.form, "Amount.") {
				name = "Amount"
			}
			fa, errs := opaqueProject(t, map[string]string{
				"lib.nomi":  refusedRuledLib,
				"main.nomi": "import lib." + name + "\n\nfn f(n: Int)\n    _a = " + tc.form + "\nend\n",
			})
			errs = withoutUnusedBindingErrors(errs)
			want := "constructor of opaque type '" + tc.opaque + "' is private to `lib.nomi`"
			if len(errs) == 0 {
				t.Fatalf("the checker admits `%s` outside the type's file; want %q", tc.form, want)
			}
			if len(errs) != 1 || !strings.HasPrefix(errs[0].Message, want) {
				t.Fatalf("`%s`: errors %v, want the one refusal %q", tc.form, errs, want)
			}
			if got := recordedChecks(fa); len(got) != 0 {
				t.Errorf("`%s` records %q, want no literal: the form builds nothing", tc.form, got)
			}
		})
	}
}
