package analysis_test

import (
	"strings"
	"testing"
)

// A type over a tuple takes the tuple or its elements in its call form
// (spec §4 *Distinct Types Over Tuples and Maps*), and an enum that embeds
// it builds it by the same forms (*Embedded Types*): `E.P((1, 2))` and
// `E.P(1, 2)`, for a plain type, a validated type and a type over a subtype
// of a tuple, whose literals are recorded for their rules.
func TestEmbeddedTuple_TheElementsFormIsAccepted(t *testing.T) {
	const decls = `type P (Int, Int) end

type Named (String, Int, Bool) end

type Ordered (Int, Int)
    when fn p -> p.first <= p.second
end

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

type Ends Asc end

enum E
    embeds P
    embeds Named
    embeds Ordered
    embeds Ends
    Nothing
end

fn take(e: E) -> E
    e
end

`
	for _, tc := range []struct {
		name, body string
		recorded   []string
	}{
		{"a plain type's tuple", "    _a = E.P((1, 2))\n", nil},
		{"a plain type's elements", "    _a = E.P(1, 2)\n", nil},
		{"computed elements", "    _a = E.P(n, n + 1)\n", nil},
		{"three elements", "    _a = E.Named(\"a\", 1, True)\n", nil},
		{"a dot-leading variant", "    _a = take(.P(3, 4))\n", nil},
		{"a validated type's elements", "    _a = E.Ordered(1, 2)\n", []string{"Ordered"}},
		{"a type over a subtype's elements", "    _a = E.Ends(1, 2)\n", []string{"Ends"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(decls + "fn main()\n    n = 5\n    _n = n\n" + tc.body + "end\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedLiterals(t, fa); strings.Join(got, ", ") != strings.Join(tc.recorded, ", ") {
				t.Errorf("recorded literals of %q, want %q", got, tc.recorded)
			}
		})
	}
}

// The elements must be the tuple's: another count is the error the type's
// own call form gives.
func TestEmbeddedTuple_AnotherCountIsRefused(t *testing.T) {
	src := `type P (Int, Int) end

enum E
    embeds P
    Nothing
end

fn main()
    _a = E.P(1, 2, 3)
end
`
	_, errs := checkSubtypeLits(src)
	if len(errs) == 0 {
		t.Fatal("the checker admits three elements for a tuple of two")
	}
	const want = "P wraps (Int, Int), a tuple of 2 elements; got 3"
	if len(errs) != 1 || errs[0].Message != want || errs[0].Line != 9 {
		t.Errorf("errors = %v, want the one at line 9 reading %q", errs, want)
	}
}
