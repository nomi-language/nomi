package analysis_test

import (
	"strings"
	"testing"
)

// The call form of a generic subtype or `type` builds the instance its
// position expects, where that is an instance of the type with every
// argument decided, as an unnamed literal there does (spec §4 *Distinct
// Types*, *Generic subtypes*): the value is checked against what that
// instance wraps. Anywhere else the value solves the type arguments.

const expectedArgsDecls = `subtype Short<T> List<T> when fn xs -> List.length(xs) < 3

subtype Sorted2<T> (T, T) where T: Comparable when fn p -> p.first <= p.second

type Loud<T> List<T> when fn xs -> not Iter.is_empty(xs)

type Tagged<T> (String, T)

type Ids<T> List<T>

struct Box
    held: Short<PositiveInt>
end

fn total(xs: Short<PositiveInt>) -> Int
    Iter.sum(xs)
end

fn count<T>(xs: Short<T>) -> Int
    List.length(xs)
end

`

func TestDistinctExpectedArgs_TheCallFormBuildsTheInstanceExpected(t *testing.T) {
	for _, tc := range []struct {
		name, src string
		types     []string
	}{
		{"a typed binding", "fn main()\n    _a: Short<PositiveInt> = Short([1, 2])\nend\n",
			[]string{"PositiveInt", "PositiveInt", "Short<PositiveInt>"}},
		{"an argument", "fn main()\n    _a = total(Short([1, 2]))\nend\n",
			[]string{"PositiveInt", "PositiveInt", "Short<PositiveInt>"}},
		{"a field", "fn main()\n    _a = Box{held: Short([3])}\nend\n", []string{"PositiveInt", "Short<PositiveInt>"}},
		{"a result", "fn f() -> Short<Float>\n    Short([1.5])\nend\n", []string{"Short<Float>"}},
		{"an element of a list", "fn main()\n    _a: List<Short<PositiveInt>> = [Short([1])]\nend\n",
			[]string{"PositiveInt", "Short<PositiveInt>"}},
		{"an argument of a generic call", "fn main()\n    _a: Option<Short<PositiveInt>> = Some(Short([4]))\nend\n",
			[]string{"PositiveInt", "Short<PositiveInt>"}},
		{"a subtype of a tuple", "fn main()\n    _a: Sorted2<PositiveInt> = Sorted2((1, 2))\n    _b: Sorted2<PositiveInt> = Sorted2(1, 2)\nend\n",
			[]string{"PositiveInt", "PositiveInt", "PositiveInt", "PositiveInt", "Sorted2<PositiveInt>", "Sorted2<PositiveInt>"}},
		{"a validated type", "fn main()\n    _a: Loud<PositiveInt> = Loud([1])\nend\n", []string{"Loud<PositiveInt>", "PositiveInt"}},
		{"a type over a tuple", "fn main()\n    _a: Tagged<PositiveInt> = Tagged((\"n\", 1))\n    _b: Tagged<PositiveInt> = Tagged(\"n\", 1)\nend\n",
			[]string{"PositiveInt", "PositiveInt"}},
		{"a type over a list", "fn main()\n    _a: Ids<PositiveInt> = Ids([1, 2])\nend\n", []string{"PositiveInt", "PositiveInt"}},
		{"a value that converts to the instance's elements", "fn f(p: PositiveInt) -> Ids<Int>\n    Ids([p])\nend\n", nil},
		{"no instance expected", "fn main()\n    _a = Short([1, 2])\nend\n", []string{"Short<Int>"}},
		{"an open instance expected", "fn main()\n    _a = count(Short([\"a\"]))\nend\n", []string{"Short<String>"}},
		{"type arguments written", "fn main()\n    _a: Short<Int> = Short<Int>([1, 2])\nend\n", []string{"Short<Int>"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(expectedArgsDecls + tc.src)
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedLiterals(t, fa); strings.Join(got, ", ") != strings.Join(tc.types, ", ") {
				t.Fatalf("recorded literals of %q, want %q", got, tc.types)
			}
		})
	}
}

// The value is checked against the instance expected: one that does not
// fit is an error at the value, and type arguments written at the call
// still name the instance it builds.
func TestDistinctExpectedArgs_TheValueIsCheckedAgainstTheInstance(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"elements of another type", "fn main()\n    _a: Short<String> = Short([1])\nend\n",
			"list element type mismatch: expected String, got Int"},
		{"a computed element", "fn f(n: Int) -> Ids<PositiveInt>\n    Ids([n])\nend\n",
			"list element type mismatch: expected PositiveInt, got Int"},
		{"a tuple of another type", "fn main()\n    _a: Tagged<String> = Tagged((\"n\", 1))\nend\n",
			"cannot unify String with Int"},
		{"an element of another type", "fn main()\n    _a: Tagged<String> = Tagged(\"n\", 1)\nend\n",
			"element 2 of Tagged: expected String, got Int"},
		{"type arguments written that name another instance", "fn main()\n    _a: Short<PositiveInt> = Short<Int>([1, 2])\nend\n",
			"type mismatch: expected Short<PositiveInt>, got Short<Int>"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(expectedArgsDecls + tc.src)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
}
