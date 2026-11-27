package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A literal headed by a subtype's name satisfies that subtype's rules
// wherever it is written: given to the call form of a type built from the
// subtype's parent, it is checked against the rules of the subtype it names
// and those of the type the call form builds, and a rule it breaks is one
// diagnostic.
func TestSubtype_ANamedLiteralUnderACallFormIsCheckedAsWhatItNames(t *testing.T) {
	const decls = `subtype S List<String> when fn xs -> List.length(xs) < 4

subtype S3 S when fn xs -> List.length(xs) < 2

type Over S when fn xs -> List.length(xs) < 3

enum Held
    embeds Over
end

type Few List<Int> when fn xs -> List.length(xs) < 5

subtype One Few when fn Few(xs) -> List.length(xs) < 2

type B Few when fn Few(xs) -> List.length(xs) < 4

type C B when fn B(Few(xs)) -> List.length(xs) < 3

struct Point
    x: Int
    y: Int
end

subtype Right Point when fn p -> p.x >= 0

subtype Far Right when fn p -> p.x >= 10

type Wrap Right when fn p -> p.y >= 0

subtype G<T> List<T> when fn xs -> List.length(xs) < 4

subtype G3<T> G<T> when fn xs -> List.length(xs) < 2

type GOver<T> G<T> when fn xs -> List.length(xs) < 3

`
	const sound = `fn main()
    dbg Over(S3["a"])
    dbg Held.Over(S3["b"])
    dbg B(One[1])
    dbg C(B(One[2]))
    dbg Wrap(Far{x: 10, y: 2})
    dbg GOver(G3["c"])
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
		`dbg line 37: Over(S3["a"]) = Over(["a"])`,
		`dbg line 38: Held.Over(S3["b"]) = Over(["b"])`,
		`dbg line 39: B(One[1]) = B(Few([1]))`,
		`dbg line 40: C(B(One[2])) = C(B(Few([2])))`,
		`dbg line 41: Wrap(Far{x: 10, y: 2}) = Wrap(Point{x: 10, y: 2})`,
		`dbg line 42: GOver(G3["c"]) = GOver(["c"])`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	for _, tc := range []struct{ name, body, want string }{
		{"the named subtype's rule", `dbg Over(S3["a", "b"])`,
			"this S3 literal breaks its rule: `fn xs -> List.length(xs) < 2` is false"},
		{"through an enum that embeds the type", `dbg Held.Over(S3["a", "b"])`,
			"this S3 literal breaks its rule: `fn xs -> List.length(xs) < 2` is false"},
		{"a rule the two chains share, which is one error", `dbg Over(S3["a", "b", "c", "d"])`,
			"this Over literal breaks the rule of S: Over wraps S, and its rule `fn xs -> List.length(xs) < 4` is false"},
		{"a subtype of a validated type", `dbg B(One[1, 2])`,
			"this One literal breaks its rule: `fn Few(xs) -> List.length(xs) < 2` is false"},
		{"through the call form of a type between", `dbg C(B(One[1, 2]))`,
			"this One literal breaks its rule: `fn Few(xs) -> List.length(xs) < 2` is false"},
		{"a struct subtype's literal", `dbg Wrap(Far{x: 5, y: 2})`,
			"this Far literal breaks its rule: `fn p -> p.x >= 10` is false"},
		{"the rule of the type the call form builds", `dbg Wrap(Far{x: 10, y: -1})`,
			"this Wrap literal breaks its rule: `fn p -> p.y >= 0` is false"},
		{"a generic subtype's literal", `dbg GOver(G3["a", "b"])`,
			"this G3<String> literal breaks its rule: `fn xs -> List.length(xs) < 2` is false"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+"fn main()\n    "+tc.body+"\nend\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}
