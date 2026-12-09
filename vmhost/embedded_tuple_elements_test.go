package vmhost

import (
	"context"
	"strings"
	"testing"
)

// An enum that embeds a type over a tuple builds it from the tuple or from
// its elements, as the type's own call form does (spec §4 *Embedded
// Types*), for a plain type, a validated type and a type over a subtype of
// a tuple. The built value is the type's, widened: it matches the
// variant's pattern and equals the value the other form builds.
func TestEmbeddedTuple_TheElementsFormRuns(t *testing.T) {
	const decls = `type P (Int, Int) end

type Named (String, Int, Bool) end

type Ordered (Int, Int)
    when fn p -> p.first <= p.second
end

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

type Ends Asc end

type UserId String end

enum E
    embeds P
    embeds Named
    embeds Ordered
    embeds Ends
    embeds UserId
    Nothing
end

fn show(e: E) -> String
    case e
        .P(a, b)        -> "P ${a} ${b}"
        .Named(s, n, _) -> "Named ${s} ${n}"
        .Ordered(p)     -> "Ordered ${p.first}"
        .Ends(_)        -> "Ends"
        .UserId(s)      -> "UserId ${s}"
        .Nothing        -> "Nothing"
    end
end

`
	p, err := LoadSource("main", "import std::io\n\n"+decls+`fn main()
    io.inspect(E.P((1, 2)))
    io.inspect(E.P(1, 2))
    n = 5
    io.inspect(E.P(n, n + 1))
    io.inspect(E.Named("a", 1, True))
    io.inspect(E.Ordered(1, 2))
    io.inspect(E.Ordered((1, 2)))
    io.inspect(E.Ends(1, 2))
    io.inspect(E.UserId("bob"))
    e: E = .P(3, 4)
    io.inspect(show(e))
    io.inspect(show(E.Named("x", 2, False)))
    io.inspect(E.P(1, 2) == E.P((1, 2)))
    io.inspect([E.P(1, 2), E.Nothing])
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
		`P(1, 2)`,
		`P(1, 2)`,
		`P(5, 6)`,
		`Named("a", 1, True)`,
		`Ordered(1, 2)`,
		`Ordered(1, 2)`,
		`Ends((1, 2))`,
		`UserId("bob")`,
		`"P 3 4"`,
		`"Named x 2"`,
		`True`,
		`[P(1, 2), Nothing]`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	// The elements are a literal checked against the embedded type's rule.
	for _, tc := range []struct{ body, want string }{
		{"    dbg E.Ordered(2, 1)\n", "this Ordered literal breaks its rule: `fn p -> p.first <= p.second` is false"},
		{"    dbg E.Ends(2, 1)\n", "this Ends literal breaks the rule of Asc: Ends wraps Asc, and its rule `fn p -> p.first <= p.second` is false"},
	} {
		ds := literalDiagnostics(t, decls+"fn main()\n"+tc.body+"end\n")
		if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
			t.Errorf("%s: diagnostics = %v, want one reading %q", strings.TrimSpace(tc.body), ds, tc.want)
		}
	}
}
