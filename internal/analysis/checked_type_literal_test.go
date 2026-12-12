package analysis_test

import (
	"slices"
	"strings"
	"testing"
)

// A `type` with a rule in its chain over a collection, a validated type
// or a `type` over a subtype, has the literals a plain `type` over that
// collection has (spec §4 *Validated types*): the named literal and the
// unnamed literal where the type is expected. Each is recorded for the
// check of the rules (FileAnalysis.SubtypeLiterals) or, with a part
// computed when the program runs, refused with the help that names
// `option_from`. A literal of a `type` over a std non-empty collection needs
// no literal parts where its shape proves it holds something.

const checkedTypeLitDecls = `subtype Pair List<Int>
    when fn xs -> List.length(xs) == 2
end

type Ids NonEmptyList<Int> end

type Two Pair end

type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

type Path Vector<Int>
    when fn v -> Vector.length(v) < 3
end

type Tags NonEmptySet<String> end

type Kvs Map<String, Int>
    when fn m -> Map.size(m) < 2
end

type Scores NonEmptyMap<String, Int> end

type Loud<T> List<T>
    when fn xs -> not Iter.empty?(xs)
end

type UserId PositiveInt end

fn count(ids: Ids) -> Int
    Ids(xs) = ids
    List.length(xs)
end

`

func TestCheckedTypeLiteral_IsRecordedForItsRules(t *testing.T) {
	for _, tc := range []struct {
		name, src string
		types     []string
	}{
		{"the named literal of a type over a std non-empty list", "fn main()\n    _a = Ids[1, 2]\nend\n", []string{"Ids"}},
		{"the unnamed literal where it is expected", "fn main()\n    _a: Ids = [1, 2]\nend\n", []string{"Ids"}},
		{"an argument", "fn main()\n    _a = count([1, 2])\nend\n", []string{"Ids"}},
		{"an empty literal, which its rule refuses", "fn main()\n    _a = Ids[]\n    _b: Ids = []\nend\n", []string{"Ids", "Ids"}},
		{"a type over a subtype", "fn main()\n    _a = Two[1, 2]\n    _b: Two = [1, 2]\nend\n", []string{"Two", "Two"}},
		{"a validated type over a list", "fn main()\n    _a = Few[1, 2]\n    _b: Few = [1]\n    _c = Few[]\nend\n", []string{"Few", "Few", "Few"}},
		{"a validated type over a vector", "fn main()\n    _a = Path[1, 2]\n    _b: Path = [1]\nend\n", []string{"Path", "Path"}},
		{"a type over a std non-empty set", "fn main()\n    _a = Tags[\"a\"]\n    _b: Tags = [\"b\"]\nend\n", []string{"Tags", "Tags"}},
		{"a validated type over a map", "fn main()\n    _a = Kvs{\"a\" => 1}\n    _b: Kvs = {\"a\" => 1}\nend\n", []string{"Kvs", "Kvs"}},
		{"the empty map of a validated type", "fn main()\n    _a = Kvs{}\n    _b: Kvs = {}\nend\n", []string{"Kvs", "Kvs"}},
		{"a type over a std non-empty map", "fn main()\n    _a = Scores{\"a\" => 1}\n    _b: Scores = {\"a\" => 1}\nend\n", []string{"Scores", "Scores"}},
		{"a generic validated type", "fn main()\n    _a = Loud[1, 2]\n    _b: Loud<String> = [\"x\"]\nend\n", []string{"Loud<Int>", "Loud<String>"}},
		{"a type over a subtype, by a tuple's elements", "subtype Asc (Int, Int)\n    when fn p -> p.first <= p.second\nend\n\ntype Ends Asc end\n\nfn main()\n    _a = Ends(1, 2)\n    _b = Ends((1, 2))\nend\n", []string{"Asc", "Ends"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(checkedTypeLitDecls + tc.src)
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedLiterals(t, fa); strings.Join(got, ", ") != strings.Join(tc.types, ", ") {
				t.Fatalf("recorded literals of %q, want %q", got, tc.types)
			}
		})
	}
}

// A literal of a `type` over a std non-empty collection that adds no rule
// holds something by its shape when it writes an element or spreads a
// value that holds something: it checks with nothing to run.
func TestCheckedTypeLiteral_AShapeThatHoldsSomethingNeedsNoLiteralParts(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"a named literal", "fn f(n: Int) -> Ids\n    Ids[n, 2]\nend\n"},
		{"an unnamed literal", "fn f(n: Int) -> Ids\n    [n]\nend\n"},
		{"an element beside a spread", "fn f(xs: List<Int>, n: Int) -> Ids\n    [..xs, n]\nend\n"},
		{"a spread that holds something", "fn f(xs: NonEmptyList<Int>, ys: List<Int>) -> Ids\n    [..xs, ..ys]\nend\n"},
		{"a set", "fn f(s: String) -> Tags\n    Tags[s]\nend\n"},
		{"a map", "fn f(n: Int) -> Scores\n    Scores{\"a\" => n}\nend\n"},
		{"an unnamed map", "fn f(n: Int) -> Scores\n    {\"a\" => n}\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(checkedTypeLitDecls + tc.src)
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := recordedLiterals(t, fa); len(got) != 0 {
				t.Fatalf("recorded literals of %q, want none: the shape proves the rule", got)
			}
		})
	}
}

// A part computed when the program runs is refused at the part, and a
// literal of only spreads that may all be empty at the literal. None is
// admitted, and none is recorded.
func TestCheckedTypeLiteral_AComputedPartIsRefused(t *testing.T) {
	part := func(name, what string) string {
		return name + " is a validated type: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `" + what + "` is not"
	}
	const fewHelp = "build a Few from values known only when the program runs with `Few.option_from(...)`, an `Option<Few>`, which checks `fn xs -> List.length(xs) < 3`"
	for _, tc := range []struct{ name, src, at, want, help string }{
		{"a named literal", "fn f(n: Int) -> Few\n    Few[1, n]\nend\n", "n]", part("Few", "n"), fewHelp},
		{"an unnamed literal", "fn f(n: Int) -> Few\n    [1, n]\nend\n", "n]", part("Few", "n"), fewHelp},
		{"a spread", "fn f(xs: List<Int>) -> Few\n    [..xs, 1]\nend\n", "xs, 1]", part("Few", "xs"), fewHelp},
		{"a vector", "fn f(n: Int) -> Path\n    Path[n]\nend\n", "n]", part("Path", "n"),
			"build a Path from values known only when the program runs with `Path.option_from(...)`, an `Option<Path>`, which checks `fn v -> Vector.length(v) < 3`"},
		{"a map's value", "fn f(n: Int) -> Kvs\n    Kvs{\"a\" => n}\nend\n", "n}", part("Kvs", "n"),
			"build a Kvs from values known only when the program runs with `Kvs.option_from(...)`, an `Option<Kvs>`, which checks `fn m -> Map.size(m) < 2`"},
		{"a generic validated type", "fn f(n: Int) -> Loud<Int>\n    Loud[n]\nend\n", "n]", part("Loud", "n"),
			"build a Loud from values known only when the program runs with `Loud.option_from(...)`, an `Option<Loud<Int>>`, which checks `fn xs -> not Iter.empty?(xs)`"},
		{"a type over a subtype with a rule of its own", "fn f(n: Int) -> Two\n    Two[1, n]\nend\n", "n]", part("Two", "n"),
			"build a Two from values known only when the program runs with `Two.option_from(...)`, an `Option<Two>`, which checks the rules of Pair"},
		{"a type over a subtype, where it is expected", "fn f(n: Int) -> Two\n    [1, n]\nend\n", "n]", part("Two", "n"),
			"build a Two from values known only when the program runs with `Two.option_from(...)`, an `Option<Two>`, which checks the rules of Pair"},
		{"only spreads that may be empty", "fn f(xs: List<Int>, ys: List<Int>) -> Ids\n    [..xs, ..ys]\nend\n", "[..xs",
			"`[..xs, ..ys]` may be empty, and a NonEmptyList holds something: none of its spreads holds something, and it writes no element",
			"write an element beside the spread, spread a NonEmptyList, or check the value with `Ids.option_from(...)`, an `Option<Ids>`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := checkedTypeLitDecls + tc.src
			fa, errs := checkSubtypeLits(src)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
			if !slices.Contains(errs[0].Hints, tc.help) {
				t.Errorf("help %q, want it to hold %q", errs[0].Hints, tc.help)
			}
			if line, col := sourcePos(t, src, tc.at); errs[0].Line != line || errs[0].Col != col {
				t.Errorf("reported at %d:%d, want %d:%d", errs[0].Line, errs[0].Col, line, col)
			}
			if got := recordedLiterals(t, fa); len(got) != 0 {
				t.Errorf("recorded literals of %q, want none", got)
			}
		})
	}
}

// A name whose type is built on no collection of the literal's shape is
// reported as it was: a `type` over a subtype of an Int has no bracket
// literal, and one over a subtype of a list no brace literal.
func TestCheckedTypeLiteral_OtherShapesAreRefused(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"a type over a subtype of an Int", "_a = UserId[1]",
			"UserId wraps PositiveInt, not a list; type-prefixed list literal requires `type UserId List<T>`"},
		{"a type over a subtype of a list before braces", `_a = Ids{"a" => 1}`,
			"Ids wraps NonEmptyList<Int>, not a map; type-prefixed map literal requires `type Ids Map<K, V>`"},
		{"a list where a type over a subtype of a map is expected", "_a: Scores = [1]",
			"type mismatch: expected Scores, got List<Int>"},
		{"a computed list where the type is expected", "xs = [1]\n    _a: Ids = xs",
			"type mismatch: expected Ids, got List<Int>"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(checkedTypeLitDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
}
