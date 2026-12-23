package vmhost

import (
	"strings"
	"testing"
)

// An `Iter.loop` with no `break` runs until something stops it. Under the run
// harness's step budget (runBounded), a `main` or a test case that spins
// forever is classed as too long, with the exact output it printed, and is
// not a crash. A `main`'s output comes before the verdict; a test case's
// output is reported under its case, after the verdict line.
func TestEndlessLoopUsesTheStepBudget(t *testing.T) {
	for _, c := range []struct{ name, src, transcript, output string }{
		{"main", `import std::io

fn main()
    io.print("start")
    _ = Iter.loop(0, fn n ->
        if n < 3 then io.print(n)
        n + 1
    end)
end
`, "start\n0\n1\n2\n\n--- too long: ", ""},
		{"a test case", `import std::io

test "spins"
    assert 1 == 1
    io.print("case")
    Iter.loop(fn ->
        _ = 1
    end)
end
`, "\n--- spins: too long: ", "\ncase\n"},
	} {
		t.Run(c.name, func(t *testing.T) {
			o := runInput(t.TempDir(), c.src)
			if o.class != runTooLong || !strings.HasPrefix(o.transcript, c.transcript) ||
				!strings.HasSuffix(o.transcript, c.output) {
				t.Fatalf("class %s, skip %q, crash %q, transcript %q; want too long, starting %q and ending %q",
					o.class, o.skip, o.crash, o.transcript, c.transcript, c.output)
			}
		})
	}
}
