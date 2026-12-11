package vmhost_test

import "testing"

// A `?` right after a name propagates that name's value: `(handler)?(x)`
// propagates an Option of a function and calls its payload.
func TestQuestion_AfterANameThenCallRuns(t *testing.T) {
	got := runSourceOutput(t, `import std::io

fn apply(handler: Option<(Int) -> Int>, x: Int) -> Option<Int>
    Some((try handler)(x))
end

fn main()
    io.print(apply(Some(fn n -> n + 1), 4))
    io.print(apply(None, 4))
end
`)
	want := "Some(5)\nNone\n"
	if got != want {
		t.Fatalf("got %q, want %q", got, want)
	}
}
