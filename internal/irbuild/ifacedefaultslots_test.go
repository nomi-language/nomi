package irbuild

import "testing"

// A call of an interface function whose receiver's type is known where it
// is lowered reaches one impl function, and each parameter it leaves out
// takes that function's default when it declares one and the interface's
// otherwise (spec §12 *Item kinds*). Ring declares `scale` and inherits
// `tail`, whose interface default reads the scale Ring's default made.

// ifaceSlotsRing implements Shape (ifaceDispatchShape) for Ring, whose
// `area` declares a default for `scale` only, through `mark`, private to
// the file that declares it.
const ifaceSlotsRing = `fn mark(label: String, n: Int) -> Int
    io.print(label)
    n
end

pub struct Ring
    r: Int
end

impl Shape for Ring
    fn side(g: Ring) -> Int
        g.r
    end

    fn area(g: Ring, scale: Int = mark("ring scale", g.r * 10), tail: Int) -> Int
        g.r * scale + tail
    end
end
`

// ifaceSlotsCalls call Ring's `area` every way that leaves a defaulted
// parameter out, the last on a Shape value.
const ifaceSlotsCalls = `fn main()
    ring = Ring{r: 2}
    io.print("qualified ${Shape.area(ring)}")
    io.print("piped ${ring |> Shape.area()}")
    io.print("named ${Shape.area(value: ring)}")
    io.print("named after ${Shape.area(value: ring, tail: written(1))}")
    io.print("type parameter ${via(ring)}")
    f = &Shape.area(&1)
    io.print("partial ${f(ring)}")
    s: Shape = ring
    io.print("erased ${Shape.area(s)}")
end
`

// Each call takes Ring's scale, 20, and the interface's tail, 20 + 2.
const ifaceSlotsWant = "ring scale\nshape tail\nqualified 62\n" +
	"ring scale\nshape tail\npiped 62\n" +
	"ring scale\nshape tail\nnamed 62\n" +
	"written\nring scale\nnamed after 41\n" +
	"ring scale\nshape tail\ntype parameter 62\n" +
	"ring scale\nshape tail\npartial 62\n" +
	"ring scale\nshape tail\nerased 62\n"

func TestIfaceDefault_KnownReceiverTakesEachSlotsDefault(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	t.Run("one file", func(t *testing.T) {
		verifyLambdaProgram(t, "import std::io\n\n"+ifaceDispatchShape+"\n"+ifaceSlotsRing+"\n"+ifaceDispatchHelpers+"\n"+ifaceSlotsCalls, ifaceSlotsWant)
	})
}
