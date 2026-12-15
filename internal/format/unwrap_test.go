package format

import "testing"

// An unwrap is written `must` before what it unwraps, in every position.
func TestUnwrap_IsWrittenMust(t *testing.T) {
	roundTrip(t, `fn main()
    a = must half(4)
    b = must Map.get(m, "k")
    c = must Row.get<Int>(row, "n")
    d = "4" |> must String.to_int() |> Int.abs()
    e = (must user.address).city
    f = Iter.map(xs, fn x -> must half(x))
    g = not must found and must x == y
    h = must (a |> b())
end
`)
	migrates(t, "fn main()\n    a = must Map.get( m,\"k\" )\nend\n", "fn main()\n    a = must Map.get(m, \"k\")\nend\n")
}
