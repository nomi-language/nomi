package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A value that is already of a `type` with a rule, or of a validated
// struct, is used as it is: the type's call form on it is one error that
// says the call is not needed (spec §4 *Validated types*). A subtype's call
// form takes a value already of the subtype, which runs as the value.
func TestCallForm_AValueAlreadyOfTheTypeRunsAsItIs(t *testing.T) {
	const decls = `type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

type Percent Int
    when fn n -> n <= 100
end

subtype Port Int
    when fn port -> port >= 1 and port <= 65535
end

subtype Pair List<Int>
    when fn xs -> List.length(xs) == 2
end

struct Span
    low:  Int
    high: Int
    when fn span -> span.low <= span.high
end

enum Amount
    embeds Percent
end

fn total(a: Amount) -> Int
    case a
        .Percent(n) -> n
    end
end

`
	const sound = `fn main()
    f = Few[1, 2]
    dbg f
    p: Port = 80
    dbg Port(p)
    p |> Port() |> dbg
    pair: Pair = [1, 2]
    dbg Pair(pair)
    pc = Percent(5)
    dbg total(pc)
    s = Span{low: 1, high: 2}
    dbg s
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
		`dbg line 35: f = Few([1, 2])`,
		`dbg line 37: Port(p) = 80`,
		`dbg line 38: p |> Port() = 80`,
		`dbg line 40: Pair(pair) = [1, 2]`,
		`dbg line 42: total(pc) = 5`,
		`dbg line 44: s = Span{low: 1, high: 2}`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	for _, tc := range []struct{ name, body, want string }{
		{"a validated type", "f = Few[1, 2]\n    dbg Few(f)", "Few(...) is not needed: `f` is already a Few"},
		{"a validated type, piped", "f = Few[1, 2]\n    f |> Few() |> dbg", "Few() is not needed: `f` is already a Few"},
		{"a validated struct", "s = Span{low: 1, high: 2}\n    dbg Span(s)", "Span(...) is not needed: `s` is already a Span"},
		{"through an enum that embeds the type", "pc = Percent(5)\n    dbg Amount.Percent(pc)",
			"Amount.Percent constructs a Percent with Amount.Percent(<Int>); this argument is already a Percent — use it where an Amount is expected and it widens"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+"fn main()\n    "+tc.body+"\nend\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}
