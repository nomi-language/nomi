package vmhost_test

import "testing"

// An Iter.loop callback's parameter may be annotated with a type wider than
// the state, as any function's parameter may be wider than its argument:
// each iteration's state enters the parameter as an argument enters its
// parameter (convertTo), named or taken apart by a pattern.
func TestIterLoop_AParameterWiderThanTheStateRuns(t *testing.T) {
	out := runOutput(t, `import std::io

fn main()
    xs: List<Int> = Iter.loop([1], fn s: List<Display> ->
        io.print("state ${s}")
        if List.length(s) > 2 then break [7]
        [1, 2, 3]
    end)
    io.inspect(xs)
    n: (Int, Int) = Iter.loop((1, 2), fn (a, b): (Display, Int) ->
        io.print("${a} ${b}")
        if b > 3 then break (0, b)
        (1, b + 1)
    end)
    io.inspect(n)
end
`)
	want := "state [1]\nstate [1, 2, 3]\n[7]\n1 2\n1 3\n1 4\n(0, 4)\n"
	if out != want {
		t.Fatalf("output:\n%s\nwant:\n%s", out, want)
	}
}
