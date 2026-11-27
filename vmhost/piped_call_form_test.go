package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A literal piped into the call form of a subtype or of a type with a rule
// is the literal the call form takes (spec §8 *Pipes*): it is checked
// against the rule when the program is compiled and the program runs, by the
// type's own name and through an enum that embeds it.
func TestPipe_ALiteralPipedIntoACallFormIsCheckedAndRuns(t *testing.T) {
	const decls = `type Few List<Int> when fn xs -> List.length(xs) < 3

type Percent Int when fn n -> n <= 100

type Short<T> List<T> when fn xs -> List.length(xs) < 4

type Tiny<T> Short<T> when fn Short(xs) -> List.length(xs) < 2

subtype Asc (Int, Int) when fn p -> p.first <= p.second

subtype Pair List<Int> when fn xs -> List.length(xs) == 2

struct Point
    x: Int
    y: Int
end

subtype Right Point when fn p -> p.x >= 0

enum Held
    embeds Few
    embeds Percent
end

`
	const sound = `fn main()
    dbg [1] |> Few()
    dbg [] |> Few()
    dbg Short["a"] |> Tiny()
    dbg ["b"] |> Tiny()
    dbg [1.5] |> Short<Float>()
    dbg (1, 2) |> Asc()
    dbg [1, 2] |> Pair()
    dbg {x: 1, y: 2} |> Right()
    dbg [2] |> Held.Few()
    dbg 50 |> Held.Percent()
    h: Held = [3] |> Held.Few()
    dbg h
    p: Option<Pair> = Some([4, 5] |> Pair())
    dbg p
end
`
	p, err := LoadSource("main", decls+sound)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 26: [1] |> Few() = Few([1])`,
		`dbg line 27: [] |> Few() = Few([])`,
		`dbg line 28: Short["a"] |> Tiny() = Tiny(Short(["a"]))`,
		`dbg line 29: ["b"] |> Tiny() = Tiny(Short(["b"]))`,
		`dbg line 30: [1.5] |> Short<Float>() = Short([1.5])`,
		`dbg line 31: (1, 2) |> Asc() = (1, 2)`,
		`dbg line 32: [1, 2] |> Pair() = [1, 2]`,
		`dbg line 33: {x: 1, y: 2} |> Right() = Point{x: 1, y: 2}`,
		`dbg line 34: [2] |> Held.Few() = Few([2])`,
		`dbg line 35: 50 |> Held.Percent() = Percent(50)`,
		`dbg line 37: h = Few([3])`,
		`dbg line 39: p = Some([4, 5])`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	for _, tc := range []struct{ name, body, want string }{
		{"a list that breaks a validated type's rule", "dbg [1, 2, 3] |> Few()",
			"this Few literal breaks its rule: `fn xs -> List.length(xs) < 3` is false"},
		{"through an enum that embeds the type", "dbg [1, 2, 3] |> Held.Few()",
			"this Few literal breaks its rule: `fn xs -> List.length(xs) < 3` is false"},
		{"a number through an enum that embeds the type", "dbg 150 |> Held.Percent()",
			"150 is not a Percent: `fn n -> n <= 100` is false"},
		{"a tuple that breaks a subtype's rule", "dbg (2, 1) |> Asc()",
			"this Asc literal breaks its rule: `fn p -> p.first <= p.second` is false"},
		{"a list that breaks a subtype's rule", "dbg [1] |> Pair()",
			"this Pair literal breaks its rule: `fn xs -> List.length(xs) == 2` is false"},
		{"the inner type's rule under a type over it", `dbg ["a", "b", "c", "d"] |> Tiny()`,
			"this Tiny<String> literal breaks the rule of Short<String>: Tiny<String> wraps Short<String>, and its rule `fn xs -> List.length(xs) < 4` is false"},
		{"a computed list", "xs = [1]\n    dbg xs |> Few()",
			"Few(...) takes a literal: Few is a validated type, and a List<Int> computed when the program runs may not satisfy its rule `fn xs -> List.length(xs) < 3`"},
		{"a computed tuple", "t = (1, 2)\n    dbg t |> Asc()",
			"Asc() takes a literal: Asc is a subtype, and a (Int, Int) computed when the program runs may not satisfy its rule"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+"fn main()\n    "+tc.body+"\nend\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}
