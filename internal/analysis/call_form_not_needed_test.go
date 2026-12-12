package analysis_test

import (
	"slices"
	"testing"
)

// The call form of a `type` with a rule in its chain, and of a validated
// struct, builds a value from a literal (spec §4 *Validated types*). A value
// that is of the type already has nothing to be built from: the error says
// the call is not needed, and names no `option_from`, which takes what the type
// is built from. Through an enum that embeds the type it is the error every
// embedded spelling draws for a value already built (spec §4 *Embedded
// Types*). A subtype is no new type: its call form takes a value of the
// subtype as the position that expects the subtype does.

const notNeededDecls = `type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

type Percent Int
    when fn n -> n <= 100
end

type UserId PositiveInt end

type Short<T> List<T>
    when fn xs -> List.length(xs) < 4
end

subtype Port Int
    when fn port -> port >= 1 and port <= 65535
end

subtype Pair List<Int>
    when fn xs -> List.length(xs) == 2
end

struct Span
    low:  Int
    high: Int
    when fn span -> span.low <= span.high
end

subtype Wide Span
    when fn s -> s.high - s.low > 3
end

enum Amount
    embeds Percent
    embeds Span
end

`

func TestCallForm_AValueAlreadyOfTheTypeIsNotBuiltAgain(t *testing.T) {
	for _, tc := range []struct{ name, sig, form, want, help, own string }{
		{"a validated type", "f: Few", "Few(f)",
			"Few(...) is not needed: `f` is already a Few", "remove `Few(...)` and use `f` as it is", ""},
		{"a validated type, piped", "f: Few", "f |> Few()",
			"Few() is not needed: `f` is already a Few", "remove `|> Few()` and use `f` as it is", ""},
		{"the type's named literal", "", "Few(Few[1])",
			"Few(...) is not needed: `Few[1]` is already a Few", "remove `Few(...)` and use `Few[1]` as it is", "Few: Few"},
		{"the type's call form on a literal", "", "Few(Few([1]))",
			"Few(...) is not needed: `Few([1])` is already a Few", "remove `Few(...)` and use `Few([1])` as it is", "Few: Few"},
		{"the type's named literal, piped", "", "Few[1] |> Few()",
			"Few() is not needed: `Few[1]` is already a Few", "remove `|> Few()` and use `Few[1]` as it is", "Few: Few"},
		{"a type over a subtype", "u: UserId", "UserId(u)",
			"UserId(...) is not needed: `u` is already a UserId", "remove `UserId(...)` and use `u` as it is", ""},
		{"a type over a subtype, piped", "u: UserId", "u |> UserId()",
			"UserId() is not needed: `u` is already a UserId", "remove `|> UserId()` and use `u` as it is", ""},
		{"a generic validated type", "s: Short<String>", "Short(s)",
			"Short(...) is not needed: `s` is already a Short<String>", "remove `Short(...)` and use `s` as it is", ""},
		{"a validated struct", "s: Span", "Span(s)",
			"Span(...) is not needed: `s` is already a Span", "remove `Span(...)` and use `s` as it is", ""},
		{"a validated struct's own literal", "", "Span(Span{low: 1, high: 2})",
			"Span(...) is not needed: `Span{low: 1, high: 2}` is already a Span",
			"remove `Span(...)` and use `Span{low: 1, high: 2}` as it is", "Span: Span"},
		{"through an enum that embeds the type", "p: Percent", "Amount.Percent(p)",
			"Amount.Percent constructs a Percent with Amount.Percent(<Int>); this argument is already a Percent — use it where an Amount is expected and it widens", "", ""},
		{"through an enum, piped", "p: Percent", "p |> Amount.Percent()",
			"Amount.Percent constructs a Percent with Amount.Percent(<Int>); this argument is already a Percent — use it where an Amount is expected and it widens", "", ""},
		{"a validated struct through an enum", "s: Span", "Amount.Span(s)",
			"Amount.Span constructs a Span with Amount.Span{...} or Amount.Span({...}); this argument is already a Span — use it where an Amount is expected and it widens", "", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(notNeededDecls + "fn f(" + tc.sig + ")\n    _a = " + tc.form + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits `%s`; want %q", tc.form, tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("`%s`: errors %v, want the one %q", tc.form, errs, tc.want)
			}
			var want []string
			if tc.help != "" {
				want = []string{tc.help}
			}
			if !slices.Equal(errs[0].Hints, want) {
				t.Errorf("`%s`: help %q, want %q", tc.form, errs[0].Hints, want)
			}
			// The refused call form records nothing of its own: a literal
			// under it keeps the one record its own check made.
			var own []string
			if tc.own != "" {
				own = []string{tc.own}
			}
			if got := recordedChecks(fa); !slices.Equal(got, own) {
				t.Errorf("`%s` records %q, want %q", tc.form, got, own)
			}
		})
	}
}

// A subtype's call form takes a value that is of the subtype already, by
// its type or by a subtype below it, prefix and piped, and records nothing
// to check.
func TestCallForm_ASubtypeTakesAValueAlreadyOfIt(t *testing.T) {
	for _, tc := range []struct{ name, sig, form string }{
		{"a value of the subtype", "p: Port", "Port(p)"},
		{"a value of the subtype, piped", "p: Port", "p |> Port()"},
		{"a subtype of a list", "p: Pair", "Pair(p)"},
		{"a subtype of a validated struct", "w: Wide", "Wide(w)"},
		{"a subtype of a validated struct, piped", "w: Wide", "w |> Wide()"},
		{"a value of a subtype below", "p: PositiveInt", "NonZeroInt(p)"},
		{"what a type over a subtype wraps", "p: PositiveInt", "UserId(p)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(notNeededDecls + "fn f(" + tc.sig + ")\n    _a = " + tc.form + "\nend\n")
			if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
				t.Fatalf("the checker rejects `%s`: %v", tc.form, errs)
			}
			if got := recordedChecks(fa); len(got) != 0 {
				t.Errorf("`%s` records %q, want no literal", tc.form, got)
			}
		})
	}
}
