package analysis_test

import (
	"slices"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A literal of a type with a rule is checked at the literal's type
// arguments. One whose type names a type parameter of the declaration it is
// written in has none there: it is one error at the literal, with a code,
// and no record for the builder to make a check from.

const openLiteralDecls = `type Short<T> List<T>
    when fn xs -> List.length(xs) < 3
end

subtype Few<T> List<T>
    when fn xs -> List.length(xs) < 3
end

`

func TestOpenLiteral_ATypeParameterInALiteralsTypeIsOneError(t *testing.T) {
	short := "this Short<T> literal cannot be checked when the program is compiled: `T` is a type parameter, which stands for another type at each use, and a rule is checked at the literal's type arguments"
	few := "this Few<T> literal cannot be checked when the program is compiled: `T` is a type parameter, which stands for another type at each use, and a rule is checked at the literal's type arguments"
	for _, tc := range []struct {
		name, src string
		want      []string
	}{
		{"a generic function's result, the named literal", "fn empty<T>() -> Short<T>\n    Short[]\nend\n", []string{short}},
		{"a generic function's result, the unnamed literal", "fn empty<T>() -> Short<T>\n    []\nend\n", []string{short}},
		{"a generic function's result, the call form", "fn empty<T>() -> Short<T>\n    Short([])\nend\n", []string{short}},
		{"a generic function's binding", "fn empty<T>() -> Short<T>\n    e: Short<T> = []\n    e\nend\n", []string{short}},
		{"a generic function's result, a subtype", "fn empty<T>() -> Few<T>\n    []\nend\n", []string{few}},
		{"a generic function's result, a subtype's named literal", "fn empty<T>() -> Few<T>\n    Few[]\nend\n", []string{few}},
		{"a generic type's rule", "type Wee<T> Short<T>\n    when fn s -> s != Short[]\nend\n", []string{short}},
		{"a generic subtype's rule", "subtype Wee<T> Few<T>\n    when fn s -> s != Few[]\nend\n", []string{few}},
		{"the default of a generic struct's field", "struct Box<T>\n    items: Short<T> = Short[]\n    n:     Int\nend\n", []string{short}},
		{"the default of a generic struct's field, a subtype", "struct Box<T>\n    items: Few<T> = []\n    n:     Int\nend\n", []string{few}},
		{"nested in a literal, one error each", "fn two<T>() -> List<Short<T>>\n    [Short[], Short[]]\nend\n", []string{short, short}},
		{"nested in a variant", "fn one<T>() -> Option<Short<T>>\n    Some(Short[])\nend\n", []string{short}},
		{"an impl function of a generic type", "struct Bag<T>\n    n: Int\n\n    fn none(_bag: Bag<T>) -> Short<T>\n        Short[]\n    end\nend\n", []string{short}},
		{"an interface impl for a generic type", "interface Zero\n    fn zero() -> self\nend\n\nimpl Zero for Short<T>\n    fn zero() -> Short<T>\n        Short[]\n    end\nend\n", []string{short}},
		{"a nested generic function", "fn outer() -> Int\n    fn inner<T>() -> Short<T>\n        Short[]\n    end\n    Short(xs) = inner<Int>()\n    List.length(xs)\nend\n", []string{short}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(openLiteralDecls + tc.src)
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			var got []string
			for _, e := range errs {
				got = append(got, e.Message)
				if e.Code != analysis.OpenLiteralCode {
					t.Errorf("error %q has code %q, want %q", e.Message, e.Code, analysis.OpenLiteralCode)
				}
			}
			if !slices.Equal(got, tc.want) {
				t.Fatalf("errors %q, want %q", got, tc.want)
			}
			if recs := recordedChecks(fa); len(recs) != 0 {
				t.Errorf("the refused literal is still recorded for a check: %q", recs)
			}
		})
	}
}

// The help names a form that checks: `option_from` of the literal's type.
func TestOpenLiteral_TheHelpNamesOptionFrom(t *testing.T) {
	_, errs := checkSubtypeLits(openLiteralDecls + "fn empty<T>() -> Short<T>\n    Short[]\nend\n")
	const want = "build the value with `Short.option_from(...)`, an `Option<Short<T>>`, which checks the rule when the program runs"
	if len(errs) != 1 || len(errs[0].Hints) != 1 || errs[0].Hints[0] != want {
		t.Fatalf("errors %v, want one whose help is %q", errs, want)
	}
}

// What the help names checks, a rule written without a literal of the
// parameter's type checks, and a literal in a generic body whose type names
// no parameter is recorded for its check as anywhere.
func TestOpenLiteral_ClosedLiteralsAndOptionFromCheck(t *testing.T) {
	for _, tc := range []struct {
		name, src string
		want      []string
	}{
		{"option_from in a generic function", "fn empty<T>() -> Option<Short<T>>\n    Short.option_from([])\nend\n", nil},
		{"a generic type's rule that takes its value apart", "type Wee<T> Short<T>\n    when fn Short(xs) -> not Iter.empty?(xs)\nend\n", nil},
		{"a generic subtype's rule that compares with an unnamed literal", "subtype Wee<T> Few<T>\n    when fn s -> s != []\nend\n", nil},
		{"a literal at fixed arguments in a generic function", "fn fixed<T>(_x: T) -> Short<Int>\n    Short[1]\nend\n", []string{"Short<Int>: Short<Int>"}},
		{"a literal at fixed arguments, a subtype", "fn fixed<T>(_x: T) -> Few<String>\n    [\"a\"]\nend\n", []string{"Few<String>: Few<String>"}},
		{"a literal whose argument nothing decides", "fn main()\n    _a = Short[]\nend\n", []string{"Short<Int>: Short<Int>"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(openLiteralDecls + tc.src)
			if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedChecks(fa); !slices.Equal(got, tc.want) {
				t.Fatalf("recorded %q, want %q", got, tc.want)
			}
		})
	}
}
