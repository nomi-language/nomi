package analysis_test

import (
	"sort"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

const placeholderFuncDecls = `struct Point {
    x: Int
    y: Int
}

struct Box<T> {
    v: T
}

struct Rule {
    keep: (Int) -> Bool
}

enum Shape {
    Circle {radius: Float}
    Dot
}

fn add(a: Int, b: Int) -> Int {
    a + b
}

fn apply2(f: (Int, Int) -> Int) -> Int {
    f(3, 4)
}

`

// placeholderFuncTypes is the type the checker gave each placeholder
// function of src, sorted.
func placeholderFuncTypes(t *testing.T, src string) []string {
	t.Helper()
	fa, errs := checkSourceWithStdlib(placeholderFuncDecls + src)
	expectNoStdlibErrors(t, errs)
	var out []string
	for n, ty := range fa.ExprTypes {
		if _, ok := n.(*ast.PlaceholderFunc); ok && ty != nil {
			out = append(out, ty.String())
		}
	}
	sort.Strings(out)
	return out
}

// A placeholder `&N` makes the whole expression in the innermost slot that
// properly contains it a function, whose parameter N it is, typed from the
// function type its position expects.
func TestPlaceholderFunc_EachFormIsAFunction(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"comparison", "fn f() -> (Int) -> Bool { &1 > 2 }\n", "(Int) -> Bool"},
		{"comparison, the placeholder on the right", "fn f() -> (Int) -> Bool { 0 < &1 }\n", "(Int) -> Bool"},
		{"equality", "fn f() -> (String) -> Bool { &1 == \"a\" }\n", "(String) -> Bool"},
		{"inequality", "fn f() -> (String) -> Bool { &1 != \"a\" }\n", "(String) -> Bool"},
		{"two parameters", "fn f() -> (Int, Int) -> Int { &1 + &2 }\n", "(Int, Int) -> Int"},
		{"subtraction", "fn f() -> (Int) -> Int { 10 - &1 }\n", "(Int) -> Int"},
		{"multiplication", "fn f() -> (Float) -> Float { &1 * 2.0 }\n", "(Float) -> Float"},
		{"division and remainder", "fn f() -> (Int) -> Int { &1 / 2 + &1 % 2 }\n", "(Int) -> Int"},
		{"concatenation", "fn f() -> (String) -> String { &1 + \"!\" }\n", "(String) -> String"},
		{"list concatenation", "fn f() -> (List<Int>) -> List<Int> { &1 + [0] }\n", "(List<Int>) -> List<Int>"},
		{"set union", "fn f() -> (Set<Int>) -> Set<Int> { &1 + %[0] }\n", "(Set<Int>) -> Set<Int>"},
		{"half-open range", "fn f() -> (Int) -> Range<Int> { 0..&1 }\n", "(Int) -> Range<Int>"},
		{"closed range", "fn f() -> (Int, Int) -> Range<Int> { &1..=&2 }\n", "(Int, Int) -> Range<Int>"},
		{"negation", "fn f() -> (Int) -> Int { -&1 }\n", "(Int) -> Int"},
		{"not", "fn f() -> (Bool) -> Bool { !&1 }\n", "(Bool) -> Bool"},
		{"named struct", "fn f() -> (Int) -> Point { #Point{x: &1, y: 0} }\n", "(Int) -> Point"},
		{"named struct, two parameters", "fn f() -> (Int, Int) -> Point { #Point{y: &1, x: &2} }\n", "(Int, Int) -> Point"},
		{"anonymous struct where a Point is expected", "fn f() -> (Int) -> Point { #{x: &1, y: 0} }\n", "(Int) -> Point"},
		{"generic struct", "fn f() -> (String) -> Box<String> { #Box{v: &1} }\n", "(String) -> Box<String>"},
		{"struct-shaped variant", "fn f() -> (Float) -> Shape { #Shape.Circle{radius: &1} }\n", "(Float) -> Shape"},
		{"dot struct-shaped variant", "fn f() -> (Float) -> Shape { #.Circle{radius: &1} }\n", "(Float) -> Shape"},
		{"tuple", "fn f() -> (Int) -> #(Int, Int) { #(&1, 0) }\n", "(Int) -> #(Int, Int)"},
		{"tuple of two", "fn f() -> (Int, String) -> #(Int, String) { #(&1, &2) }\n", "(Int, String) -> #(Int, String)"},
		{"parenthesized", "fn f() -> (Int) -> Bool { (&1 > 2) }\n", "(Int) -> Bool"},
		{"two steps", "fn f() -> (Int) -> Int { &1 * 2 + 1 }\n", "(Int) -> Int"},
		{"a parenthesized operand", "fn f() -> (Int) -> Int { (&1 * 2) + 1 }\n", "(Int) -> Int"},
		{"a field read", "fn f() -> (Point) -> Bool { &1.x > 2 }\n", "(Point) -> Bool"},
		{"a call inside an operator", "fn f() -> List<Int> { [1, -2] |> Iter.map(Int.max(&1, 0) + 1) |> Iter.to_list() }\n", "(Int) -> Int"},
		{"a generic callback", "fn f() -> List<Int> { [1, 2] |> Iter.map(&1 * 2) |> Iter.to_list() }\n", "(Int) -> Int"},
		{"two steps as a callback", "fn f() -> List<Bool> { [1, 2] |> Iter.map(&1 % 2 == 0) |> Iter.to_list() }\n", "(Int) -> Bool"},
		{"an annotated binding", "fn f() -> Bool {\n    big: (Int) -> Bool = &1 > 2\n    big(3)\n}\n", "(Int) -> Bool"},
		{"a struct field of function type", "fn f() -> Rule { #Rule{keep: &1 > 2} }\n", "(Int) -> Bool"},
		{"the argument of Some", "fn f() -> Maybe<(Int) -> Int> { Some(&1 + 1) }\n", "(Int) -> Int"},
		{"reuse", "fn f() -> (Int) -> Int { &1 * &1 }\n", "(Int) -> Int"},
		{"reorder", "fn f() -> (Int, Int) -> Int { add(&2, &1) }\n", "(Int, Int) -> Int"},
		{"an ignored parameter", "fn f() -> Int { apply2(&2 * 10) }\n", "(Int, Int) -> Int"},
		{"a partial with a reused placeholder", "fn f() -> (Int) -> Int { add(&1, &1) }\n", "(Int) -> Int"},
		{"a whole field reaches the call around it", "fn f() -> List<Point> { [1] |> Iter.map(#Point{x: &1, y: 0}) |> Iter.to_list() }\n", "(Int) -> Point"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := placeholderFuncTypes(t, tc.body)
			if len(got) != 1 || got[0] != tc.want {
				t.Fatalf("placeholder function types = %q, want [%q]", got, tc.want)
			}
		})
	}
}

// A partial application is the call it always was: it takes its
// parameters' types from the callee, with no expected type, and its
// parameters' names and defaults.
func TestPlaceholderFunc_APartialIsTheCall(t *testing.T) {
	for name, body := range map[string]string{
		"no expected type":      "fn f() -> Int {\n    inc = add(1, &1)\n    inc(2)\n}\n",
		"called by name":        "fn f() -> Int {\n    inc = add(&1, b: &2)\n    inc(b: 1, a: 2)\n}\n",
		"its callee is a slot":  "fn f() -> Int { add(2, &1)(4) }\n",
		"a pipe fills its slot": "fn f() -> Int { 10 |> add(100, &1) }\n",
		"inside a tuple":        "fn f() -> Int {\n    t = #(Int.max(&1, 0), 1)\n    t.0(-3)\n}\n",
	} {
		t.Run(name, func(t *testing.T) {
			fa, errs := checkSourceWithStdlib(placeholderFuncDecls + body)
			expectNoStdlibErrors(t, errs)
			for n := range fa.ExprTypes {
				if _, ok := n.(*ast.PlaceholderFunc); ok {
					t.Fatalf("a partial application became a placeholder function")
				}
			}
		})
	}
}

// A struct literal whose placeholders are its whole fields takes their
// names, by which a call of the function bound to a name passes them.
func TestPlaceholderFunc_AStructIsCalledByItsFields(t *testing.T) {
	_, errs := checkSourceWithStdlib(placeholderFuncDecls + "fn f() -> Point {\n    mk: (Int) -> Point = #Point{x: &1, y: 0}\n    mk(x: 3)\n}\n")
	expectNoStdlibErrors(t, errs)
	_, errs = checkSourceWithStdlib(placeholderFuncDecls + "fn f() -> Bool {\n    big: (Int) -> Bool = &1 > 2\n    big(lhs: 3)\n}\n")
	wantOnlyError(t, errs, "no parameter named 'lhs'")
}

// wantOnlyError fails unless errs, unused bindings aside, is one error that
// reads want.
func wantOnlyError(t *testing.T, errs []analysis.TypeError, want string) {
	t.Helper()
	errs = withoutUnusedBindingErrors(errs)
	if len(errs) != 1 || !strings.HasPrefix(diagText(errs[0]), want) {
		var msgs []string
		for _, e := range errs {
			msgs = append(msgs, diagText(e))
		}
		t.Fatalf("errors = %q, want exactly one reading %q", msgs, want)
	}
}

// The errors around placeholder functions: each fails when the program
// starts being accepted, and checks its message.
func TestPlaceholderFunc_Rejections(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"no expected type", "fn f() -> Bool {\n    big = &1 > 2\n    big(3)\n}\n",
			"cannot infer type for `&1` in `&1 > 2`\nhelp: annotate the binding with the function's type, as in `f: (Int) -> Bool = &1 > 2`, or write a lambda with an annotated parameter, as in `fn x: Int -> x > 2`; a later use of the function does not give it one"},
		{"no expected type, a struct", "fn f() -> Point {\n    mk = #Point{x: &1, y: 0}\n    mk(1)\n}\n",
			"cannot infer type for `&1` in `#Point{x: &1, y: 0}`\nhelp: annotate the binding with the function's type, as in `f: (Int) -> Point = #Point{x: &1, y: 0}`, or write a lambda with an annotated parameter, as in `fn x: Int -> #Point{x, y: 0}`; a later use of the function does not give it one"},
		{"no expected type, a reused partial", "fn f() -> Int {\n    twice = add(&1, &1)\n    twice(2)\n}\n",
			"cannot infer type for `&1` in `add(&1, &1)`\nhelp: annotate the binding with the function's type, as in `f: (Int) -> Int = add(&1, &1)`, or write a lambda with an annotated parameter, as in `fn x: Int -> add(x, x)`; a later use of the function does not give it one"},
		{"past the expected arity", "fn f() -> List<Int> { [1] |> Iter.map(&2 + 1) |> Iter.to_list() }\n",
			"`Iter.map` passes one argument; `&2` names a second\nhelp: a placeholder `&N` is parameter N of the function the slot around it forms, and the function expected there fixes how many it has"},
		{"past the arity of an annotation", "fn f() -> Int {\n    g: (Int) -> Int = &1 + &3\n    g(1)\n}\n",
			"the function expected here takes one argument; `&3` names a third\nhelp: a placeholder `&N` is parameter N of the function the slot around it forms, and the function expected there fixes how many it has"},
		{"a nested slot forms its own function", "fn f() -> List<Maybe<Int>> { [1] |> Iter.map(Some(&1 + 1)) |> Iter.to_list() }\n",
			"cannot infer type for `&1` in `&1 + 1`\nhelp: a placeholder forms a function of the innermost argument or other slot around it, here `&1 + 1`; for a function of `Some(&1 + 1)`, write `fn x -> Some(x + 1)`"},
		{"a pipe stage passes one argument", "fn f() -> Int { 10 |> add(&1, &2) }\n",
			"a pipe stage passes one argument, the piped value; `&2` names a second\nhelp: write `&1` wherever the piped value goes"},
		{"a whole binding's value", "fn f() -> Int {\n    g = &1\n    g\n}\n",
			"`&1` names no function's parameter here\nhelp: a placeholder forms a function of the innermost argument or other slot around it, as in `Iter.map(xs, &1 * 2)`; alone as a binding's value, a collection element, an interpolation or in parentheses it forms none, so write a lambda"},
		{"a whole collection element", "fn f() -> (Int) -> List<Int> { [&1, 1] }\n",
			"`&1` names no function's parameter here"},
		{"a whole interpolation", "fn f() -> (Int) -> String { \"${&1}\" }\n",
			"`&1` names no function's parameter here"},
		{"in parentheses", "fn f() -> (Int) -> Int { (&1) + 1 }\n",
			"`&1` names no function's parameter here"},
		{"and", "fn f(ready: Bool) -> (Bool) -> Bool { &1 and ready }\n",
			"`&1` cannot stand for an operand of `and`, which is not a call\nhelp: `and` runs its right operand only when the left does not decide the answer; write a lambda: `fn x -> x and ready`"},
		{"or", "fn f(ready: Bool) -> (Bool) -> Bool { ready or &1 }\n",
			"`&1` cannot stand for an operand of `or`, which is not a call\nhelp: `or` runs its right operand only when the left does not decide the answer; write a lambda: `fn x -> ready or x`"},
		{"an operand of and that is a placeholder function", "fn f(ready: Bool) -> (Int) -> Bool { &1 > 2 and ready }\n",
			"`&1 > 2` is a function here, and `and` does not take one\nhelp: `&1 > 2` is a function of its placeholders, since `and` takes its operands as slots of their own; to make the whole expression one, write a lambda: `fn x -> x > 2 and ready`"},
		{"too many parameters for the expected function", "fn f() -> List<Int> { [1] |> Iter.map(&1 + &2) |> Iter.to_list() }\n",
			"`Iter.map` passes one argument; `&2` names a second"},
		{"a placeholder of the wrong type", "fn f() -> (String) -> Point { #Point{x: &1, y: 0} }\n",
			"field 'x' of Point: expected Int, got String"},
		{"a reduction's callback", "fn f() -> Int { [1, 2] |> Iter.reduce(&1 + &2) }\n",
			"`Iter.reduce` needs a starting value\nhelp: pass a lambda whose accumulator has a starting value: `fn acc = <start>, x -> ...`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(placeholderFuncDecls + tc.body)
			var msgs []string
			found := false
			for _, e := range withoutUnusedBindingErrors(errs) {
				msgs = append(msgs, diagText(e))
				if strings.HasPrefix(diagText(e), tc.want) {
					found = true
				}
			}
			if len(msgs) == 0 {
				t.Fatalf("the program is accepted; want the error %q", tc.want)
			}
			if !found {
				t.Fatalf("errors = %q, want one to read %q", msgs, tc.want)
			}
		})
	}
}

// The placeholders of a placeholder function are its parameters, so each
// has the type of the parameter it names.
func TestPlaceholderFunc_PlaceholdersAreTyped(t *testing.T) {
	fa, errs := checkSourceWithStdlib(placeholderFuncDecls + "fn f() -> (Int, String) -> #(String, Int) { #(&2, &1) }\n")
	expectNoStdlibErrors(t, errs)
	var got []string
	for n, ty := range fa.ExprTypes {
		if p, ok := n.(*ast.PlaceholderParam); ok && ty != nil {
			got = append(got, "&"+string(rune('0'+p.N))+":"+ty.String())
		}
	}
	sort.Strings(got)
	if strings.Join(got, ",") != "&1:Int,&2:String" {
		t.Fatalf("placeholder types = %q, want &1:Int and &2:String", got)
	}
}
