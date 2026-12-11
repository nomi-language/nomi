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
	const decls = `subtype S List<String>
    when fn xs -> List.length(xs) < 4
end

subtype S3 S
    when fn xs -> List.length(xs) < 2
end

type Over S
    when fn xs -> List.length(xs) < 3
end

enum Held
    embeds Over
end

type Few List<Int>
    when fn xs -> List.length(xs) < 5
end

subtype One Few
    when fn Few(xs) -> List.length(xs) < 2
end

type B Few
    when fn Few(xs) -> List.length(xs) < 4
end

type C B
    when fn B(Few(xs)) -> List.length(xs) < 3
end

struct Point
    x: Int
    y: Int
end

subtype Right Point
    when fn p -> p.x >= 0
end

subtype Far Right
    when fn p -> p.x >= 10
end

type Wrap Right
    when fn p -> p.y >= 0
end

subtype G<T> List<T>
    when fn xs -> List.length(xs) < 4
end

subtype G3<T> G<T>
    when fn xs -> List.length(xs) < 2
end

type GOver<T> G<T>
    when fn xs -> List.length(xs) < 3
end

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
		`dbg line 63: Over(S3["a"]) = Over(["a"])`,
		`dbg line 64: Held.Over(S3["b"]) = Over(["b"])`,
		`dbg line 65: B(One[1]) = B(Few([1]))`,
		`dbg line 66: C(B(One[2])) = C(B(Few([2])))`,
		`dbg line 67: Wrap(Far{x: 10, y: 2}) = Wrap(Point{x: 10, y: 2})`,
		`dbg line 68: GOver(G3["c"]) = GOver(["c"])`,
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

// The call form of a subtype on a literal is the literal its name in front
// of the brackets is (spec §4 *Literals, `try_from` and `unchecked`*): given
// to the call form of a type with a rule it builds the same value, in every
// position, and a rule it breaks is the same one diagnostic.
func TestSubtype_TheCallFormSpellingUnderACallFormIsTheNamedLiteral(t *testing.T) {
	const decls = `subtype S List<String>
    when fn xs -> List.length(xs) < 4
end

subtype S3 S
    when fn xs -> List.length(xs) < 2
end

type Over S
    when fn xs -> List.length(xs) < 3
end

enum Held
    embeds Over
end

type Few List<Int>
    when fn xs -> List.length(xs) < 5
end

subtype One Few
    when fn Few(xs) -> List.length(xs) < 2
end

type B Few
    when fn Few(xs) -> List.length(xs) < 4
end

type C B
    when fn B(Few(xs)) -> List.length(xs) < 3
end

struct Point
    x: Int
    y: Int
end

subtype Right Point
    when fn p -> p.x >= 0
end

subtype Far Right
    when fn p -> p.x >= 10
end

type Wrap Right
    when fn p -> p.y >= 0
end

subtype Kv Map<String, Int>
    when fn m -> Map.size(m) < 3
end

subtype Kv1 Kv
    when fn m -> Map.size(m) < 2
end

type Table Kv
    when fn m -> Map.size(m) < 3
end

subtype G<T> List<T>
    when fn xs -> List.length(xs) < 4
end

subtype G3<T> G<T>
    when fn xs -> List.length(xs) < 2
end

type GOver<T> G<T>
    when fn xs -> List.length(xs) < 3
end

subtype Small Int
    when fn n -> n < 100
end

type Percent Int
    when fn n -> n <= 100
end

fn size(Over(xs): Over) -> Int
    List.length(xs)
end

`
	const sound = `fn main()
    dbg Over(S3(["a"]))
    dbg Held.Over(S3(["b"]))
    S3(["c"]) |> Over() |> dbg
    dbg B(One([1]))
    dbg B(One(Few([2])))
    dbg C(B(One([3])))
    dbg Wrap(Far({x: 10, y: 2}))
    dbg Wrap(Far(Point{x: 11, y: 2}))
    dbg Table(Kv1({"a" => 1}))
    dbg GOver(G3(["d"]))
    dbg Percent(Small(5))
    o: Over = Over(S3(["e"]))
    dbg o
    dbg size(Over(S3(["f"])))
    dbg [Over(S3(["g"])), Over(S3["h"])]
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
		`dbg line 87: Over(S3(["a"])) = Over(["a"])`,
		`dbg line 88: Held.Over(S3(["b"])) = Over(["b"])`,
		`dbg line 89: S3(["c"]) |> Over() = Over(["c"])`,
		`dbg line 90: B(One([1])) = B(Few([1]))`,
		`dbg line 91: B(One(Few([2]))) = B(Few([2]))`,
		`dbg line 92: C(B(One([3]))) = C(B(Few([3])))`,
		`dbg line 93: Wrap(Far({x: 10, y: 2})) = Wrap(Point{x: 10, y: 2})`,
		`dbg line 94: Wrap(Far(Point{x: 11, y: 2})) = Wrap(Point{x: 11, y: 2})`,
		`dbg line 95: Table(Kv1({"a" => 1})) = Table({"a" => 1})`,
		`dbg line 96: GOver(G3(["d"])) = GOver(["d"])`,
		`dbg line 97: Percent(Small(5)) = Percent(5)`,
		`dbg line 99: o = Over(["e"])`,
		`dbg line 100: size(Over(S3(["f"]))) = 1`,
		`dbg line 101: [Over(S3(["g"])), Over(S3["h"])] = [Over(["g"]), Over(["h"])]`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	for _, tc := range []struct{ name, body, want string }{
		{"the named subtype's rule", `dbg Over(S3(["a", "b"]))`,
			"this S3 literal breaks its rule: `fn xs -> List.length(xs) < 2` is false"},
		{"through an enum that embeds the type", `dbg Held.Over(S3(["a", "b"]))`,
			"this S3 literal breaks its rule: `fn xs -> List.length(xs) < 2` is false"},
		{"a rule the two chains share, which is one error", `dbg Over(S3(["a", "b", "c", "d"]))`,
			"this Over literal breaks the rule of S: Over wraps S, and its rule `fn xs -> List.length(xs) < 4` is false"},
		{"a subtype of a validated type", `dbg B(One([1, 2]))`,
			"this One literal breaks its rule: `fn Few(xs) -> List.length(xs) < 2` is false"},
		{"through the call form of a type between", `dbg C(B(One([1, 2])))`,
			"this One literal breaks its rule: `fn Few(xs) -> List.length(xs) < 2` is false"},
		{"a struct subtype's literal", `dbg Wrap(Far({x: 5, y: 2}))`,
			"this Far literal breaks its rule: `fn p -> p.x >= 10` is false"},
		{"the rule of the type the call form builds", `dbg Wrap(Far({x: 10, y: -1}))`,
			"this Wrap literal breaks its rule: `fn p -> p.y >= 0` is false"},
		{"a map subtype's literal", `dbg Table(Kv1({"a" => 1, "b" => 2}))`,
			"this Kv1 literal breaks its rule: `fn m -> Map.size(m) < 2` is false"},
		{"a generic subtype's literal", `dbg GOver(G3(["a", "b"]))`,
			"this G3<String> literal breaks its rule: `fn xs -> List.length(xs) < 2` is false"},
		{"a subtype of no collection", `dbg Percent(Small(500))`,
			"this Small literal breaks its rule: `fn n -> n < 100` is false"},
		{"in an argument", `dbg size(Over(S3(["a", "b"])))`,
			"this S3 literal breaks its rule: `fn xs -> List.length(xs) < 2` is false"},
		{"as a part of a collection", `dbg [Over(S3(["a", "b"]))]`,
			"this S3 literal breaks its rule: `fn xs -> List.length(xs) < 2` is false"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+"fn main()\n    "+tc.body+"\nend\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}
