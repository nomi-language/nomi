package analysis_test

import (
	"testing"
)

// An interface default bounded by `where self: Distinct<T>` that builds
// with `self(x)` is not available to a type built only through a check of
// a rule (spec §12 *Defaults over distinct types*): `self(x)`
// checks no rule. The impl writes the function. A default that only takes
// `self` apart stays the type's.

const distinctDefaultDecls = `interface Scaled
    fn scale(self(n), by: Int) -> self where self: Distinct<Int>
        self(n * by)
    end

    fn label(self(n)) -> String where self: Distinct<Int>
        "${n} units"
    end
end

interface Labeled
    fn label(self(n)) -> String where self: Distinct<Int>
        "${n} units"
    end
end

interface Mapped
    fn all(_x: self, ns: List<Int>) -> List<self> where self: Distinct<Int>
        ns |> Iter.map(self) |> Iter.to_list()
    end
end

interface Counted
    fn next(self(x)) -> self where self: Distinct<PositiveInt>
        self(x)
    end
end

interface Rebuilt<T>
    fn again(self(x)) -> self where self: Distinct<T>
        self(x)
    end
end

type Percent Int
    when fn n -> n >= 0 and n <= 100
end

type Half Percent
    when fn Percent(n) -> n <= 50
end

type Count PositiveInt end

type Share Percent end

type Meters Int end

subtype Port Int
    when fn p -> p > 0
end

subtype Short Meters
    when fn Meters(n) -> n < 30
end

`

func TestDistinctDefault_ATypeWithARuleGetsNoDefaultThatBuildsIt(t *testing.T) {
	refused := func(recv, why, iface, fn string) string {
		return "`" + recv + "` " + why + ", so it can't use `" + iface + "." + fn + "`'s default, which builds one with `self(...)` and checks no rule; write `fn " + fn + "` in this impl"
	}
	for _, tc := range []struct{ name, impl, want string }{
		{"a validated type, in its own file", "impl Scaled for Percent\nend\n", refused("Percent", "has a rule", "Scaled", "scale")},
		{"a default that names `self` as a function", "impl Mapped for Percent\nend\n", refused("Percent", "has a rule", "Mapped", "all")},
		{"a type with a rule over a validated type", "impl Rebuilt<Percent> for Half\nend\n", refused("Half", "has a rule", "Rebuilt", "again")},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(distinctDefaultDecls + tc.impl)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
}

// What breaks no rule is admitted: a default that only reads, the function
// written in the impl, which overrides nothing though the default is
// final, a type with no rule, and a type with no rule over a validated
// type or a subtype, which `self(x)` builds from a value of that type.
func TestDistinctDefault_WhatBreaksNoRuleIsAdmitted(t *testing.T) {
	for _, tc := range []struct{ name, impl string }{
		{"a default that only takes `self` apart", "impl Labeled for Percent\nend\n"},
		{"the function written in the impl", "impl Scaled for Percent\n    fn scale(Percent(n): Percent, by: Int) -> Percent\n        Percent.option_from(n * by) |> Option.with_default(Percent(100))\n    end\nend\n"},
		{"a type with no rule", "impl Scaled for Meters\nend\n"},
		{"a type with no rule over a validated type", "impl Rebuilt<Percent> for Share\nend\n"},
		{"a type with no rule over a subtype", "impl Counted for Count\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if _, errs := checkSubtypeLits(distinctDefaultDecls + tc.impl); len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
		})
	}
}

// A subtype implements no interface, so no default builds one: an impl
// for it is refused, and a call on a subtype of a type that has the
// default answers the type, which is no value of the subtype.
func TestDistinctDefault_NoDefaultBuildsASubtype(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"an impl for a subtype", "impl Scaled for Port\nend\n",
			"a subtype implements no interface of its own: `Port` is an Int at run time and has Int's impls"},
		{"the default of the type a subtype narrows", "impl Scaled for Meters\nend\n\nfn f(s: Short) -> Short\n    Scaled.scale(s, 2)\nend\n",
			"return type mismatch: expected Short, got Meters"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(distinctDefaultDecls + tc.src)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			// One error: an impl refused whole reports nothing it lacks.
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
}
