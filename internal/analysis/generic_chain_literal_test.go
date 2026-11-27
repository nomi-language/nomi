package analysis_test

import (
	"slices"
	"testing"
)

// A generic type or subtype over another generic one is built at its own
// type arguments whatever the two declarations name their parameters: the
// inner declaration's `T` is no parameter of the outer one. The literals
// of a chain are checked at the arguments the literal gives, through a
// chain of two and of three, of types and of subtypes, and where the outer
// declaration passes its parameters on in another order.

const genericChainDecls = `type Short<T> List<T> when fn xs -> List.length(xs) < 4

type Tiny<T> Short<T> when fn Short(xs) -> List.length(xs) < 2

type Mini<T> Tiny<T> when fn Tiny(Short(xs)) -> List.length(xs) < 1

subtype S<T> List<T> when fn xs -> List.length(xs) < 4

subtype S2<T> S<T> when fn xs -> List.length(xs) < 3

subtype S3<T> S2<T> when fn xs -> List.length(xs) < 2

type Pair<A, B> (A, B)

type Flip<A, B> Pair<B, A> when fn Pair(_, _) -> True

subtype Swapped<A, B> Pair<B, A> when fn Pair(_, _) -> True

type Held<T> S<T>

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
		{"a chain of three types", `_a = Mini(Tiny(Short([])))`, nil},
		{"a chain of three subtypes, the call form", `_a = S3(["a"])`, []string{"S3<String>: S<String>, S2<String>, S3<String>"}},
		{"a chain of three subtypes, the named literal", `_a = S3["a"]`, []string{"S3<String>: S<String>, S2<String>, S3<String>"}},
		{"a chain of three subtypes, where an instance is expected", `_a: S3<Int> = [1]`, []string{"S3<Int>: S<Int>, S2<Int>, S3<Int>"}},
		{"two parameters passed on in the other order", `_a = Flip(Pair("a", 1))`, []string{"Flip<Int, String>: Flip<Int, String>"}},
		{"two parameters in the other order, where an instance is expected", `_a: Flip<Int, String> = Flip(Pair("a", 1))`, []string{"Flip<Int, String>: Flip<Int, String>"}},
		{"a subtype with two parameters in the other order", `_a: Swapped<Int, String> = Pair("a", 1)`, []string{"Swapped<Int, String>: Swapped<Int, String>"}},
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
	apart := `type Short<T> List<T> when fn xs -> List.length(xs) < 4

type Tiny<U> Short<U> when fn Short(xs) -> List.length(xs) < 2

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
			"Held(...) takes a literal or a S<_>: Held wraps the subtype S<_>, and a List<String> computed when the program runs may not be one"},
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
