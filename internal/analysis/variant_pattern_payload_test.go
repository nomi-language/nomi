package analysis_test

import (
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/parser"
)

// A bare variant name as a pattern matches only a variant with no data
// (spec §10 *Variant patterns*). A variant with fields is written with its
// payload, `.Paid{..}` or `.Paid{total:, at:}`, as a positional one is,
// `Some(_)`. These tests hold the rule in each pattern position, and hold
// the diagnostic's code, argument, message and fix.

// Each position reports a variant with fields matched by its name alone,
// with the code and the message, and its fix writes `{..}` after the name,
// which checks.
func TestVariantPatternPayload_ABareVariantWithFieldsIsRejectedInEveryPosition(t *testing.T) {
	const message = "variant Paid carries data; pattern needs an explicit payload (e.g. Paid{..} or Paid{total:, ..})"
	for _, tc := range []struct{ name, fns, body, bare string }{
		{"a case arm", "", "    _ = case pay\n        .Paid -> 1\n        _ -> 0\n    end", ".Paid ->"},
		{"a qualified case arm", "", "    _ = case pay\n        Pay.Paid -> 1\n        _ -> 0\n    end", "Pay.Paid ->"},
		{"an is test", "", "    _ = pay is .Paid", ".Paid\n"},
		{"a pattern if", "", "    if .Paid = pay then\n        _ = 1\n    end", ".Paid ="},
		{"a binding with else", "fn first(pay: Pay) -> Int\n    .Paid = pay else return 0\n    1\nend\n\n",
			"    _ = first(pay)", ".Paid ="},
		{"a nested pattern", "", "    _ = case Some(pay)\n        Some(.Paid) -> 1\n        _ -> 0\n    end", ".Paid)"},
		{"an or-pattern", "", "    _ = case pay\n        .Paid or .Free -> 1\n        _ -> 0\n    end", ".Paid or"},
		{"a subtype rule", "subtype Unpaid Pay\n    when fn p -> not (p is .Paid)\nend\n\n", "", ".Paid)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := partialPatternDecls + tc.fns +
				"fn main()\n    pay = Pay.Paid{total: 3, at: 4}\n    _ = pay\n" + tc.body + "\nend\n"
			_, _, errs := checkSubtypeNodes(src)
			got := variantPayloadErrors(errs)
			if len(got) == 0 {
				t.Fatalf("the checker admits a variant with fields matched by its name alone; errors: %v", errs)
			}
			if len(got) != 1 || got[0].Message != message {
				t.Fatalf("want the one error %q, got %v", message, got)
			}
			if !slices.Equal(got[0].Args, []string{"Paid"}) {
				t.Fatalf("args %q, want [Paid]", got[0].Args)
			}
			if got[0].Fix == nil {
				t.Fatalf("the error has no fix: %v", got[0])
			}
			fixed := parser.ApplyEdits(src, got[0].Fix.Edits)
			name, rest, _ := strings.Cut(tc.bare, "Paid")
			if want := strings.Replace(src, tc.bare, name+"Paid{..}"+rest, 1); fixed != want {
				t.Fatalf("fixed source:\n%s\nwant:\n%s", fixed, want)
			}
			_, _, errs = checkSubtypeNodes(fixed)
			if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
				t.Fatalf("the fixed program does not check: %v\n%s", errs, fixed)
			}
		})
	}
}

// A variant with no data matched by its name alone, and a variant with
// fields matched with its payload, check.
func TestVariantPatternPayload_ABareVariantWithNoDataMatches(t *testing.T) {
	src := partialPatternDecls + `fn main()
    pay = Pay.Free
    a = case pay
        .Free     -> 0
        .Paid{..} -> 1
        Pay.Owed(o) -> o.amount
    end
    b = pay is .Free
    c = pay is Pay.Free
    d = case Some(pay)
        Some(.Free) -> 1
        _           -> 0
    end
    _ = (a, b, c, d)
end
`
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// A positional variant matched by its name alone is the same error, under
// the same code, and its example names the positional form.
func TestVariantPatternPayload_ABarePositionalVariantHasTheCode(t *testing.T) {
	src := "fn main()\n    r: Result<Int, String> = Ok(1)\n    _ = r is Ok\nend\n"
	_, errs := checkSourceWithStdlib(src)
	got := variantPayloadErrors(errs)
	if len(got) == 0 {
		t.Fatalf("the checker admits a bare Ok pattern; errors: %v", errs)
	}
	want := "variant Ok carries data; pattern needs an explicit payload (e.g. Ok(_) or Ok(name))"
	if len(got) != 1 || got[0].Message != want || !slices.Equal(got[0].Args, []string{"Ok"}) {
		t.Fatalf("want the one error %q with args [Ok], got %v", want, got)
	}
}

func variantPayloadErrors(errs []analysis.TypeError) []analysis.TypeError {
	var out []analysis.TypeError
	for _, e := range errs {
		if e.Code == analysis.VariantPatternNeedsPayloadCode {
			out = append(out, e)
		}
	}
	return out
}
