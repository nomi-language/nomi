package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A subtype of a tuple, and a `type` over a tuple with a rule in its
// chain (spec §4 *Literals and `option_from`*, *Validated
// types*): no form builds a value that breaks the rule. A literal is
// checked when the program is compiled on every route a value takes into
// the type, and a tuple with a part computed when the program runs does not
// compile.

const tupleSubtypes = `subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

subtype Tight Asc
    when fn p -> p.second - p.first < 3
end

subtype Sorted2<T> (T, T) where T: Comparable
    when fn p -> p.first <= p.second
end

type Ordered (Int, Int)
    when fn p -> p.first <= p.second
end

type Held Asc end

struct Span
    ends:  Asc
    label: String
end

fn width(Asc(low, high): Asc) -> Int
    high - low
end

fn unit() -> Asc
    (0, 1)
end

`

// Every form that builds a value from a literal that keeps the rule runs,
// and the value is the tuple.
func TestSubtype_ATupleSubtypesLiteralsRun(t *testing.T) {
	p, err := LoadSource("main", "import std::io\n\n"+tupleSubtypes+`fn main()
    io.inspect(Asc((1, 2)))
    io.inspect(Asc(1, 2))
    a: Asc = (3, 4)
    io.inspect(a)
    io.inspect(Asc(a))
    io.inspect(width((5, 9)))
    io.inspect(Span{ends: (1, 2), label: "s"})
    io.inspect(unit())
    xs: List<Asc> = [(1, 2), (3, 3)]
    io.inspect(xs)
    m: Map<String, Asc> = {"k" => (0, 0)}
    io.inspect(m)
    o: Option<Asc> = Some((1, 2))
    io.inspect(o)
    s = Span{ends: (1, 2), label: "s"}
    io.inspect({..s, ends: (2, 5)})
    io.inspect(Tight((1, 2)))
    io.inspect(Tight(1, 2))
    t: Tight = (4, 5)
    io.inspect(t)
    io.inspect(Sorted2(("a", "b")))
    io.inspect(Sorted2(1, 2))
    g: Sorted2<Float> = (1.0, 2.5)
    io.inspect(g)
    io.inspect(Ordered((1, 2)))
    io.inspect(Ordered(1, 2))
    io.inspect(Held((1, 2)))
    nested: (Asc, Asc) = ((1, 2), (3, 4))
    io.inspect(nested)
    io.inspect(Asc.option_from((2, 1)))
    io.inspect(Asc.option_from((1, 1)))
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
		`(1, 2)`,
		`(1, 2)`,
		`(3, 4)`,
		`(3, 4)`,
		`4`,
		`Span{ends: (1, 2), label: "s"}`,
		`(0, 1)`,
		`[(1, 2), (3, 3)]`,
		`{"k" => (0, 0)}`,
		`Some((1, 2))`,
		`Span{ends: (2, 5), label: "s"}`,
		`(1, 2)`,
		`(1, 2)`,
		`(4, 5)`,
		`("a", "b")`,
		`(1, 2)`,
		`(1.0, 2.5)`,
		`Ordered(1, 2)`,
		`Ordered(1, 2)`,
		`Held((1, 2))`,
		`((1, 2), (3, 4))`,
		`None`,
		`Some((1, 1))`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}

// Each form whose literal breaks the rule is the one error at the literal
// that names the rule, whatever route the literal takes.
func TestSubtype_NoRouteBuildsATupleThatBreaksItsRule(t *testing.T) {
	const asc = "this Asc literal breaks its rule: `fn p -> p.first <= p.second` is false"
	const ordered = "this Ordered literal breaks its rule: `fn p -> p.first <= p.second` is false"
	for _, tc := range []struct{ name, body, want string }{
		{"the call form on a tuple", "    dbg Asc((2, 1))\n", asc},
		{"the call form on the elements", "    dbg Asc(2, 1)\n", asc},
		{"a typed binding", "    a: Asc = (2, 1)\n    dbg a\n", asc},
		{"an argument", "    dbg width((2, 1))\n", asc},
		{"a field", "    dbg Span{ends: (2, 1), label: \"s\"}\n", asc},
		{"a field of a struct update", "    s = Span{ends: (1, 2), label: \"s\"}\n    dbg {..s, ends: (2, 1)}\n", asc},
		{"a patch", "    s = Span{ends: (1, 2), label: \"s\"}\n    dbg Struct.update(s, {ends: (2, 1)})\n", asc},
		{"an element of a list", "    xs: List<Asc> = [(1, 2), (2, 1)]\n    dbg xs\n", asc},
		{"a value of a map", "    m: Map<String, Asc> = {\"k\" => (2, 1)}\n    dbg m\n", asc},
		{"an element of a tuple", "    n: (Asc, Asc) = ((1, 2), (2, 1))\n    dbg n\n", asc},
		{"an argument of a generic call", "    o: Option<Asc> = Some((2, 1))\n    dbg o\n", asc},
		{"a subtype of the subtype", "    dbg Tight((1, 9))\n",
			"this Tight literal breaks its rule: `fn p -> p.second - p.first < 3` is false"},
		{"a subtype of the subtype, by its elements", "    dbg Tight(1, 9)\n",
			"this Tight literal breaks its rule: `fn p -> p.second - p.first < 3` is false"},
		{"the rule of a parent", "    t: Tight = (2, 1)\n    dbg t\n",
			"this Tight literal breaks the rule of Asc, a supertype of it: `fn p -> p.first <= p.second` is false"},
		{"a generic subtype's call form", "    dbg Sorted2((\"b\", \"a\"))\n",
			"this Sorted2<String> literal breaks its rule: `fn p -> p.first <= p.second` is false"},
		{"a generic subtype, by its elements", "    dbg Sorted2(2, 1)\n",
			"this Sorted2<Int> literal breaks its rule: `fn p -> p.first <= p.second` is false"},
		{"a generic subtype where it is expected", "    g: Sorted2<Float> = (2.0, 1.5)\n    dbg g\n",
			"this Sorted2<Float> literal breaks its rule: `fn p -> p.first <= p.second` is false"},
		{"a validated type's call form on a tuple", "    dbg Ordered((2, 1))\n", ordered},
		{"a validated type's call form on the elements", "    dbg Ordered(2, 1)\n", ordered},
		{"a type over the subtype", "    dbg Held((2, 1))\n", asc},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, tupleSubtypes+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
	fn := "fn unit2() -> Asc\n    (2, 1)\nend\n\nfn main()\n    dbg unit2()\nend\n"
	if ds := literalDiagnostics(t, tupleSubtypes+fn); len(ds) != 1 || ds[0].Message != asc || ds[0].Code != InvalidSubtypeCode {
		t.Errorf("a result: diagnostics = %v, want one reading %q", ds, asc)
	}
}

// A tuple with a part the program computes, and a computed tuple, do not
// compile on any route: the checker's error names `option_from`.
func TestSubtype_ATupleComputedWhenTheProgramRunsDoesNotCompile(t *testing.T) {
	const part = " is a subtype: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not"
	for _, tc := range []struct{ name, body, want, help string }{
		{"the call form on a tuple", "    dbg Asc((2, n))\n", "Asc" + part, "`Asc.option_from(...)`"},
		{"the call form on the elements", "    dbg Asc(2, n)\n", "Asc" + part, "`Asc.option_from(...)`"},
		{"a typed binding", "    a: Asc = (2, n)\n    dbg a\n", "Asc" + part, "`Asc.option_from(...)`"},
		{"an argument", "    dbg width((2, n))\n", "Asc" + part, "`Asc.option_from(...)`"},
		{"a field", "    dbg Span{ends: (2, n), label: \"s\"}\n", "Asc" + part, "`Asc.option_from(...)`"},
		{"an element of a list", "    xs: List<Asc> = [(2, n)]\n    dbg xs\n", "Asc" + part, "`Asc.option_from(...)`"},
		{"a subtype of the subtype", "    dbg Tight(2, n)\n", "Tight" + part, "`Tight.option_from(...)`"},
		{"a generic subtype", "    dbg Sorted2(2, n)\n", "Sorted2" + part, "`Sorted2.option_from(...)`"},
		{"a validated type's elements", "    dbg Ordered(2, n)\n",
			"Ordered is a validated type: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not", "`Ordered.option_from(...)`"},
		{"a validated type's tuple", "    dbg Ordered((2, n))\n",
			"Ordered(...) takes a literal: Ordered is a validated type, and a value computed when the program runs may not satisfy its rule `fn p -> p.first <= p.second`", "`Ordered.option_from((2, n))`"},
		{"a computed tuple in the call form", "    t = (2, n)\n    dbg Asc(t)\n",
			"Asc(...) takes a literal: Asc is a subtype, and a (Int, Int) computed when the program runs may not satisfy its rule", "`Asc.option_from(...)`"},
		{"a computed tuple where the subtype is expected", "    t = (2, n)\n    a: Asc = t\n    dbg a\n",
			"type mismatch: expected Asc, got (Int, Int)", "`Asc.option_from(...)`"},
		{"a computed tuple in a validated type's call form", "    t = (2, n)\n    dbg Ordered(t)\n",
			"Ordered(...) takes a literal: Ordered is a validated type, and a (Int, Int) computed when the program runs may not satisfy its rule `fn p -> p.first <= p.second`", "`Ordered.option_from(t)`"},
		{"a piped tuple", "    t = (2, n)\n    t |> Asc() |> dbg\n",
			"Asc() takes a literal: Asc is a subtype, and a (Int, Int) computed when the program runs may not satisfy its rule", "`Asc.option_from(...)`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, tupleSubtypes+"fn main()\n    n = 1\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Fatalf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
			if help := strings.Join(ds[0].Hints, "\n"); !strings.Contains(help, tc.help) {
				t.Errorf("help = %q, want it to name %s", help, tc.help)
			}
		})
	}
}
