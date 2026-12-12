package vmhost

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

// A subtype of a `type` is written as that type's literal (spec §3 *Literal
// forms*, §4 *Literals and `option_from`*): the type's named
// literal and its call form on a literal, where the subtype is expected or
// in the subtype's call form, the unnamed literal for a type over a list,
// vector, set or map, and the subtype's own name in front of what the
// type's name stands in front of. Each builds the type's value and is
// checked against the type's rules and then the subtype's when the program
// is compiled.

const subtypesOfTypes = `type UserId Int end

subtype Admin UserId
    when fn UserId(n) -> n < 10
end

subtype Root Admin
    when fn UserId(n) -> n < 2
end

type Pair (Int, String) end

subtype Good Pair
    when fn Pair(n, _) -> n > 0
end

type Name String end

subtype Brief Name
    when fn Name(s) -> String.length(s) < 5
end

type Kvs Map<String, Int> end

subtype FewKvs Kvs
    when fn Kvs(m) -> Map.size(m) < 3
end

type Path Vector<Int> end

subtype ShortPath Path
    when fn Path(v) -> Vector.length(v) < 3
end

type Tags Set<String> end

subtype FewTags Tags
    when fn Tags(s) -> Set.size(s) < 3
end

type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

subtype One Few
    when fn Few(xs) -> List.length(xs) == 1
end

type Ids<T> List<T> end

subtype FewIds<T> Ids<T>
    when fn Ids(xs) -> List.length(xs) < 3
end

type Ordered (Int, Int)
    when fn p -> p.first <= p.second
end

subtype Tight Ordered
    when fn Ordered(a, b) -> b - a < 3
end

type Lots NonEmptyList<Int> end

subtype TwoLots Lots
    when fn Lots(xs) -> List.length(xs) == 2
end

struct Team
    lead: Admin
    ids:  FewIds<Int> = [1]
end

fn count<T>(xs: FewIds<T>) -> Int
    Ids(inner) = xs
    List.length(inner)
end

fn pair() -> Good
    Pair(2, "y")
end

fn describe(ids: Ids<Int>) -> String
    case ids
        FewIds[a, b]       -> "two: ${a + b}"
        FewIds(Ids([one])) -> "one: ${one}"
        FewIds[]           -> "none"
        _                  -> "many"
    end
end

fn rank(id: UserId) -> String
    case id
        Admin(UserId(n)) -> "admin ${n}"
        _                -> "user"
    end
end

`

// Every form runs, and its value is the value of the type the subtype
// narrows: over a scalar, a tuple, a list, a vector, a set and a map, over
// a validated type, a generic type and a type over a subtype, in a chain
// of subtypes, and as a field, a field's default, an argument, a result,
// an element and a generic call's argument.
func TestSubtypeOfType_EveryLiteralFormRuns(t *testing.T) {
	p, err := LoadSource("main", subtypesOfTypes+`fn main()
    a: Admin = UserId(5)
    dbg (a, Admin(UserId(6)))
    r: Root = UserId(1)
    dbg (r, Root(UserId(0)))
    g: Good = Pair(1, "x")
    h: Good = Pair((3, "z"))
    dbg (Good(1, "w"), g, h, Good(Pair(4, "v")), pair())
    b: Brief = Name("ada")
    dbg (b, Brief(Name("bo")))
    k: FewKvs = {"a" => 1}
    l: FewKvs = Kvs{"b" => 2}
    m: FewKvs = Kvs{}
    dbg (FewKvs{"c" => 3}, FewKvs{}, k, l, m, FewKvs({"d" => 4}), FewKvs(Kvs({"e" => 5})))
    p: ShortPath = [1]
    q: ShortPath = Path[2]
    dbg (ShortPath[3, 4], p, q, ShortPath(Path(Vector[5])))
    s: FewTags = Tags["a"]
    dbg (FewTags["b"], s)
    o: One = [2]
    w: One = Few[3]
    dbg (One[1], o, w, One(Few([4])), One([5]))
    x: FewIds<String> = Ids["a"]
    y: FewIds<PositiveInt> = [1, 2]
    dbg (FewIds[1, 2], x, FewIds(Ids(["b", "c"])), y)
    dbg (count(FewIds["x"]), count(Ids["x", "y"]), count([1.5]))
    t: Tight = Ordered(1, 2)
    dbg (Tight(1, 3), t, Tight(Ordered((2, 4))))
    u: TwoLots = Lots[3, 4]
    dbg (TwoLots[1, 2], u)
    dbg Team{lead: UserId(1)}
    all: List<FewIds<Int>> = [[1], Ids[2], FewIds[3]]
    dbg all
    found: Option<Admin> = Some(UserId(2))
    dbg found
    dbg (describe(Ids[1, 2]), describe(Ids[7]), describe(Ids[]), describe(Ids[1, 2, 3]))
    dbg (rank(UserId(4)), rank(UserId(40)))
    dbg (a == UserId(5), One[1] == Few[1], Admin.option_from(UserId(50)))
    FewIds[first, ..] = FewIds[8, 9] else return
    dbg first
end
`)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, line := range strings.Split(strings.TrimSuffix(out.String(), "\n"), "\n") {
		_, value, _ := strings.Cut(line, " = ")
		got = append(got, value)
	}
	want := []string{
		`(UserId(5), UserId(6))`,
		`(UserId(1), UserId(0))`,
		`(Pair(1, "w"), Pair(1, "x"), Pair(3, "z"), Pair(4, "v"), Pair(2, "y"))`,
		`(Name("ada"), Name("bo"))`,
		`(Kvs({"c" => 3}), Kvs({}), Kvs({"a" => 1}), Kvs({"b" => 2}), Kvs({}), Kvs({"d" => 4}), Kvs({"e" => 5}))`,
		`(Path(Vector[3, 4]), Path(Vector[1]), Path(Vector[2]), Path(Vector[5]))`,
		`(Tags(Set["b"]), Tags(Set["a"]))`,
		`(Few([1]), Few([2]), Few([3]), Few([4]), Few([5]))`,
		`(Ids([1, 2]), Ids(["a"]), Ids(["b", "c"]), Ids([1, 2]))`,
		`(1, 2, 1)`,
		`(Ordered(1, 3), Ordered(1, 2), Ordered(2, 4))`,
		`(Lots([1, 2]), Lots([3, 4]))`,
		`Team{lead: UserId(1), ids: Ids([1])}`,
		`[Ids([1]), Ids([2]), Ids([3])]`,
		`Some(UserId(2))`,
		`("two: 3", "one: 7", "none", "many")`,
		`("admin 4", "user")`,
		`(True, True, None)`,
		`8`,
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Errorf("output =\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// A literal that breaks a rule is one error in each form, which names the
// rule: the subtype's own, an ancestor subtype's, or the rule of the type
// the subtype narrows, which is checked first.
func TestSubtypeOfType_EachFormIsCheckedWhenTheProgramIsCompiled(t *testing.T) {
	const (
		admin   = "this Admin literal breaks its rule: `fn UserId(n) -> n < 10` is false"
		good    = "this Good literal breaks its rule: `fn Pair(n, _) -> n > 0` is false"
		kvs     = "this FewKvs literal breaks its rule: `fn Kvs(m) -> Map.size(m) < 3` is false"
		one     = "this One literal breaks its rule: `fn Few(xs) -> List.length(xs) == 1` is false"
		few     = "this One literal breaks the rule of Few, a supertype of it: `fn xs -> List.length(xs) < 3` is false"
		ids     = "this FewIds<Int> literal breaks its rule: `fn Ids(xs) -> List.length(xs) < 3` is false"
		tight   = "this Tight literal breaks its rule: `fn Ordered(a, b) -> b - a < 3` is false"
		ordered = "this Tight literal breaks the rule of Ordered, a supertype of it: `fn p -> p.first <= p.second` is false"
		lots    = "this TwoLots literal breaks the rule of NonEmptyList<Int>: TwoLots is a subtype of Lots, which wraps NonEmptyList<Int>, and its rule `fn list -> not Iter.empty?(list)` is false"
	)
	for _, tc := range []struct{ name, body, want string }{
		{"a scalar type's call form where the subtype is expected", "    a: Admin = UserId(50)\n    dbg a\n", admin},
		{"a scalar type's call form in the subtype's call form", "    dbg Admin(UserId(50))\n", admin},
		{"an ancestor subtype's rule", "    r: Root = UserId(50)\n    dbg r\n",
			"this Root literal breaks the rule of Admin, a supertype of it: `fn UserId(n) -> n < 10` is false"},
		{"a chain's own rule", "    r: Root = UserId(5)\n    dbg r\n", "this Root literal breaks its rule: `fn UserId(n) -> n < 2` is false"},
		{"the elements of a tuple", "    dbg Good(0, \"x\")\n", good},
		{"a tuple type's named literal", "    g: Good = Pair(0, \"x\")\n    dbg g\n", good},
		{"a tuple type's call form in the subtype's call form", "    dbg Good(Pair((0, \"x\")))\n", good},
		{"the named literal over a map", "    dbg FewKvs{\"a\" => 1, \"b\" => 2, \"c\" => 3}\n", kvs},
		{"a map type's named literal", "    k: FewKvs = Kvs{\"a\" => 1, \"b\" => 2, \"c\" => 3}\n    dbg k\n", kvs},
		{"an unnamed map", "    k: FewKvs = {\"a\" => 1, \"b\" => 2, \"c\" => 3}\n    dbg k\n", kvs},
		{"the named literal over a validated type", "    dbg One[1, 2]\n", one},
		{"the validated type's rule under the named literal", "    dbg One[1, 2, 3]\n", few},
		{"the validated type's rule under its own named literal", "    o: One = Few[1, 2, 3]\n    dbg o\n", few},
		{"the validated type's rule under its call form", "    dbg One(Few([1, 2, 3]))\n", few},
		{"the validated type's rule under an unnamed literal", "    o: One = [1, 2, 3]\n    dbg o\n", few},
		{"the named literal of a generic subtype", "    dbg FewIds[1, 2, 3]\n", ids},
		{"a generic type's named literal", "    x: FewIds<Int> = Ids[1, 2, 3]\n    dbg x\n", ids},
		{"a generic type's call form in the subtype's call form", "    dbg FewIds(Ids([1, 2, 3]))\n", ids},
		{"the elements of a validated tuple", "    dbg Tight(1, 9)\n", tight},
		{"a validated tuple type's named literal", "    x: Tight = Ordered(1, 9)\n    dbg x\n", tight},
		{"the validated tuple type's rule under the elements", "    dbg Tight(2, 1)\n", ordered},
		{"the validated tuple type's rule under its named literal", "    x: Tight = Ordered(2, 1)\n    dbg x\n", ordered},
		{"the validated tuple type's rule under its call form", "    dbg Tight(Ordered((2, 1)))\n", ordered},
		{"the rule of the subtype a type wraps", "    dbg TwoLots[]\n", lots},
		{"a field", "    dbg Team{lead: UserId(50)}\n", admin},
		{"an element of a list", "    all: List<Admin> = [UserId(1), UserId(50)]\n    dbg all\n", admin},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, subtypesOfTypes+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A subtype of another file's type is written in the same forms, named
// through its module, and a literal that would build an opaque type
// outside the type's file is refused as the type's own forms are.
func TestSubtypeOfType_AnotherFilesTypesAndOpaqueOnes(t *testing.T) {
	const lib = `pub type Ids List<Int> end

pub subtype FewIds Ids
    when fn Ids(xs) -> List.length(xs) < 3
end

pub type UserId Int end

pub subtype Admin UserId
    when fn UserId(n) -> n < 10
end

pub opaque type Secret List<Int> end

pub subtype FewSecret Secret
    when fn Secret(xs) -> List.length(xs) < 3
end

pub opaque type Hidden (Int, String) end

pub subtype FewHidden Hidden
    when fn Hidden(n, _) -> n > 0
end

pub opaque type Bag Map<String, Int> end

pub subtype FewBag Bag
    when fn Bag(m) -> Map.size(m) < 3
end

pub fn few() -> FewSecret
    FewSecret[1, 2]
end

pub fn size(s: FewSecret) -> Int
    Secret(xs) = s
    List.length(xs)
end
`
	load := func(t *testing.T, body string) (*Program, error) {
		dir := t.TempDir()
		for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": "import lib\n\nfn main()\n" + body + "end\n"} {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		return Load(filepath.Join(dir, "main.nomi"))
	}
	p, err := load(t, "    b: lib.FewIds = lib.Ids[3]\n    dbg (lib.FewIds[1, 2], b, lib.FewIds(lib.Ids([4])), lib.Admin(lib.UserId(5)))\n    dbg lib.size(lib.few())\n")
	if err != nil {
		t.Fatalf("the program does not load, and a subtype of another file's type takes that type's literals: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := "dbg line 5: (lib.FewIds[1, 2], b, lib.FewIds(lib.Ids([4])), lib.Admin(lib.UserId(5))) = (Ids([1, 2]), Ids([3]), Ids([4]), UserId(5))\n" +
		"dbg line 6: lib.size(lib.few()) = 2\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
	const secret = "constructor of opaque type 'Secret' is private to `lib.nomi` — use an exported constructor function"
	for _, tc := range []struct{ name, body, want string }{
		{"the subtype's named literal", "    dbg lib.FewSecret[1, 2]\n", secret},
		{"the type's named literal in the subtype's call form", "    dbg lib.FewSecret(lib.Secret[1])\n", secret},
		{"the type's call form where the subtype is expected", "    s: lib.FewSecret = lib.Secret([1])\n    dbg s\n", secret},
		{"an unnamed literal where the subtype is expected", "    s: lib.FewSecret = [1]\n    dbg s\n", "type mismatch: expected FewSecret, got List<Int>"},
		{"an unnamed literal in the subtype's call form", "    dbg lib.FewSecret([1])\n", "type mismatch: expected FewSecret, got List<Int>"},
		{"the elements of a tuple", "    dbg lib.FewHidden(1, \"x\")\n", "constructor of opaque type 'Hidden' is private to `lib.nomi` — use an exported constructor function"},
		{"the named literal over a map", "    dbg lib.FewBag{\"a\" => 1}\n", "constructor of opaque type 'Bag' is private to `lib.nomi` — use an exported constructor function"},
		{"the empty named literal over a map", "    dbg lib.FewBag{}\n", "constructor of opaque type 'Bag' is private to `lib.nomi` — use an exported constructor function"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, err := load(t, tc.body)
			if err == nil {
				t.Fatalf("the program loads, and the literal builds an opaque type outside its file; want %q", tc.want)
			}
			var ds Diagnostics
			if !errors.As(err, &ds) {
				t.Fatalf("the load failed with %T %v; want diagnostics", err, err)
			}
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A subtype of a `type` over a subtype is checked rule by rule on the value
// each rule reads: the subtype under the type reads what the type wraps, and
// the subtype of the type reads the type. Every literal form runs, and a
// literal that breaks one of the three rules is that rule's one error.
func TestSubtypeOfType_OverATypeOverASubtype(t *testing.T) {
	const decls = `subtype S List<String>
    when fn xs -> List.length(xs) < 4
end

type Over S
    when fn xs -> List.length(xs) < 3
end

subtype Sub Over
    when fn Over(xs) -> List.length(xs) < 2
end

type Outer Sub
    when fn Over(xs) -> List.length(xs) < 2
end

subtype Top Outer
    when fn Outer(Over(xs)) -> List.length(xs) < 2
end

subtype P Int
    when fn n -> n > 0
end

type Id P
    when fn n -> n < 100
end

subtype Low Id
    when fn Id(n) -> n < 10
end

`
	const sound = `fn main()
    dbg Sub(["a"])
    dbg Sub(Over(["b"]))
    dbg Sub(Over["c"])
    dbg Sub["d"]
    x: Sub = ["e"]
    dbg x
    dbg Outer(["f"])
    t: Top = Outer(["g"])
    dbg t
    dbg Low(Id(5))
    dbg Sub.option_from(Over(["a", "b"]))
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
		`dbg line 34: Sub(["a"]) = Over(["a"])`,
		`dbg line 35: Sub(Over(["b"])) = Over(["b"])`,
		`dbg line 36: Sub(Over["c"]) = Over(["c"])`,
		`dbg line 37: Sub["d"] = Over(["d"])`,
		`dbg line 39: x = Over(["e"])`,
		`dbg line 40: Outer(["f"]) = Outer(Over(["f"]))`,
		`dbg line 42: t = Outer(Over(["g"]))`,
		`dbg line 43: Low(Id(5)) = Id(5)`,
		`dbg line 44: Sub.option_from(Over(["a", "b"])) = None`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	for _, tc := range []struct{ name, body, want string }{
		{"the subtype's own rule", `dbg Sub(["a", "b"])`,
			"this Sub literal breaks its rule: `fn Over(xs) -> List.length(xs) < 2` is false"},
		{"the subtype's own rule, where the subtype is expected", `_x: Sub = ["a", "b"]`,
			"this Sub literal breaks its rule: `fn Over(xs) -> List.length(xs) < 2` is false"},
		{"the rule of the type it narrows", `dbg Sub(Over["a", "b", "c"])`,
			"this Sub literal breaks the rule of Over, a supertype of it: `fn xs -> List.length(xs) < 3` is false"},
		{"the rule of the subtype under the type", `dbg Sub["a", "b", "c", "d"]`,
			"this Sub literal breaks the rule of S: Sub is a subtype of Over, which wraps S, and its rule `fn xs -> List.length(xs) < 4` is false"},
		{"the rule of a subtype of Int under a type", "dbg Low(Id(0))",
			"this Low literal breaks the rule of P: Low is a subtype of Id, which wraps P, and its rule `fn n -> n > 0` is false"},
		{"the rule of a subtype of a type over a subtype of Int", "dbg Low(Id(50))",
			"this Low literal breaks its rule: `fn Id(n) -> n < 10` is false"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+"fn main()\n    "+tc.body+"\nend\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A subtype of a `type` over a validated struct, and a `type` over that
// type, are written as the type's call form on the struct's literal (spec
// §4 *Validated types*). The struct's rule is checked on the record of the
// literal's fields, the type's on the struct and the subtype's on the type,
// whichever form the literal is written in.
func TestSubtypeOfType_OverATypeOverAValidatedStruct(t *testing.T) {
	const decls = `struct Span
    low: Int
    high: Int
    when fn span -> span.low <= span.high
end

type Held Span
    when fn s -> s.low > 0
end

subtype Low Held
    when fn Held(s) -> s.low < 5
end

subtype Lowest Low
    when fn Held(s) -> s.low < 3
end

type Outer Held
    when fn Held(s) -> s.high < 100
end

`
	const sound = `fn main()
    l: Low = Held({low: 2, high: 3})
    dbg l
    dbg Low(Held({low: 2, high: 4}))
    m: Low = Held(Span{low: 2, high: 5})
    dbg m
    dbg Outer(Held({low: 1, high: 6}))
    n: Lowest = Held({low: 2, high: 7})
    dbg n
    dbg Low.option_from(Held({low: 9, high: 9}))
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
		`dbg line 25: l = Held(Span{low: 2, high: 3})`,
		`dbg line 26: Low(Held({low: 2, high: 4})) = Held(Span{low: 2, high: 4})`,
		`dbg line 28: m = Held(Span{low: 2, high: 5})`,
		`dbg line 29: Outer(Held({low: 1, high: 6})) = Outer(Held(Span{low: 1, high: 6}))`,
		`dbg line 31: n = Held(Span{low: 2, high: 7})`,
		`dbg line 32: Low.option_from(Held({low: 9, high: 9})) = None`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	for _, tc := range []struct{ name, body, want string }{
		{"the struct's rule", `_l: Low = Held({low: 4, high: 3})`,
			"this Low literal breaks the rule of Span: Low is a subtype of Held, which wraps Span, and its rule `fn span -> span.low <= span.high` is false"},
		{"the struct's rule, on the named literal in the subtype's call form", `dbg Low(Held(Span{low: 4, high: 3}))`,
			"this Low literal breaks the rule of Span: Low is a subtype of Held, which wraps Span, and its rule `fn span -> span.low <= span.high` is false"},
		{"the rule of the type it narrows", `_l: Low = Held({low: 0, high: 3})`,
			"this Low literal breaks the rule of Held, a supertype of it: `fn s -> s.low > 0` is false"},
		{"the subtype's own rule", `_l: Low = Held({low: 7, high: 9})`,
			"this Low literal breaks its rule: `fn Held(s) -> s.low < 5` is false"},
		{"the rule of a subtype between", `_l: Lowest = Held({low: 4, high: 9})`,
			"this Lowest literal breaks its rule: `fn Held(s) -> s.low < 3` is false"},
		{"the struct's rule under a type over the type", `dbg Outer(Held({low: 3, high: 2}))`,
			"this Outer literal breaks the rule of Span: Outer wraps Held, which wraps Span, and its rule `fn span -> span.low <= span.high` is false"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+"fn main()\n    "+tc.body+"\nend\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A subtype of a `type` over a subtype of a `type` takes no unnamed list:
// `Top(["a"])` is a mismatch whose help names Outer's call form, and the
// form it names runs.
func TestSubtypeOfType_ATypeOverASubtypeOfATypeNamesItsCallForm(t *testing.T) {
	const decls = `subtype S List<String>
    when fn xs -> List.length(xs) < 6
end

type Over S
    when fn xs -> List.length(xs) < 5
end

subtype Sub Over
    when fn Over(xs) -> List.length(xs) < 4
end

type Outer Sub
    when fn Over(xs) -> List.length(xs) < 3
end

subtype Top Outer
    when fn Outer(Over(xs)) -> List.length(xs) < 2
end

`
	ds := literalDiagnostics(t, decls+"fn main()\n    dbg Top([\"a\"])\nend\n")
	const want = "type mismatch: expected Top, got List<String>"
	const hint = "Top is a subtype of Outer, so its literal is Outer's: write `Outer(...)`, or check an Outer with `Top.option_from(...)`"
	if len(ds) != 1 || ds[0].Message != want {
		t.Fatalf("diagnostics = %v, want one reading %q", ds, want)
	}
	if !slices.Contains(ds[0].Hints, hint) {
		t.Errorf("hints %q, want %q among them", ds[0].Hints, hint)
	}
	p, err := LoadSource("main", decls+"fn main()\n    dbg Top(Outer([\"a\"]))\nend\n")
	if err != nil {
		t.Fatalf("the form the help names is rejected: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	if got, want := out.String(), "dbg line 22: Top(Outer([\"a\"])) = Outer(Over([\"a\"]))\n"; got != want {
		t.Errorf("output = %q, want %q", got, want)
	}
}

// A literal in parentheses given to a checked `type`'s call form runs and is
// checked as the literal without them: one diagnostic, the same one.
func TestSubtypeOfType_ALiteralInParenthesesIsTheLiteralInside(t *testing.T) {
	const decls = `struct Span
    low: Int
    high: Int
    when fn span -> span.low <= span.high
end

type Held Span
    when fn s -> s.low > 0
end

`
	p, err := LoadSource("main", decls+"fn main()\n    dbg Held(({low: 1, high: 2}))\nend\n")
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	if got, want := out.String(), "dbg line 12: Held(({low: 1, high: 2})) = Held(Span{low: 1, high: 2})\n"; got != want {
		t.Errorf("output = %q, want %q", got, want)
	}
	const want = "this Held literal breaks the rule of Span: Held wraps Span, and its rule `fn span -> span.low <= span.high` is false"
	for _, form := range []string{"Held({low: 4, high: 3})", "Held(({low: 4, high: 3}))"} {
		ds := literalDiagnostics(t, decls+"fn main()\n    dbg "+form+"\nend\n")
		if len(ds) != 1 || ds[0].Message != want {
			t.Errorf("`%s`: diagnostics = %v, want one reading %q", form, ds, want)
		}
	}
}
