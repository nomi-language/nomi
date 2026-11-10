package vmhost_test

import "testing"

// A derived Equatable compares a Range field through `Equatable.equal`, and
// a derived Hashable hashes it through `Hashable.hash`, neither of which
// std's Range declares an impl of: they are Range's structural equality,
// as `==` on two Ranges is, and the hash that agrees with it.
func TestRun_DerivedEqualityOverARangeField(t *testing.T) {
	out := runOutput(t, `import std::io

struct Drv {
    v: Range<Int>
}

derive Equatable for Drv
derive Hashable for Drv

fn main() {
    d = Drv{v: 1..4}
    io.print(Debug.inspect(d == d))
    io.print(Debug.inspect(d == Drv{v: 1..5}))
    io.print(Debug.inspect(Equatable.equal(1..4, 2..4)))
    io.print(Debug.inspect(Hashable.hash(d) == Hashable.hash(Drv{v: 1..4})))
}
`)
	if want := "True\nFalse\nFalse\nTrue\n"; out != want {
		t.Fatalf("got %q, want %q", out, want)
	}
}
