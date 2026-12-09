package vmhost

import (
	"context"
	"strings"
	"testing"
)

// The call form of a generic subtype or `type` builds the instance its
// position expects (spec §4 *Distinct Types*, *Generic subtypes*): its
// value is checked against what that instance wraps, a literal element
// against the element's rule when the program is compiled.

const expectedArgsTypes = `subtype Short<T> List<T>
    when fn xs -> List.length(xs) < 3
end

subtype Sorted2<T> (T, T) where T: Comparable
    when fn p -> p.first <= p.second
end

type Loud<T> List<T>
    when fn xs -> not Iter.empty?(xs)
end

type Tagged<T> (String, T) end

type Ids<T> List<T> end

fn total(xs: Short<PositiveInt>) -> Int
    Iter.sum(xs)
end

`

func TestDistinctExpectedArgs_TheCallFormRunsAtTheInstanceExpected(t *testing.T) {
	p, err := LoadSource("main", "import std::io\n\n"+expectedArgsTypes+`fn main()
    a: Short<PositiveInt> = Short([1, 2])
    io.inspect(a)
    io.inspect(total(Short([3, 4])))
    b: Sorted2<PositiveInt> = Sorted2(1, 2)
    io.inspect(b)
    c: Loud<PositiveInt> = Loud([5])
    io.inspect(c)
    d: Tagged<PositiveInt> = Tagged(("n", 6))
    io.inspect(d)
    e: Ids<PositiveInt> = Ids([7, 8])
    io.inspect(e)
    io.inspect(Short([-1]))
end
`)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := "[1, 2]\n7\n(1, 2)\nLoud([5])\nTagged(\"n\", 6)\nIds([7, 8])\n[-1]\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}

// A literal element that breaks the rule of the instance's element type,
// and a literal that breaks the subtype's own rule at that instance, do
// not compile.
func TestDistinctExpectedArgs_TheInstancesRulesAreChecked(t *testing.T) {
	const positive = "0 is not a PositiveInt: PositiveInt is a subtype of NonZeroInt, and NonZeroInt's rule `fn n -> n != 0` is false"
	for _, tc := range []struct{ name, body, want string }{
		{"an element of a subtype's literal", "    a: Short<PositiveInt> = Short([1, 0])\n    dbg a\n", positive},
		{"an argument's element", "    dbg total(Short([0]))\n", positive},
		{"a subtype's own rule", "    a: Short<PositiveInt> = Short([1, 2, 3])\n    dbg a\n",
			"this Short<PositiveInt> literal breaks its rule: `fn xs -> List.length(xs) < 3` is false"},
		{"an element of a subtype of a tuple", "    b: Sorted2<PositiveInt> = Sorted2(0, 2)\n    dbg b\n", positive},
		{"an element of a validated type's literal", "    c: Loud<PositiveInt> = Loud([0])\n    dbg c\n", positive},
		{"an element of a type over a tuple", "    d: Tagged<PositiveInt> = Tagged((\"n\", 0))\n    dbg d\n", positive},
		{"an element of a type over a list", "    e: Ids<PositiveInt> = Ids([0])\n    dbg e\n", positive},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, expectedArgsTypes+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

const expectedArgsNamedTypes = `type Ids<T> List<T> end

type Path<T> Vector<T> end

type Tags<T> Set<T> end

type Kvs<V> Map<String, V> end

type Loud<T> List<T>
    when fn xs -> not Iter.empty?(xs)
end

fn total(ids: Ids<PositiveInt>) -> Int
    Ids(xs) = ids
    Iter.sum(xs)
end

`

// A generic type's named literal builds the instance its position expects,
// as its call form does, and runs.
func TestDistinctExpectedArgs_TheNamedLiteralRunsAtTheInstanceExpected(t *testing.T) {
	p, err := LoadSource("main", "import std::io\n\n"+expectedArgsNamedTypes+`fn main()
    a: Ids<PositiveInt> = Ids[1, 2]
    io.inspect(a)
    io.inspect(total(Ids[3, 4]))
    b: Path<PositiveInt> = Path[5]
    io.inspect(b)
    c: Tags<PositiveInt> = Tags[6]
    io.inspect(c)
    d: Kvs<PositiveInt> = Kvs{"a" => 7}
    io.inspect(d)
    e: Loud<PositiveInt> = Loud[8]
    io.inspect(e)
    f: List<Ids<PositiveInt>> = [Ids[9], Ids[10, 11]]
    io.inspect(f)
    io.inspect(Ids[-1])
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
		`7`,
		`Path(Vector[5])`,
		`Tags(Set[6])`,
		`Kvs({"a" => 7})`,
		`Loud([8])`,
		`[Ids([9]), Ids([10, 11])]`,
		`Ids([-1])`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}

// A literal element that breaks the rule of the instance's element type,
// and a named literal that breaks its type's own rule at that instance, do
// not compile.
func TestDistinctExpectedArgs_TheNamedLiteralsInstanceRulesAreChecked(t *testing.T) {
	const positive = "0 is not a PositiveInt: PositiveInt is a subtype of NonZeroInt, and NonZeroInt's rule `fn n -> n != 0` is false"
	for _, tc := range []struct{ name, body, want string }{
		{"an element of a list", "    a: Ids<PositiveInt> = Ids[1, 0]\n    dbg a\n", positive},
		{"an argument's element", "    dbg total(Ids[0])\n", positive},
		{"an element of a vector", "    a: Path<PositiveInt> = Path[0]\n    dbg a\n", positive},
		{"an element of a set", "    a: Tags<PositiveInt> = Tags[0]\n    dbg a\n", positive},
		{"a value of a map", "    a: Kvs<PositiveInt> = Kvs{\"a\" => 0}\n    dbg a\n", positive},
		{"an element of a validated type's literal", "    a: Loud<PositiveInt> = Loud[0]\n    dbg a\n", positive},
		{"a validated type's own rule", "    a: Loud<PositiveInt> = Loud[]\n    dbg a\n",
			"this Loud<PositiveInt> literal breaks its rule: `fn xs -> not Iter.empty?(xs)` is false"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, expectedArgsNamedTypes+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}
