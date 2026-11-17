package analysis_test

import "testing"

// The programs here were rejected while a walk over a type's structure
// was written out by hand and did not look inside every kind of type
// (type_walk.go). Each is held to being accepted, beside the form that
// already was.

// A comparison compares its operands as the types they are at run time, a
// refinement as its base, wherever in the operand's type the refinement
// is: in an anonymous struct's field as in a tuple's element.
func TestComparisonErasesARefinementInsideAnAnonymousStruct(t *testing.T) {
	head := "fn f(a: NonNegativeInt, b: Int) -> Bool\n  "
	cases := map[string]string{
		"tuple (already accepted)": "(a, 1) == (b, 1)",
		"anonymous struct":         "{n: a} == {n: b}",
		"ancestor on the left":     "{n: b} != {n: a}",
		"in a list":                "[{n: a}] == [{n: b}]",
		"in a tuple":               "(1, {n: a}) == (1, {n: b})",
		"nested":                   "{p: {n: a}} == {p: {n: b}}",
	}
	for name, expr := range cases {
		t.Run(name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(head + expr + "\nend\n")
			expectNoStdlibErrors(t, errs)
		})
	}
}

// A lambda after an element that is a function returning an enum is
// checked against that function type, so a dot-leading variant in its body
// resolves, as one in a later tuple or constructor does.
func TestEarlierFunctionElementSetsALambdasEnum(t *testing.T) {
	decls := "enum Color\n  Red\n  Green\nend\n\nfn red() -> Color\n  Color.Red\nend\n\n"
	cases := map[string]string{
		"tuple (already accepted)": "fn f() -> Int\n  xs = [(Color.Red, 1), (.Green, 2)]\n  List.length(xs)\nend\n",
		"list":                     "fn f() -> Int\n  xs = [red, fn -> .Green]\n  List.length(xs)\nend\n",
		"map value":                "fn f() -> Int\n  m = {1 => red, 2 => fn -> .Green}\n  Map.size(m)\nend\n",
		"if branches":              "fn f(first: Bool) -> Color\n  pick = if first then red else fn -> .Green\n  pick()\nend\n",
		"case arms":                "fn f(n: Int) -> Color\n  pick = case n\n    0 -> red\n    _ -> fn -> .Green\n  end\n  pick()\nend\n",
	}
	for name, body := range cases {
		t.Run(name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(decls + body)
			expectNoStdlibErrors(t, errs)
		})
	}
}
