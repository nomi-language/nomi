package analysis_test

import (
	"testing"
)

// A subtype wraps nothing: its values are its parent's. A message that
// says what a distinct type is of the type it is declared over says "is a
// subtype of" for a subtype and "wraps" for a `type` (declaredOver), at
// each place one is written: a tuple's arity and its one argument of
// another type, a flat tuple pattern, a call form's argument count, and
// the help under a missing `Distinct<T>`.

const subtypeWordingDecls = distinctDefaultDecls + `subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

type Pair (Int, String) end

subtype Good Pair
    when fn Pair(n, _) -> n > 0
end

type Duo (Int, Int) end

`

func TestSubtypeWording_ASubtypeIsASubtypeAndATypeWraps(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"a subtype of a tuple given too many elements", "fn f() -> Asc\n    Asc(1, 2, 3)\nend\n",
			"Asc is a subtype of (Int, Int), a tuple of 2 elements; got 3"},
		{"a subtype of a type over a tuple given too many elements", "fn f() -> Good\n    Good(1, \"x\", 2)\nend\n",
			"Good is a subtype of Pair, a tuple of 2 elements; got 3"},
		{"a flat tuple pattern over a subtype of an Int, in a case", "fn f(n: Int) -> Int\n    case n\n        Port(a, b) -> a + b\n        _          -> 0\n    end\nend\n",
			"Port is a subtype of Int, which is not a tuple; match it as one value: `Port(x)`"},
		{"a flat tuple pattern over a subtype of an Int, in a binding", "fn f(p: Port) -> Int\n    Port(a, b) = p\n    a + b\nend\n",
			"Port is a subtype of Int, which is not a tuple; match it as one value: `Port(x)`"},
		{"a subtype's call form given two arguments", "fn f() -> Port\n    Port(1, 2)\nend\n",
			"Port is a subtype of Int, so Port(...) takes one argument, an Int; got 2"},
		{"a subtype's call form given none", "fn f() -> Port\n    Port()\nend\n",
			"Port is a subtype of Int, so Port(...) takes one argument, an Int; got 0"},
		{"a type over a tuple given one argument of another type", "fn f() -> Duo\n    Duo(\"x\")\nend\n",
			"Duo wraps (Int, Int), got String"},
		{"a type over a tuple given too many elements", "fn f() -> Duo\n    Duo(1, 2, 3)\nend\n",
			"Duo wraps (Int, Int), a tuple of 2 elements; got 3"},
		{"a flat tuple pattern over a type over an Int", "fn f(m: Meters) -> Int\n    Meters(a, b) = m\n    a + b\nend\n",
			"Meters wraps Int, which is not a tuple; match it as one value: `Meters(x)`"},
		{"a type's call form given two arguments", "fn f() -> Meters\n    Meters(1, 2)\nend\n",
			"Meters wraps Int, so Meters(...) takes one argument, an Int; got 2"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(subtypeWordingDecls + tc.src)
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

// An impl of an interface for a subtype is refused whole at its header,
// and that is its one error: the defaults it could not have are not
// reported beside it, nor a function it leaves out.
func TestSubtypeWording_AnImplForASubtypeIsOneError(t *testing.T) {
	const want = "a subtype implements no interface of its own: `Port` is an Int at run time and has Int's impls"
	for _, tc := range []struct{ name, src string }{
		{"two defaults bounded by Distinct", "impl Scaled for Port\nend\n"},
		{"one default bounded by Distinct", "impl Labeled for Port\nend\n"},
		{"a function the impl leaves out", "interface Named\n    fn name(x: self) -> String\nend\n\nimpl Named for Port\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(distinctDefaultDecls + tc.src)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", want)
			}
			if len(errs) != 1 || errs[0].Message != want {
				t.Fatalf("errors %v, want the one %q", errs, want)
			}
		})
	}
}
