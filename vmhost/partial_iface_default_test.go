package vmhost_test

import "testing"

// A partial over an interface function that leaves a defaulted parameter
// open fills it, when called without it, from the default of the impl that
// runs, even when no erased receiver can dispatch the function (`grow`
// returns `List<self>`): each impl function builds an accessor for each
// defaulted slot whether or not its interface function dispatches
// (slotAccessorMethod). Ring declares its own default, 2; Dot inherits the
// interface's, 1. The first two lines are the program the gap was pinned by.
func TestPartialIfaceDefault_AnUndispatchableFunctionFillsItsOpenSlot(t *testing.T) {
	out := runOutput(t, `import std::io

pub interface Grow
    open fn grow(value: self, by: Int = 1) -> List<self>
        if by > 0 then [value] else []
    end
end

pub struct Ring
    r: Int
end

impl Grow for Ring
    fn grow(g: Ring, by: Int = 2) -> List<Ring>
        [Ring{r: g.r + by}]
    end
end

pub struct Dot
    d: Int
end

impl Grow for Dot end

fn main()
    ring = Ring{r: 2}
    h = &Grow.grow(&1, &2)
    io.print("${List.length(h(ring))}")
    io.print("${List.first(h(ring)) |> Option.map(fn r -> r.r)}")
    k = &Grow.grow(&1, &2)
    io.print("${List.first(k(Dot{d: 7})) |> Option.map(fn d -> d.d)}")
end
`)
	if want := "1\nSome(4)\nSome(7)\n"; out != want {
		t.Fatalf("output %q, want %q", out, want)
	}
}
