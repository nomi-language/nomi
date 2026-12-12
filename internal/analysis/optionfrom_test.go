package analysis_test

import (
	"strings"
	"testing"
)

// `OptionFrom` (spec §12 *OptionFrom*): a `type` with a rule in its chain
// implements `OptionFrom` of its base, which cannot be written by hand; impls
// from other source types are the program's.

const optionFromDecls = `type Percent Int
    when fn n -> n >= 0 and n <= 100
end

type Celsius Float
    when fn c -> c >= -273.15
end

type Kelvin Float
    when fn k -> k >= 0.0
end

impl OptionFrom<Celsius> for Kelvin
    fn option_from(Celsius(c)) -> Option<Kelvin>
        Kelvin.option_from(c + 273.15)
    end
end

enum Weekday
    Monday
    Tuesday
end

impl OptionFrom<Int> for Weekday
    fn option_from(value: Int) -> Option<Weekday>
        case value
            1 -> Some(Weekday.Monday)
            2 -> Some(Weekday.Tuesday)
            _ -> None
        end
    end
end

fn load<T>(n: Int) -> Option<T> where T: OptionFrom<Int>
    T.option_from(n)
end

`

func TestOptionFrom_Accepted(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"a rule's type through an OptionFrom bound", "fn f() -> Option<Percent>\n    load(7)\nend\n"},
		{"a type over a subtype through an OptionFrom bound", "fn f() -> Option<UserId>\n    load(7)\nend\n"},
		{"a rule that reads a name `value`", "once value = 5\n\ntype Under Int\n    when fn n -> n < value\nend\n\nfn f() -> Option<Under>\n    load(3)\nend\n"},
		{"a generic validated type", "type Short<T> List<T>\n    when fn xs -> List.length(xs) < 3\nend\n\nfn take<T>(xs: List<Int>) -> Option<T> where T: OptionFrom<List<Int>>\n    T.option_from(xs)\nend\n\nfn f() -> Option<Short<Int>>\n    take([1])\nend\n"},
		{"a hand-written impl on an enum", "fn f() -> Option<Weekday>\n    load(2)\nend\n"},
		{"option_from resolves by argument type", "fn f(c: Celsius) -> (Option<Kelvin>, Option<Kelvin>)\n    (Kelvin.option_from(c), Kelvin.option_from(3.0))\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if errs := checkSubtypeDecls(t, optionFromDecls+tc.src); len(errs) > 0 {
				t.Fatalf("errors: %v", errs)
			}
		})
	}
}

func TestOptionFrom_Rejected(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"a type with no rule fails the bound", "fn f() -> Option<Plain>\n    load(7)\nend\n",
			"Plain does not implement OptionFrom<Int> (required by `where T: OptionFrom<Int>`)"},
		{"a type over a prelude type that is no subtype has no option_from", "type Ord2 Ordering end\n\nfn f() -> Option<Ord2>\n    Ord2.option_from(Ordering.Less)\nend\n",
			"type 'Ord2' has no member 'option_from'"},
		{"nor an OptionFrom impl", "type Ord2 Ordering end\n\nfn take<T>(o: Ordering) -> Option<T> where T: OptionFrom<Ordering>\n    T.option_from(o)\nend\n\nfn f() -> Option<Ord2>\n    take(Ordering.Less)\nend\n",
			"Ord2 does not implement OptionFrom<Ordering>"},
		{"the rule's impl written by hand", "impl OptionFrom<Int> for Percent\n    fn option_from(_value: Int) -> Option<Percent>\n        None\n    end\nend\n",
			"`OptionFrom<Int>` for Percent is supplied by its rule and cannot be implemented; every `type` with a rule over Int satisfies `OptionFrom<Int>` automatically — remove this `impl OptionFrom<Int> for Percent`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			errs := checkSubtypeDecls(t, optionFromDecls+tc.src)
			var msgs []string
			for _, e := range errs {
				if strings.HasPrefix(diagText(e), tc.want) {
					return
				}
				msgs = append(msgs, diagText(e))
			}
			if len(errs) == 0 {
				t.Fatalf("the checker accepts this; want %q", tc.want)
			}
			t.Fatalf("errors = %q, want one reading %q", msgs, tc.want)
		})
	}
}
