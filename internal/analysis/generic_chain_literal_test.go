package analysis_test

import (
	"slices"
	"strings"
	"testing"
)

// A generic type or subtype over another generic one is built at its own
// type arguments whatever the two declarations name their parameters: the
// inner declaration's `T` is no parameter of the outer one. The literals
// of a chain are checked at the arguments the literal gives, through a
// chain of two and of three, of types and of subtypes, and where the outer
// declaration passes its parameters on in another order.

const genericChainDecls = `type Short<T> List<T>
    when fn xs -> List.length(xs) < 4
end

type Tiny<T> Short<T>
    when fn Short(xs) -> List.length(xs) < 2
end

type Mini<T> Tiny<T>
    when fn Tiny(Short(xs)) -> List.length(xs) < 1
end

subtype S<T> List<T>
    when fn xs -> List.length(xs) < 4
end

subtype S2<T> S<T>
    when fn xs -> List.length(xs) < 3
end

subtype S3<T> S2<T>
    when fn xs -> List.length(xs) < 2
end

type Pair<A, B> (A, B) end

type Flip<A, B> Pair<B, A>
    when fn Pair(_, _) -> True
end

subtype Swapped<A, B> Pair<B, A>
    when fn Pair(_, _) -> True
end

type Held<T> S<T> end

type Over<T> S<T>
    when fn xs -> List.length(xs) < 2
end

`

// Each literal of a chain that names every parameter `T` checks, and is
// recorded at the literal's type arguments for every rule on the chain.
func TestGenericChain_OneParameterNameIsTwoParameters(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		want       []string
	}{
		{"a type over a type, from the list", `_a = Tiny(["a"])`, []string{"Tiny<String>: Short<String>, Tiny<String>"}},
		{"a type over a type, from the inner type's named literal", `_a = Tiny(Short["a"])`, []string{"Tiny<String>: Short<String>, Tiny<String>"}},
		{"a type over a type, from the inner type's call form", `_a = Tiny(Short(["a"]))`, []string{"Tiny<String>: Short<String>, Tiny<String>"}},
		{"a type over a type, where an instance is expected", `_a: Tiny<Int> = Tiny([1])`, []string{"Tiny<Int>: Short<Int>, Tiny<Int>"}},
		{"a type over a type, the list piped", `_a = ["a"] |> Tiny()`, []string{"Tiny<String>: Short<String>, Tiny<String>"}},
		{"a type over a type, the inner type's named literal piped", `_a = Short["a"] |> Tiny()`, []string{"Tiny<String>: Short<String>, Tiny<String>"}},
		{"a chain of three types", `_a = Mini(Tiny(Short([])))`, nil},
		{"a chain of three subtypes, the call form", `_a = S3(["a"])`, []string{"S3<String>: S<String>, S2<String>, S3<String>"}},
		{"a chain of three subtypes, the named literal", `_a = S3["a"]`, []string{"S3<String>: S<String>, S2<String>, S3<String>"}},
		{"a chain of three subtypes, where an instance is expected", `_a: S3<Int> = [1]`, []string{"S3<Int>: S<Int>, S2<Int>, S3<Int>"}},
		{"two parameters passed on in the other order", `_a = Flip(Pair("a", 1))`, []string{"Flip<Int, String>: Flip<Int, String>"}},
		{"two parameters in the other order, where an instance is expected", `_a: Flip<Int, String> = Flip(Pair("a", 1))`, []string{"Flip<Int, String>: Flip<Int, String>"}},
		{"a subtype with two parameters in the other order", `_a: Swapped<Int, String> = Pair("a", 1)`, []string{"Swapped<Int, String>: Swapped<Int, String>"}},
		{"a type with a rule over a subtype, from the list", `_a = Over(["a"])`, []string{"Over<String>: S<String>, Over<String>"}},
		{"a type with a rule over a subtype, from the subtype's named literal", `_a = Over(S["a"])`, []string{"Over<String>: S<String>, Over<String>"}},
		{"a type with a rule over a subtype, from the subtype's call form", `_a = Over(S(["a"]))`, []string{"Over<String>: S<String>, Over<String>"}},
		{"a type with a rule over a subtype, where an instance is expected", `_a: Over<Int> = Over(S[1])`, []string{"Over<Int>: S<Int>, Over<Int>"}},
		{"the subtype's call form, where an instance is expected", `_a: Over<Int> = Over(S([1]))`, []string{"Over<Int>: S<Int>, Over<Int>"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(genericChainDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if tc.want == nil {
				// An empty list solves no argument; that it checks is the test.
				return
			}
			if got := recordedChecks(fa); !slices.Equal(got, tc.want) {
				t.Fatalf("recorded %q, want %q", got, tc.want)
			}
		})
	}
	// The same chain with the parameters named apart checks the same way.
	apart := `type Short<T> List<T>
    when fn xs -> List.length(xs) < 4
end

type Tiny<U> Short<U>
    when fn Short(xs) -> List.length(xs) < 2
end

fn main()
    _a = Tiny(["a"])
    _b = Tiny(Short["a"])
end
`
	if _, errs := checkSubtypeLits(apart); len(errs) != 0 {
		t.Fatalf("the checker rejects the chain with two parameter names: %v", errs)
	}
}

// A call form given a value that is already what it builds takes it with
// no check, and a generic one solves its type arguments from the value,
// with no expected type to give them.
func TestGenericChain_ACallFormIsSolvedFromAValueAlreadyChecked(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"a generic subtype's call form on a value of it", "fn f(xs: S<String>) -> S<String>\n    S(xs)\nend\n"},
		{"a generic subtype's call form, piped", "fn f(xs: S<String>) -> S<String>\n    xs |> S()\nend\n"},
		{"a generic subtype's call form on a value of a subtype below it", "fn f(xs: S3<String>) -> S<String>\n    S(xs)\nend\n"},
		{"a type over a generic subtype, on a value of the subtype", "fn f(xs: S<String>) -> Held<String>\n    Held(xs)\nend\n"},
		{"a type over a generic subtype, piped", "fn f(xs: S<String>) -> Held<String>\n    xs |> Held()\nend\n"},
		{"a type over a generic subtype, with no expected type", "fn f(xs: S<String>) -> Int\n    Held(inner) = Held(xs)\n    List.length(inner)\nend\n"},
		{"a type over a generic subtype, from the subtype's named literal", "fn f() -> Int\n    Held(inner) = Held(S[\"a\"])\n    List.length(inner)\nend\n"},
		{"a type over a generic subtype, from the subtype's call form", "fn f() -> Int\n    Held(inner) = Held(S([\"a\"]))\n    List.length(inner)\nend\n"},
		{"a type over a generic subtype, on a value of a subtype below it", "fn f(xs: S3<Int>) -> Held<Int>\n    Held(xs)\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if _, errs := checkSubtypeLits(genericChainDecls + tc.src); len(withoutUnusedBindingErrors(errs)) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
		})
	}
	for _, tc := range []struct{ name, src, want string }{
		{"a value of the base is still refused", "fn f(xs: List<String>) -> S<String>\n    S(xs)\nend\n",
			"S(...) takes a literal: S is a subtype, and a List<String> computed when the program runs may not satisfy its rule"},
		{"a value of the base is still refused by the type over the subtype", "fn f(xs: List<String>) -> Int\n    Held(inner) = Held(xs)\n    List.length(inner)\nend\n",
			"Held(...) takes a literal or a S<String>: Held wraps the subtype S<String>, and a List<String> computed when the program runs may not be one"},
		{"a value of another instance is a mismatch", "fn f(xs: S<String>) -> Held<Int>\n    Held(xs)\nend\n",
			"Held(...) takes a literal or a S<Int>: Held wraps the subtype S<Int>, and a S<String> computed when the program runs may not be one"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(genericChainDecls + tc.src)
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

// The chain checks whichever declaration comes first, and with the outer
// one declared before the inner.
func TestGenericChain_TheOrderOfTheDeclarationsChangesNothing(t *testing.T) {
	const inner = "type Short<T> List<T>\n    when fn xs -> List.length(xs) < 4\nend\n\n"
	const outer = "type Tiny<T> Short<T>\n    when fn Short(xs) -> List.length(xs) < 2\nend\n\n"
	const innerSub = "subtype S<T> List<T>\n    when fn xs -> List.length(xs) < 4\nend\n\n"
	const outerSub = "subtype S2<T> S<T>\n    when fn xs -> List.length(xs) < 3\nend\n\n"
	const body = `fn id<T>(t: Tiny<T>) -> Tiny<T>
    t
end

fn main()
    _a = Tiny(["a"])
    _b = Tiny(Short["a"])
    _c = Tiny(Short(["a"]))
    _d: Tiny<Int> = Tiny([1])
    _e = id(Tiny(["a"]))
    _f = Some(Tiny(Short["a"]))
    _g = [Tiny(["a"]), Tiny(Short["b"])]
    _h = S2(["a"])
    _i = S2["a"]
    _j: S2<Int> = [1]
end
`
	for _, tc := range []struct{ name, decls string }{
		{"the inner declared first", inner + outer + innerSub + outerSub},
		{"the outer declared first", outer + inner + outerSub + innerSub},
		{"the declarations after their uses", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := tc.decls + body
			if tc.decls == "" {
				src = body + "\n" + outerSub + outer + innerSub + inner
			}
			fa, errs := checkSubtypeLits(src)
			if len(errs) != 0 {
				t.Fatalf("the checker rejects the chain: %v", errs)
			}
			want := []string{
				"S2<Int>: S<Int>, S2<Int>",
				"S2<String>: S<String>, S2<String>",
				"S2<String>: S<String>, S2<String>",
				"Tiny<Int>: Short<Int>, Tiny<Int>",
				"Tiny<String>: Short<String>, Tiny<String>",
				"Tiny<String>: Short<String>, Tiny<String>",
				"Tiny<String>: Short<String>, Tiny<String>",
				"Tiny<String>: Short<String>, Tiny<String>",
				"Tiny<String>: Short<String>, Tiny<String>",
				"Tiny<String>: Short<String>, Tiny<String>",
				"Tiny<String>: Short<String>, Tiny<String>",
			}
			if got := recordedChecks(fa); !slices.Equal(got, want) {
				t.Fatalf("recorded %q, want %q", got, want)
			}
		})
	}
}

// A refusal at a generic call form names the instance the program wrote: a
// type argument the refused value solves is its solution, and one nothing
// solves is the declaration's parameter. No message or help shows `_`.
func TestGenericChain_ARefusalNamesTheInstanceWritten(t *testing.T) {
	for _, tc := range []struct{ name, sig, body, want, help string }{
		{"a subtype's call form given the call form of the subtype it narrows", "", `_a = S2(S(["a"]))`,
			"S2(...) takes a literal of List<String>, and `S([\"a\"])` is a literal of S<String>",
			"S2 is a subtype of S<String>; check the value with `S2.option_from(...)`, which is `Some` when it satisfies `fn xs -> List.length(xs) < 3` and `None` when not"},
		{"a type over a subtype given a computed list", "xs: List<String>", "_a = Held(xs)",
			"Held(...) takes a literal or a S<String>: Held wraps the subtype S<String>, and a List<String> computed when the program runs may not be one",
			"check the value with `Held.option_from(xs)`, an `Option<Held<String>>`"},
		{"a type with a rule given a list with a computed element", "x: String", "_a = Tiny([x])",
			"Tiny(...) takes a literal: Tiny is a validated type, and a value computed when the program runs may not satisfy its rule `fn Short(xs) -> List.length(xs) < 2`",
			"check the value with `Tiny.option_from([x])`, an `Option<Tiny<String>>`"},
		{"a type with a rule given a computed list", "xs: List<String>", "_a = Tiny(xs)",
			"Tiny(...) takes a literal: Tiny is a validated type, and a List<String> computed when the program runs may not satisfy its rule `fn Short(xs) -> List.length(xs) < 2`",
			"check the value with `Tiny.option_from(xs)`, an `Option<Tiny<String>>`"},
		{"a computed list piped into a type with a rule", "xs: List<String>", "_a = xs |> Tiny()",
			"Tiny(...) takes a literal: Tiny is a validated type, and a List<String> computed when the program runs may not satisfy its rule `fn Short(xs) -> List.length(xs) < 2`",
			"check the value with `Tiny.option_from(xs)`, an `Option<Tiny<String>>`"},
		{"a value of another shape, which solves nothing", "", "_a = Tiny(5)", "type mismatch: expected Tiny<T>, got Int", ""},
		{"a value of another shape given to a subtype", "", "_a = S2(5)", "type mismatch: expected S2<T>, got Int", ""},
		{"a value of another shape piped into a subtype", "", "_a = 5 |> S2()", "type mismatch: expected S2<T>, got Int", ""},
		{"a computed value of another shape, with two parameters", "n: Int", "_a = Flip(n)",
			"Flip(...) takes a literal: Flip is a validated type, and an Int computed when the program runs may not satisfy its rule `fn Pair(_, _) -> True`",
			"check the value with `Flip.option_from(n)`, an `Option<Flip<A, B>>`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(genericChainDecls + "fn f(" + tc.sig + ")\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
			hints := strings.Join(errs[0].Hints, "\n")
			if tc.help != "" && !slices.Contains(errs[0].Hints, tc.help) {
				t.Errorf("help %q, want it to hold %q", errs[0].Hints, tc.help)
			}
			if text := errs[0].Message + "\n" + hints; strings.Contains(text, "<_") || strings.Contains(text, "_>") {
				t.Errorf("the diagnostic shows `_` for a type the program wrote:\n%s", text)
			}
		})
	}
}
