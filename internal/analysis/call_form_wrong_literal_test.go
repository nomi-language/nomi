package analysis_test

import (
	"slices"
	"testing"
)

// A literal of another type given to the call form of a subtype or of a
// `type` with a rule in its chain is refused as that: the error says it is
// a literal and names the type whose literal the call form takes. Only a
// value computed when the program runs is called computed.

const wrongLiteralDecls = `subtype Small Int
    when fn n -> n < 100
end

subtype Smallest Small
    when fn n -> n < 10
end

type UserId Int end

type Other Int end

subtype Admin UserId
    when fn UserId(n) -> n < 10
end

type Outer UserId
    when fn UserId(n) -> n < 10
end

type Badge Admin end

subtype Short<T> List<T>
    when fn xs -> List.length(xs) < 4
end

subtype Tiny<T> Short<T>
    when fn xs -> List.length(xs) < 2
end

`

func TestCallForm_ALiteralOfAnotherTypeIsNamedAsOne(t *testing.T) {
	const viaOptionFrom = "Smallest is a subtype of Small; check the value with `Smallest.option_from(...)`, which is `Some` when it satisfies `fn n -> n < 10` and `None` when not"
	for _, tc := range []struct{ name, body, want, hint string }{
		{"a parent subtype's call form", "_a = Smallest(Small(5))",
			"Smallest(...) takes a literal of Int, and `Small(5)` is a literal of Small", viaOptionFrom},
		{"a parent subtype's call form, piped", "_a = Small(5) |> Smallest()",
			"Smallest(...) takes a literal of Int, and `Small(5)` is a literal of Small", viaOptionFrom},
		{"another type's call form given to a subtype of a type", "_a = Admin(Other(5))",
			"Admin(...) takes a literal of UserId, and `Other(5)` is a literal of Other", ""},
		{"another type's call form given to a type with a rule", "_a = Outer(Other(5))",
			"Outer(...) takes a literal of UserId, and `Other(5)` is a literal of Other", ""},
		{"another type's call form given to a type over a subtype", "_a = Badge(Other(5))",
			"Badge(...) takes a literal of UserId, and `Other(5)` is a literal of Other", ""},
		{"a parent generic subtype's named literal", `_a = Tiny(Short["a"])`,
			"Tiny(...) takes a literal of List<String>, and `Short[\"a\"]` is a literal of Short<String>", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(wrongLiteralDecls + "fn f()\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
			if tc.hint != "" && !slices.Contains(errs[0].Hints, tc.hint) {
				t.Errorf("hints %q, want %q among them", errs[0].Hints, tc.hint)
			}
		})
	}
	// A value computed when the program runs keeps the error that says so.
	for _, tc := range []struct{ name, body, want string }{
		{"a value of the parent subtype", "_a = Smallest(s)",
			"Smallest(...) takes a literal: Smallest is a subtype, and a Small computed when the program runs may not satisfy its rule"},
		{"a value of another type", "_a = Outer(o)",
			"Outer(...) takes a literal: Outer is a validated type, and an Other computed when the program runs may not satisfy its rule `fn UserId(n) -> n < 10`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(wrongLiteralDecls + "fn f(s: Small, o: Other)\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
}
