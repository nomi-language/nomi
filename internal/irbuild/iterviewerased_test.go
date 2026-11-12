package irbuild

import "testing"

// A Range, a String and Bytes entering an `Iter<Display>` are viewed at
// their own element, each element already the interface's value: a
// parameter, an annotated binding.
func TestIRViewEntersAnInterfaceIter_Runs(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	const src = `import std::io

fn show(xs: Iter<Display>) -> List<String>
    xs |> Iter.map(&Display.to_string(&1)) |> Iter.to_list()
end

fn main()
    io.inspect(show(1..3))
    xs: Iter<Display> = 1..=2
    io.inspect(Iter.count(xs))
    io.inspect(show("ab"))
    io.inspect(show(Bytes.from_list([])))
end
`
	irRunSource(t, src, "[\"1\", \"2\"]\n2\n[\"a\", \"b\"]\n[]\n")
}
