package vmhost

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// A `type` with a rule over a validated type (spec §4 *Validated types*)
// is built from a literal of the type it wraps, and the literal is checked
// against both rules when the program is compiled: the wrapped type's on
// the value that type wraps, then its own on the wrapped type's value.

const validatedOverValidated = `type A List<Int>
    when fn xs -> List.length(xs) < 3
end

type B A
    when fn a -> a != A[]
end

subtype Short List<Int>
    when fn xs -> List.length(xs) < 5
end

type E Short
    when fn xs -> List.length(xs) > 0
end

type F E
    when fn e -> e != E[7]
end

`

func TestValidatedOverValidated_LiteralsThatKeepBothRulesRun(t *testing.T) {
	p, err := LoadSource("main", "import std::io\n\n"+validatedOverValidated+`fn main()
    io.inspect(B([1, 2]))
    io.inspect(B(A[1]))
    b: B = B([4])
    io.inspect(b)
    io.inspect(F([1, 2, 3, 4]))
    io.inspect(F(E[8]))
    io.inspect(B.option_from(A[]))
    io.inspect(B.option_from(A[5]))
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
		`B(A([1, 2]))`,
		`B(A([1]))`,
		`B(A([4]))`,
		`F(E([1, 2, 3, 4]))`,
		`F(E([8]))`,
		`None`,
		`Some(B(A([5])))`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}

// Each literal that breaks a rule is the one error at the literal: the
// outer type's own rule, the rule of the type it wraps, and the rule of a
// subtype under that.
func TestValidatedOverValidated_NoLiteralBuildsOneThatBreaksARule(t *testing.T) {
	const inner = "this B literal breaks the rule of A: B wraps A, and its rule `fn xs -> List.length(xs) < 3` is false"
	const own = "this B literal breaks its rule: `fn a -> a != A[]` is false"
	for _, tc := range []struct{ name, body, want string }{
		{"the wrapped type's rule, unnamed", "    dbg B([1, 2, 3])\n", inner},
		{"the wrapped type's rule, named", "    dbg B(A[1, 2, 3])\n", inner},
		{"its own rule, unnamed", "    dbg B([])\n", own},
		{"its own rule, named", "    dbg B(A[])\n", own},
		{"its own rule, over a type over a subtype", "    dbg F([7])\n", "this F literal breaks its rule: `fn e -> e != E[7]` is false"},
		{"the rule of the type it wraps, over a subtype", "    dbg F([])\n",
			"this F literal breaks the rule of E: F wraps E, and its rule `fn xs -> List.length(xs) > 0` is false"},
		{"the rule of the subtype the wrapped type wraps", "    dbg F([1, 2, 3, 4, 5])\n",
			"this F literal breaks the rule of Short: F wraps E, which wraps Short, and its rule `fn xs -> List.length(xs) < 5` is false"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, validatedOverValidated+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A `type` with a rule in its chain over another `type` takes that type's
// own literal in its call form (spec §4 *Validated types*): the type's call
// form on a literal, its named literal, and the unnamed literal of a type
// over a list, vector, set or map.

const validatedOverType = `type Inner Int end

type Outer Inner
    when fn Inner(n) -> n < 10
end

type Small Int
    when fn n -> n < 100
end

type Smaller Small
    when fn Small(n) -> n < 50
end

type Smallest Smaller
    when fn Smaller(Small(n)) -> n < 10
end

type Ordered (Int, Int)
    when fn p -> p.first <= p.second
end

type Tight Ordered
    when fn Ordered(a, b) -> b - a < 5
end

type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

type Stock Few
    when fn Few(xs) -> List.length(xs) > 0
end

type Path Vector<Int> end

type ShortPath Path
    when fn Path(v) -> Vector.length(v) < 3
end

type Tags Set<String> end

type FewTags Tags
    when fn Tags(s) -> Set.size(s) < 3
end

type Kvs Map<String, Int>
    when fn m -> Map.size(m) < 3
end

type OneKv Kvs
    when fn Kvs(m) -> Map.size(m) < 2
end

type Box<T> List<T> end

type Full<T> Box<T>
    when fn Box(xs) -> List.length(xs) < 2
end

type UserId Int
    when fn n -> n < 100
end

subtype Admin UserId
    when fn UserId(n) -> n < 10
end

type Root Admin
    when fn UserId(n) -> n != 0
end

type Chief Admin end

enum Held
    embeds Outer
    Nothing
end

struct Team
    lead:  Root
    spare: Outer = Outer(Inner(1))
end

fn takes(o: Outer) -> Outer
    o
end

fn smallest() -> Smallest
    Smallest(Smaller(Small(3)))
end

`

// Every form runs: over a scalar, a tuple, a list, a vector, a set and a
// map, over a plain, a validated and a generic type, a chain of three,
// over a subtype of a type, through an enum that embeds the type, and as
// an argument, a result, a field, a field's default and an element.
func TestValidatedOverType_EveryLiteralFormRuns(t *testing.T) {
	p, err := LoadSource("main", validatedOverType+`fn main()
    o: Outer = Outer(Inner(5))
    dbg (o, Outer((Inner(6))), takes(Outer(Inner(7))))
    dbg (Smaller(Small(5)), Smallest(Smaller(Small(6))), smallest())
    dbg (Tight(Ordered(1, 2)), Tight(Ordered((3, 4))))
    dbg (Stock(Few([1])), Stock(Few[2]), Stock([3]))
    dbg (ShortPath(Path(Vector[1])), ShortPath(Path[2]), ShortPath([3]))
    dbg (FewTags(Tags(Set["a"])), FewTags(Tags["b"]))
    dbg (OneKv(Kvs({"a" => 1})), OneKv(Kvs{"b" => 2}), OneKv(Kvs{}), OneKv({"c" => 3}))
    dbg (Full(Box(["a"])), Full(Box[1.5]))
    dbg (Root(UserId(5)), Chief(UserId(6)))
    dbg Held.Outer(Inner(8))
    dbg Team{lead: Root(UserId(1))}
    all: List<Outer> = [Outer(Inner(1)), Outer(Inner(2))]
    dbg all
    dbg (Outer.option_from(Inner(50)), Smallest.option_from(Smaller(Small(20))), o == Outer(Inner(5)))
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
		`(Outer(Inner(5)), Outer(Inner(6)), Outer(Inner(7)))`,
		`(Smaller(Small(5)), Smallest(Smaller(Small(6))), Smallest(Smaller(Small(3))))`,
		`(Tight(Ordered(1, 2)), Tight(Ordered(3, 4)))`,
		`(Stock(Few([1])), Stock(Few([2])), Stock(Few([3])))`,
		`(ShortPath(Path(Vector[1])), ShortPath(Path(Vector[2])), ShortPath(Path(Vector[3])))`,
		`(FewTags(Tags(Set["a"])), FewTags(Tags(Set["b"])))`,
		`(OneKv(Kvs({"a" => 1})), OneKv(Kvs({"b" => 2})), OneKv(Kvs({})), OneKv(Kvs({"c" => 3})))`,
		`(Full(Box(["a"])), Full(Box([1.5])))`,
		`(Root(UserId(5)), Chief(UserId(6)))`,
		`Outer(Inner(8))`,
		`Team{lead: Root(UserId(1)), spare: Outer(Inner(1))}`,
		`[Outer(Inner(1)), Outer(Inner(2))]`,
		`(None, None, True)`,
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Errorf("output =\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// A literal that breaks a rule on the way to the type is one error, which
// names the rule: the type's own, the rule of the type it wraps, or a rule
// under that, the innermost first.
func TestValidatedOverType_EachRuleIsCheckedOnceWhenTheProgramIsCompiled(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"its own rule over a plain type", "    dbg Outer(Inner(50))\n", "this Outer literal breaks its rule: `fn Inner(n) -> n < 10` is false"},
		{"its own rule over a validated type", "    dbg Smaller(Small(70))\n", "this Smaller literal breaks its rule: `fn Small(n) -> n < 50` is false"},
		{"the wrapped type's rule", "    dbg Smaller(Small(500))\n",
			"this Smaller literal breaks the rule of Small: Smaller wraps Small, and its rule `fn n -> n < 100` is false"},
		{"a chain of three, its own rule", "    dbg Smallest(Smaller(Small(20)))\n",
			"this Smallest literal breaks its rule: `fn Smaller(Small(n)) -> n < 10` is false"},
		{"a chain of three, the middle rule", "    dbg Smallest(Smaller(Small(70)))\n",
			"this Smallest literal breaks the rule of Smaller: Smallest wraps Smaller, and its rule `fn Small(n) -> n < 50` is false"},
		{"a chain of three, the innermost rule", "    dbg Smallest(Smaller(Small(700)))\n",
			"this Smallest literal breaks the rule of Small: Smallest wraps Smaller, which wraps Small, and its rule `fn n -> n < 100` is false"},
		{"its own rule over a tuple type", "    dbg Tight(Ordered(1, 9))\n", "this Tight literal breaks its rule: `fn Ordered(a, b) -> b - a < 5` is false"},
		{"the tuple type's rule", "    dbg Tight(Ordered(2, 1))\n",
			"this Tight literal breaks the rule of Ordered: Tight wraps Ordered, and its rule `fn p -> p.first <= p.second` is false"},
		{"the tuple type's rule under its call form", "    dbg Tight(Ordered((2, 1)))\n",
			"this Tight literal breaks the rule of Ordered: Tight wraps Ordered, and its rule `fn p -> p.first <= p.second` is false"},
		{"its own rule over a list type", "    dbg Stock(Few([]))\n", "this Stock literal breaks its rule: `fn Few(xs) -> List.length(xs) > 0` is false"},
		{"the list type's rule", "    dbg Stock(Few([1, 2, 3]))\n",
			"this Stock literal breaks the rule of Few: Stock wraps Few, and its rule `fn xs -> List.length(xs) < 3` is false"},
		{"its own rule over a vector type", "    dbg ShortPath(Path(Vector[1, 2, 3]))\n",
			"this ShortPath literal breaks its rule: `fn Path(v) -> Vector.length(v) < 3` is false"},
		{"its own rule over a set type", "    dbg FewTags(Tags(Set[\"a\", \"b\", \"c\"]))\n",
			"this FewTags literal breaks its rule: `fn Tags(s) -> Set.size(s) < 3` is false"},
		{"its own rule over a map type", "    dbg OneKv(Kvs({\"a\" => 1, \"b\" => 2}))\n",
			"this OneKv literal breaks its rule: `fn Kvs(m) -> Map.size(m) < 2` is false"},
		{"the map type's rule", "    dbg OneKv(Kvs({\"a\" => 1, \"b\" => 2, \"c\" => 3}))\n",
			"this OneKv literal breaks the rule of Kvs: OneKv wraps Kvs, and its rule `fn m -> Map.size(m) < 3` is false"},
		{"its own rule over a generic type", "    dbg Full(Box([\"a\", \"b\"]))\n",
			"this Full<String> literal breaks its rule: `fn Box(xs) -> List.length(xs) < 2` is false"},
		{"its own rule over a subtype of a type", "    dbg Root(UserId(0))\n", "this Root literal breaks its rule: `fn UserId(n) -> n != 0` is false"},
		{"the subtype's rule", "    dbg Root(UserId(50))\n",
			"this Root literal breaks the rule of Admin: Root wraps Admin, and its rule `fn UserId(n) -> n < 10` is false"},
		{"the rule of the type the subtype narrows", "    dbg Root(UserId(500))\n",
			"this Root literal breaks the rule of UserId: Root wraps Admin, which is a subtype of UserId, and its rule `fn n -> n < 100` is false"},
		{"the subtype's rule under a type that adds none", "    dbg Chief(UserId(50))\n",
			"this Chief literal breaks the rule of Admin: Chief wraps Admin, and its rule `fn UserId(n) -> n < 10` is false"},
		{"through an enum that embeds the type", "    dbg Held.Outer(Inner(50))\n", "this Outer literal breaks its rule: `fn Inner(n) -> n < 10` is false"},
		{"a field", "    dbg Team{lead: Root(UserId(0))}\n", "this Root literal breaks its rule: `fn UserId(n) -> n != 0` is false"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, validatedOverType+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A `type` over a subtype of a validated type keeps the validated type's
// rule: its literal builds that type's value on the way.
func TestValidatedOverType_ATypeOverASubtypeOfAValidatedTypeKeepsItsRule(t *testing.T) {
	const decls = `type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

subtype NotOne Few
    when fn Few(xs) -> List.length(xs) != 1
end

type Ids NotOne
    when fn Few(xs) -> List.length(xs) != 2
end

`
	const few = "this Ids literal breaks the rule of Few: Ids wraps NotOne, which is a subtype of Few, and its rule `fn xs -> List.length(xs) < 3` is false"
	for _, body := range []string{"    dbg Ids([1, 2, 3])\n", "    dbg Ids(Few[1, 2, 3])\n", "    dbg Ids(Few([1, 2, 3]))\n"} {
		ds := literalDiagnostics(t, decls+"fn main()\n"+body+"end\n")
		if len(ds) != 1 || ds[0].Message != few || ds[0].Code != InvalidSubtypeCode {
			t.Errorf("%s: diagnostics = %v, want one reading %q", body, ds, few)
		}
	}
}

// The call form of an opaque type is private to its file, so a `type`
// another file declares over it takes no literal of it there: each form is
// the one error the opaque type's own form is.
func TestValidatedOverType_AnOpaqueInnerTypeOutsideItsFileIsRefused(t *testing.T) {
	const lib = `pub opaque type Secret List<Int> end

pub opaque type Code Int
    when fn n -> n > 0
end

pub opaque type Hidden (Int, String) end

pub type Open Int end

pub fn code() -> Code
    Code(7)
end
`
	const decls = `import lib

type Mine lib.Secret
    when fn _ -> True
end

type Coded lib.Code
    when fn _ -> True
end

type Held lib.Hidden
    when fn _ -> True
end

type Narrow lib.Open
    when fn lib.Open(n) -> n < 10
end

`
	load := func(t *testing.T, body string) (*Program, error) {
		dir := t.TempDir()
		for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": decls + "fn main()\n" + body + "end\n"} {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		return Load(filepath.Join(dir, "main.nomi"))
	}
	p, err := load(t, "    dbg (Narrow(lib.Open(5)), Coded.option_from(lib.code()))\n")
	if err != nil {
		t.Fatalf("the program does not load, and a type over another file's type takes that type's literal: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	if want := "dbg line 20: (Narrow(lib.Open(5)), Coded.option_from(lib.code())) = (Narrow(Open(5)), Some(Coded(<opaque Code>)))\n"; out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
	private := func(name string) string {
		return "constructor of opaque type '" + name + "' is private to `lib.nomi` — use an exported constructor function"
	}
	for _, tc := range []struct{ name, body, want string }{
		{"the opaque type's call form", "    dbg Mine(lib.Secret([1]))\n", private("Secret")},
		{"the opaque type's named literal", "    dbg Mine(lib.Secret[1])\n", private("Secret")},
		{"an unnamed literal", "    dbg Mine([1])\n", "type mismatch: expected Mine, got List<Int>"},
		{"a validated opaque type's call form", "    dbg Coded(lib.Code(5))\n", private("Code")},
		{"an opaque tuple type's named literal", "    dbg Held(lib.Hidden(1, \"x\"))\n", private("Hidden")},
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
