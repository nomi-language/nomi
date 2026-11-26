package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A `type` with a rule over a validated type (spec §4 *Validated types*)
// is built from a literal of the type it wraps, and the literal is checked
// against both rules when the program is compiled: the wrapped type's on
// the value that type wraps, then its own on the wrapped type's value.

const validatedOverValidated = `type A List<Int> when fn xs -> List.length(xs) < 3

type B A when fn a -> a != A[]

subtype Short List<Int> when fn xs -> List.length(xs) < 5

type E Short when fn xs -> List.length(xs) > 0

type F E when fn e -> e != E[7]

`

func TestValidatedOverValidated_LiteralsThatKeepBothRulesRun(t *testing.T) {
	p, err := LoadSource("main", "import std::io\n\n"+validatedOverValidated+`fn main()
    io.inspect(B([1, 2]))
    io.inspect(B(A[1]))
    b: B = B([4])
    io.inspect(b)
    io.inspect(F([1, 2, 3, 4]))
    io.inspect(F(E[8]))
    io.inspect(B.try_from(A[]))
    io.inspect(B.try_from(A[5]))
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
