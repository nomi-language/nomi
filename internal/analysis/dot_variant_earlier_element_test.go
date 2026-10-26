package analysis_test

import (
	"strings"
	"testing"
)

// A bare variant in a collection literal with no expected type resolves
// against the enum an earlier element of the same position fixes, as
// Swift's `[Color.red, .green]` does (spec, "Variant resolution").

const earlierElemDecls = "enum N {\n  A\n  C\n  G\n}\n\nenum M {\n  A\n  C\n  Z\n}\n\nderive Equatable for N\nderive Hashable for N\n\n"

func checkEarlierElem(t *testing.T, body string) []string {
	t.Helper()
	_, errs := checkSourceWithStdlib(earlierElemDecls + "fn main() {\n" + body + "\n}\n")
	var out []string
	for _, e := range errs {
		out = append(out, diagText(e))
	}
	return out
}

func TestDotVariant_EarlierElementSetsTheEnum(t *testing.T) {
	cases := map[string]string{
		"list":           "  xs = [N.A, .C, .G]\n  _ = xs",
		"vector":         "  xs = #[N.A, .C]\n  _ = xs",
		"set":            "  xs = %[N.A, .C]\n  _ = xs",
		"map keys":       "  m = %{N.A => 0, .C => 1}\n  _ = m",
		"map values":     "  m = %{\"a\" => N.A, \"c\" => .C}\n  _ = m",
		"list of maps":   "  ms = [%{N.A => 0}, %{.C => 1, .G => 2}]\n  _ = ms",
		"list of tuples": "  ts = [#(N.A, 1), #(.C, 2)]\n  _ = ts",
		"payload":        "  ms = [Some(N.A), Some(.C)]\n  _ = ms",
		"spread heads":   "  xs = [N.A, .C]\n  ys = [N.G, .A, ..xs]\n  _ = ys",
		"nested list":    "  xs = [[N.A], [.C, .G]]\n  _ = xs",
		// `[]` leaves its element type open until `[N.A]` solves it to N.
		"empty first list":      "  xs = [[], [N.A], [.C]]\n  _ = xs",
		"empty first map value": "  m = %{\"a\" => [], \"b\" => [N.A], \"c\" => [.C]}\n  _ = m",
		"None first":            "  ms = [None, Some(N.A), Some(.C)]\n  _ = ms",
	}
	for name, body := range cases {
		t.Run(name, func(t *testing.T) {
			if errs := checkEarlierElem(t, body); len(errs) != 0 {
				t.Fatalf("the checker rejects a bare variant after a qualified element:\n%s", strings.Join(errs, "\n"))
			}
		})
	}
}

// A `once` with an empty first row, as protein-translation's table was
// written: the rows after `[]` take N from `[N.A]`.
func TestDotVariant_EmptyFirstRowInAOnce(t *testing.T) {
	_, errs := checkSourceWithStdlib(earlierElemDecls + "once rows = [[], [N.A], [.C]]\n\nfn main() {\n  _ = rows\n}\n")
	if len(errs) != 0 {
		var out []string
		for _, e := range errs {
			out = append(out, diagText(e))
		}
		t.Fatalf("the checker rejects the table:\n%s", strings.Join(out, "\n"))
	}
}

// A subtests table is a list of tuples with no expected type, so a map in a
// row's Ok takes its keys' enum from its first key.
func TestDotVariant_EarlierElementSetsTheEnumInASubtestsTable(t *testing.T) {
	src := earlierElemDecls +
		"fn counts(s: String) -> Result<Map<N, Int>, String> {\n  _ = s\n  Ok(%{N.A => 0, .C => 0})\n}\n\n" +
		"test \"counts\" {\n" +
		"  cases = [\n" +
		"    #(\"empty\", \"\", Ok(%{N.A => 0, .C => 0})),\n" +
		"    #(\"bad\", \"X\", Err(\"bad\")),\n" +
		"  ]\n" +
		"  subtests cases, #(name, strand, expected), name {\n" +
		"    assert counts(strand) == expected\n" +
		"  }\n" +
		"}\n"
	_, errs := checkSourceWithStdlib(src)
	if len(errs) != 0 {
		t.Fatalf("the checker rejects the table: %v", errs)
	}
}

// Resolution runs left to right: a bare variant before any qualified element
// of its position resolves against nothing and keeps its error, with a hint
// to qualify the first element.
func TestDotVariant_BareFirstElementKeepsItsError(t *testing.T) {
	errs := checkEarlierElem(t, "  xs = [.A, N.C]\n  _ = xs")
	want := ".A requires a determinable enum type at this position; annotate the binding or qualify the variant\n" +
		"help: qualify the first element of the literal, and the bare variants after it take its enum"
	for _, e := range errs {
		if e == want {
			return
		}
	}
	t.Fatalf("want %q, got:\n%s", want, strings.Join(errs, "\n"))
}

// An element with no enum in its type sets nothing, and the bare variant
// after it keeps its error without the literal hint.
func TestDotVariant_EarlierElementWithoutAnEnumSetsNothing(t *testing.T) {
	errs := checkEarlierElem(t, "  xs = [1, .C]\n  _ = xs")
	want := ".C requires a determinable enum type at this position; annotate the binding or qualify the variant"
	for _, e := range errs {
		if e == want {
			return
		}
	}
	t.Fatalf("want %q, got:\n%s", want, strings.Join(errs, "\n"))
}

// The earlier element's enum is the one a later bare variant must name.
func TestDotVariant_EarlierElementsEnumLacksTheVariant(t *testing.T) {
	errs := checkEarlierElem(t, "  xs = [N.A, .Z]\n  _ = xs")
	want := "no variant 'Z' on enum N"
	for _, e := range errs {
		if strings.HasPrefix(e, want) {
			return
		}
	}
	t.Fatalf("want %q, got:\n%s", want, strings.Join(errs, "\n"))
}

// An expected type wins over the first element: the qualified element of
// another enum is a mismatch, and the bare one resolves against the
// expected enum.
func TestDotVariant_ExpectedTypeWinsOverTheFirstElement(t *testing.T) {
	errs := checkEarlierElem(t, "  xs: List<M> = [N.A, .Z]\n  _ = xs")
	if len(errs) != 1 || !strings.HasPrefix(errs[0], "list element type mismatch: expected M, got N") {
		t.Fatalf("want only the mismatch at N.A, got:\n%s", strings.Join(errs, "\n"))
	}
}
