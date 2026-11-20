package vmhost_test

import "testing"

// `Codepoint.try_from` runs: Codepoint is an opaque type over the subtype
// Int64, so its try_from takes an Int and checks Int64's rule, answering
// `Some` for a value in range and `None` for one past it.
func TestRun_CodepointTryFromRuns(t *testing.T) {
	out, err := runVM(t, `import std::io

fn main()
    a = Codepoint.try_from(65)!
    io.print(a == 'A')
    io.print(Codepoint.to_int(a))
    io.print(Codepoint.try_from(Int.pow(2, 64)) == None)
end
`)
	if err != nil {
		t.Fatalf("the program does not run: %v\n%s", err, out)
	}
	if want := "True\n65\nTrue\n"; out != want {
		t.Fatalf("output %q, want %q", out, want)
	}
}
