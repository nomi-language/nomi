package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A generic type or subtype over another generic one runs at its own type
// arguments whatever the two declarations name their parameters, and a
// generic call form solves its arguments from a value that is already what
// it builds.
func TestSubtype_AGenericChainRunsAtItsOwnArguments(t *testing.T) {
	const src = `type Short<T> List<T> when fn xs -> List.length(xs) < 4

type Tiny<T> Short<T> when fn Short(xs) -> List.length(xs) < 2

subtype S<T> List<T> when fn xs -> List.length(xs) < 4

subtype S2<T> S<T> when fn xs -> List.length(xs) < 3

subtype S3<T> S2<T> when fn xs -> List.length(xs) < 2

type Pair<A, B> (A, B)

type Flip<A, B> Pair<B, A> when fn Pair(_, _) -> True

type Held<T> S<T>

fn held(xs: S<String>) -> Held<String>
    xs |> Held()
end

fn main()
    dbg Tiny(["a"])
    dbg Tiny(Short["b"])
    dbg S3(["c"])
    dbg S3["d"]
    dbg Flip(Pair("e", 1))
    dbg held(["f"])
    dbg Held(S["g"])
    dbg Held(S([1]))
end
`
	p, err := LoadSource("main", src)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 22: Tiny(["a"]) = Tiny(Short(["a"]))`,
		`dbg line 23: Tiny(Short["b"]) = Tiny(Short(["b"]))`,
		`dbg line 24: S3(["c"]) = ["c"]`,
		`dbg line 25: S3["d"] = ["d"]`,
		`dbg line 26: Flip(Pair("e", 1)) = Flip(Pair("e", 1))`,
		`dbg line 27: held(["f"]) = Held(["f"])`,
		`dbg line 28: Held(S["g"]) = Held(["g"])`,
		`dbg line 29: Held(S([1])) = Held([1])`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
	// A literal that breaks a rule of the chain is refused at its arguments.
	ds := literalDiagnostics(t, strings.Replace(src, `dbg Tiny(["a"])`, `dbg Tiny(["a", "b"])`, 1))
	const broken = "this Tiny<String> literal breaks its rule: `fn Short(xs) -> List.length(xs) < 2` is false"
	if len(ds) != 1 || ds[0].Message != broken {
		t.Errorf("diagnostics = %v, want one reading %q", ds, broken)
	}
}
