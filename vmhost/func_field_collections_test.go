package vmhost_test

import "testing"

// A struct field holding a function over a Range or a Set is a value the VM
// carries, as one over a List is. The field walk decides a Range or a Set
// parameter as the value it is, never as a declared struct, whose walk
// refuses the std instance's fields. std::actors' private Caller holds such
// a function, which an actor over a Range or a Set reaches.
func TestRun_AFunctionFieldOverARangeOrASetLowers(t *testing.T) {
	out, err := runVM(t, `import std::io

struct Probe
    measure: Option<(Range<Int>) -> Int>
    count: Option<(Set<Int>) -> Int>
end

fn main()
    p = Probe{measure: Some(fn r -> Iter.count(r)), count: Some(fn s -> Iter.count(s))}
    a = p.measure |> Option.map(fn m -> m(1..4)) |> Option.with_default(0)
    b = p.count |> Option.map(fn c -> c(Set[1, 2])) |> Option.with_default(0)
    io.print("${a} ${b}")
end
`)
	if err != nil {
		t.Fatalf("the program does not run: %v", err)
	}
	if out != "3 2\n" {
		t.Fatalf("output %q, want %q", out, "3 2\n")
	}
}
