package vmhost_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// A Float in a generic parameter's Float slot lowers and runs, as a Float
// literal does in weighted's NonNegativeFloat slot beside a T, and an integer
// literal there is a Float, in a list and in a subtype of one. An Int value
// there is the checker's type mismatch, never a call the builder declines.
func TestGenericFloatSlot_FloatsRunAndIntValuesAreRejected(t *testing.T) {
	got := runSourceOutput(t, `import std::io
import std::random.Generator

fn weight<T>(pair: (Float, T)) -> Float
    pair.first
end

fn total<T>(pairs: List<(Float, T)>) -> Float
    pairs |> Iter.sum_by(&weight(&1))
end

fn main()
    io.print(weight((10.0, "x")))
    io.print(total([(1, "a"), (2.5, "b")]))
    io.print(Generator.weighted([(0.0, "never")]) |> Result.is_err())
    io.print(Generator.weighted([(10, "always")]) |> Result.is_ok())
end
`)
	if want := "10.0\n3.5\nTrue\nTrue\n"; got != want {
		t.Fatalf("output: got %q, want %q", got, want)
	}

	for _, tc := range []struct{ decl, want string }{
		{"fn slot<T>(pairs: List<(Float, T)>) -> Int\n    List.length(pairs)\nend\n",
			"argument 1: expected List<(Float, T)>, got List<(Int, String)>"},
		{"fn slot<T>(pairs: NonEmptyList<(Float, T)>) -> Int\n    List.length(pairs)\nend\n",
			"argument 1: expected NonEmptyList<(Float, T)>, got NonEmptyList<(Int, String)>"},
		{"import std::random.Generator\n\nfn slot<T>(pairs: NonEmptyList<(NonNegativeFloat, T)>) -> Bool\n    Generator.weighted(pairs) |> Result.is_ok()\nend\n",
			"argument 1: expected NonEmptyList<(NonNegativeFloat, T)>, got NonEmptyList<(Int, String)>"},
	} {
		_, err := vmhost.LoadSource("main.nomi", tc.decl+"\nfn count() -> Int\n    10\nend\n\nfn main()\n    n = count()\n    _ = slot([(n, \"bad\")])\nend\n")
		if err == nil {
			t.Fatalf("the front end accepts an Int value in the Float slot of:\n%s", tc.decl)
		}
		if !strings.Contains(err.Error(), tc.want) {
			t.Fatalf("error: got %v, want one containing %q", err, tc.want)
		}
	}

	// A negative literal there is a NonNegativeFloat literal that breaks
	// its rule, rejected when the program is compiled.
	_, err := vmhost.LoadSource("main.nomi", `import std::random.Generator

fn main()
    _ = Generator.weighted([(1.0, "ok"), (-1.0, "bad")])
end
`)
	if err == nil {
		t.Fatal("the front end accepts a negative weight in weighted's list")
	}
	if want := "-1.0 is not a NonNegativeFloat"; !strings.Contains(err.Error(), want) {
		t.Fatalf("error: got %v, want one containing %q", err, want)
	}
}
