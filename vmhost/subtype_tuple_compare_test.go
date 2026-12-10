package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A value of a subtype of a tuple compares as its tuple does (spec §5
// *Equality and Ordering Semantics*): `==`, `!=` and the orderings on two
// of them, beside the tuple itself, under a type parameter, inside a
// collection, and as a Set element and a Map key.
func TestSubtypeTuple_ValuesCompareAsTheirTuple(t *testing.T) {
	p, err := LoadSource("main", `import std::io

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

subtype Named (String, PositiveInt)
    when fn p -> p.first != ""
end

type Ends Asc end

fn same?<T>(a: T, b: T) -> Bool where T: Equatable
    a == b
end

fn main()
    a: Asc = (1, 2)
    b = Asc(1, 3)
    t = (1, 2)
    io.inspect([a == a, a == b, a != b, a == t, t == a])
    io.inspect([a < b, b <= a, a > b, b >= a])
    io.inspect([same?(a, b), same?(a, a)])
    n: Named = ("x", 1)
    io.inspect([n == n, n == Named("y", 1)])
    io.inspect([Ends(1, 2) == Ends(1, 2), Ends(1, 2) != Ends(1, 3)])
    io.inspect([[a, b] == [a, b], Some(a) == Some(b)])
    s: Set<Asc> = Set[a, b, a]
    io.inspect(Set.size(s))
    m = {a => "one", b => "two"}
    io.inspect(Map.get(m, b))
end
`)
	if err != nil {
		t.Fatalf("the front end accepts this, and it does not load: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`[True, False, True, True, True]`,
		`[True, False, False, True]`,
		`[False, True]`,
		`[True, False]`,
		`[True, True]`,
		`[True, False]`,
		`2`,
		`Some("two")`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}
