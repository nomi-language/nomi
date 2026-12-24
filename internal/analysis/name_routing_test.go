package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// nameRoutingDecls declares `place`, whose second slot takes any value and
// whose last takes a function, both with a default, so every call below is
// accepted wherever its second argument lands and only the record of the
// call says where that was.
const nameRoutingDecls = `
struct State
    n: Int

    once initial = State{n: 1}

    fn bump(n: Int) -> Int
        n + 1
    end
end

enum Mode
    Slow
    Of(Int)
end

once base = 7

fn double(n: Int) -> Int
    n * 2
end

fn place<T>(_id: Int, _state: T = todo, _f: (Int) -> Int = double) -> Unit
    Unit
end

fn main()
    io.print("x")
end
`

// A name routes to the last parameter only when it can be a function (spec
// §7 *Lambdas at Call Sites*). One whose type is known to be anything else
// stays in the slot it is written in.
//
// An application field needs a project to boot it, so vmhost's
// TestRun_ANameThatCannotBeAFunctionStaysInItsSlot holds its two cases.
func TestNameRouting_ANameThatCannotBeAFunctionStaysPut(t *testing.T) {
	const own, last = 1, 2
	for _, tc := range []struct {
		what, body string
		want       int
	}{
		{"a local of a plain type", "start = 5\n    place(1, start)", own},
		{"a local in parentheses", "start = 5\n    place(1, (start))", own},
		{"a local through a pipe", "start = 5\n    1 |> place(start)", own},
		{"a parameter of a plain type", "place(1, n)", own},
		{"a value whose type is a type parameter", "place(1, s)", own},
		{"a once", "place(1, base)", own},
		{"a type's once", "place(1, State.initial)", own},
		{"a variant with no payload", "place(1, Mode.Slow)", own},
		{"a named function", "place(1, double)", last},
		{"a type's function", "place(1, State.bump)", last},
		{"a local bound to a lambda", "f = fn x: Int -> x * 2\n    place(1, f)", last},
		{"a local that copies a function", "g = double\n    place(1, g)", last},
		{"a parameter of a function type", "place(1, h)", last},
	} {
		t.Run(tc.what, func(t *testing.T) {
			src := "import std::io\n" + nameRoutingDecls +
				"\nfn demo<S>(n: Int, h: (Int) -> Int, s: S) -> Unit\n    _ = (n, h, s)\n    " + tc.body + "\nend\n"
			fa, errs := checkSourceWithStdlib(src)
			if len(errs) > 0 {
				t.Fatalf("%s: the front end rejects it: %v", tc.body, errs)
			}
			placed := 0
			for n, rc := range fa.Calls {
				call, ok := n.(*ast.Call)
				if !ok {
					continue
				}
				callee, ok := call.Func.(*ast.Ident)
				if !ok || callee.Name != "place" {
					continue
				}
				placed++
				if got := rc.ArgSlots(len(call.Args))[len(call.Args)-1]; got != tc.want {
					t.Errorf("%s: the last argument fills slot %d, want %d", tc.body, got, tc.want)
				}
			}
			if placed != 1 {
				t.Fatalf("%d calls of place are recorded, want 1", placed)
			}
		})
	}
}
