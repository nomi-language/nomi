package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A `type` with a rule in its chain over a collection (spec §4
// *Validated types*) is built by the named literal and by the unnamed
// literal where the type is expected, and no literal builds one that
// breaks a rule: each is checked when the program is compiled, and one
// with a part computed when the program runs does not compile.

const checkedTypes = `subtype Pair List<Int>
    when fn xs -> List.length(xs) == 2
end

subtype Duo NonEmptyList<Int>
    when fn xs -> List.length(xs) == 2
end

type Ids NonEmptyList<Int> end

type Two Pair end

type Both Duo end

type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

type Path Vector<Int>
    when fn v -> Vector.length(v) < 3
end

type Tags Set<String>
    when fn s -> Set.size(s) < 2
end

type Kvs Map<String, Int>
    when fn m -> Map.size(m) < 2
end

type Filled Map<String, Int>
    when fn m -> Map.size(m) > 0
end

type Scores NonEmptyMap<String, Int> end

type Loud<T> List<T>
    when fn xs -> not Iter.empty?(xs)
end

`

func TestCheckedTypeLiteral_LiteralsThatKeepTheRulesRun(t *testing.T) {
	p, err := LoadSource("main", "import std::io\n\n"+checkedTypes+`fn main()
    io.inspect(Ids[1, 2])
    a: Ids = [1, 2]
    io.inspect(a)
    n = 7
    io.inspect(Ids[n, 8])
    b: Ids = [n]
    io.inspect(b)
    io.inspect(Two[1, 2])
    d: Two = [3, 4]
    io.inspect(d)
    io.inspect(Few[1, 2])
    e: Few = [1]
    io.inspect(e)
    io.inspect(Few[])
    io.inspect(Path[1, 2])
    f: Path = [1]
    io.inspect(f)
    io.inspect(Tags["a"])
    g: Tags = ["b"]
    io.inspect(g)
    io.inspect(Kvs{"a" => 1})
    h: Kvs = {"a" => 1}
    io.inspect(h)
    io.inspect(Kvs{})
    i: Kvs = {}
    io.inspect(i)
    io.inspect(Scores{"a" => 1})
    j: Scores = {"a" => n}
    io.inspect(j)
    io.inspect(Loud["x", "y"])
    k: Loud<Int> = [1]
    io.inspect(k)
end
`)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`Ids([1, 2])`,
		`Ids([1, 2])`,
		`Ids([7, 8])`,
		`Ids([7])`,
		`Two([1, 2])`,
		`Two([3, 4])`,
		`Few([1, 2])`,
		`Few([1])`,
		`Few([])`,
		`Path(Vector[1, 2])`,
		`Path(Vector[1])`,
		`Tags(Set["a"])`,
		`Tags(Set["b"])`,
		`Kvs({"a" => 1})`,
		`Kvs({"a" => 1})`,
		`Kvs({})`,
		`Kvs({})`,
		`Scores({"a" => 1})`,
		`Scores({"a" => 7})`,
		`Loud(["x", "y"])`,
		`Loud([1])`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}

// Each literal that breaks a rule is the one error at the literal, named
// or unnamed: the type's own rule, the rule of the subtype it wraps, and
// the rule of a subtype further up.
func TestCheckedTypeLiteral_NoLiteralBuildsOneThatBreaksARule(t *testing.T) {
	const few = "this Few literal breaks its rule: `fn xs -> List.length(xs) < 3` is false"
	const ids = "this Ids literal breaks the rule of NonEmptyList<Int>: Ids wraps NonEmptyList<Int>, and its rule `fn list -> not Iter.empty?(list)` is false"
	const two = "this Two literal breaks the rule of Pair: Two wraps Pair, and its rule `fn xs -> List.length(xs) == 2` is false"
	const kvs = "this Kvs literal breaks its rule: `fn m -> Map.size(m) < 2` is false"
	const filled = "this Filled literal breaks its rule: `fn m -> Map.size(m) > 0` is false"
	for _, tc := range []struct{ name, body, want string }{
		{"a named list", "    dbg Few[1, 2, 3]\n", few},
		{"an unnamed list", "    a: Few = [1, 2, 3]\n    dbg a\n", few},
		{"the call form", "    dbg Few([1, 2, 3])\n", few},
		{"a named list of a type over a std non-empty list", "    dbg Ids[]\n", ids},
		{"an unnamed list of a type over a std non-empty list", "    a: Ids = []\n    dbg a\n", ids},
		{"a named list of a type over a subtype", "    dbg Two[1, 2, 3]\n", two},
		{"an unnamed list of a type over a subtype", "    a: Two = [1]\n    dbg a\n", two},
		{"the rule of a subtype above the one a type wraps", "    dbg Both[]\n",
			"this Both literal breaks the rule of NonEmptyList<Int>: Both wraps Duo, which is a subtype of NonEmptyList<Int>, and its rule `fn list -> not Iter.empty?(list)` is false"},
		{"a named vector", "    dbg Path[1, 2, 3]\n", "this Path literal breaks its rule: `fn v -> Vector.length(v) < 3` is false"},
		{"an unnamed vector", "    a: Path = [1, 2, 3]\n    dbg a\n", "this Path literal breaks its rule: `fn v -> Vector.length(v) < 3` is false"},
		{"a named set", "    dbg Tags[\"a\", \"b\"]\n", "this Tags literal breaks its rule: `fn s -> Set.size(s) < 2` is false"},
		{"an unnamed set", "    a: Tags = [\"a\", \"b\"]\n    dbg a\n", "this Tags literal breaks its rule: `fn s -> Set.size(s) < 2` is false"},
		{"a named map", "    dbg Kvs{\"a\" => 1, \"b\" => 2}\n", kvs},
		{"an unnamed map", "    a: Kvs = {\"a\" => 1, \"b\" => 2}\n    dbg a\n", kvs},
		{"a named empty map", "    dbg Filled{}\n", filled},
		{"an unnamed empty map", "    a: Filled = {}\n    dbg a\n", filled},
		{"a named empty map of a type over a std non-empty map", "    dbg Scores{}\n",
			"this Scores literal breaks the rule of NonEmptyMap<String, Int>: Scores wraps NonEmptyMap<String, Int>, and its rule `fn m -> Map.size(m) > 0` is false"},
		{"a generic validated type", "    a: Loud<Int> = []\n    dbg a\n", "this Loud<Int> literal breaks its rule: `fn xs -> not Iter.empty?(xs)` is false"},
		{"an element of a list", "    a: List<Few> = [[1], [1, 2, 3]]\n    dbg a\n", few},
		{"an argument of a generic call", "    a: Option<Few> = Some([1, 2, 3])\n    dbg a\n", few},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, checkedTypes+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A literal with a part the program computes does not compile, named or
// unnamed, and neither does a computed collection where the type is
// expected.
func TestCheckedTypeLiteral_AComputedLiteralDoesNotCompile(t *testing.T) {
	part := func(name string) string {
		return name + " is a validated type: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not"
	}
	for _, tc := range []struct{ name, body, want, help string }{
		{"a named list", "    dbg Few[1, n]\n", part("Few"), "`Few.option_from(...)`"},
		{"an unnamed list", "    a: Few = [n]\n    dbg a\n", part("Few"), "`Few.option_from(...)`"},
		{"a named vector", "    dbg Path[n]\n", part("Path"), "`Path.option_from(...)`"},
		{"a named map", "    dbg Kvs{\"a\" => n}\n", part("Kvs"), "`Kvs.option_from(...)`"},
		{"an unnamed map", "    a: Kvs = {\"a\" => n}\n    dbg a\n", part("Kvs"), "`Kvs.option_from(...)`"},
		{"a type over a subtype", "    dbg Two[1, n]\n", part("Two"), "`Two.option_from(...)`"},
		{"a generic validated type", "    dbg Loud[n]\n", part("Loud"), "`Loud.option_from(...)`"},
		{"a computed list where the type is expected", "    xs = [n]\n    a: Few = xs\n    dbg a\n",
			"type mismatch: expected Few, got List<Int>", "`Few.option_from(...)`"},
		{"a computed list where a type over a subtype is expected", "    xs = [n]\n    a: Ids = xs\n    dbg a\n",
			"type mismatch: expected Ids, got List<Int>", "`Ids.option_from(...)`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, checkedTypes+"fn main()\n    n = 4\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Fatalf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
			if help := strings.Join(ds[0].Hints, "\n"); !strings.Contains(help, tc.help) {
				t.Errorf("help = %q, want it to name %s", help, tc.help)
			}
		})
	}
}
