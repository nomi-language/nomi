package analysis_test

import (
	"strings"
	"testing"
)

// An `&N` outside a capture is the one error of the expression it stands
// in (spec §7 *Captures*): that expression has no type, so the call it is
// an argument of reports no mismatch, and the binding of the result is not
// called undetermined. The help still writes the capture, or `option_from`
// for the call form of a type with a rule.
func TestStrayPlaceholder_IsTheOneErrorOfItsExpression(t *testing.T) {
	const decls = `type Id Int end

subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

fn twice(n: Int) -> Int
    n * 2
end

`
	const msg = "`&1` is a capture's parameter: write the function as `&(...)` or `&f(...)`"
	for _, tc := range []struct{ name, body, help string }{
		{"a distinct type's call form as an argument", "    a = Iter.map([1, 2], Id(&1)) |> Iter.to_list()\n    List.length(a)", "write `&Id(&1)`"},
		{"a subtype's call form as an argument", "    b = Iter.map([1, 2], Port(&1))\n    Iter.count(b)",
			"`Port(...)` builds no Port from a value the program computes; for a function that checks each value, write `&Port.option_from(&1)`, which answers an `Option<Port>`"},
		{"a subtype's call form in a pipe's stage", "    c = [1, 2] |> Iter.map(Port(&1)) |> Iter.to_list()\n    List.length(c)",
			"`Port(...)` builds no Port from a value the program computes; for a function that checks each value, write `&Port.option_from(&1)`, which answers an `Option<Port>`"},
		{"a function's call as an argument", "    d = Iter.map([1, 2], twice(&1))\n    Iter.count(d)", "write `&twice(&1)`"},
		{"an operator as an argument", "    e = Iter.filter([1, 2], &1 > 1)\n    Iter.count(e)", "write `&(&1 > 1)`"},
		{"a tuple as an argument", "    g = Iter.map([1, 2], (&1, 0))\n    Iter.count(g)", "write `&(&1, 0)`"},
		{"a subtype's call form bound to a name", "    p = Port(&1)\n    p + 1",
			"`Port(...)` builds no Port from a value the program computes; for a function that checks each value, write `&Port.option_from(&1)`, which answers an `Option<Port>`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(decls + "fn f() -> Int\n" + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this, and `&1` stands outside every capture")
			}
			if len(errs) != 1 || errs[0].Message != msg {
				t.Fatalf("want the one error %q, got %v", msg, errs)
			}
			if got := strings.Join(errs[0].Hints, "\n"); got != tc.help {
				t.Fatalf("help = %q, want %q", got, tc.help)
			}
		})
	}
}
