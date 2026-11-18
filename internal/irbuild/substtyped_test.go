package irbuild

import "testing"

// verifyTypedInstances runs src as verifyLambdaProgram does and fails when
// an instance of entry is entered with a type parameter that has no
// checker type beside its kind (substFrame, substCensus). Under test
// pushSubst holds each checker type to its kind (verifySubst), so a type
// that disagrees fails the run.
func verifyTypedInstances(t *testing.T, entry substEntry, src, want string) {
	t.Helper()
	census := openSubstCensus()
	verifyLambdaProgram(t, src, want)
	if n := census()[entry]; n != 0 {
		t.Errorf("%d type parameters of %s instances are entered with no checker type", n, entry)
	}
}

// A std instance the builder asks for at an operand's kind reads its
// checker types off the operand: a container's Display for a hole and for
// `io.print`, a std interface default's `self` (`Int.max`), and a
// container's equality.
func TestSubstTyped_StdInstancesAtAnOperand(t *testing.T) {
	verifyTypedInstances(t, substStd, `import std::io

fn main()
    xs = [1, 2, 3]
    io.print("${xs}")
    io.print(Int.max(3, 4))
    r: Result<Int, String> = Ok(1)
    io.print("${r}")
    io.print([Some(1), None])
    io.print([Some(2)] == [Some(2)])
end
`, "[1, 2, 3]\n4\nOk(1)\n[Some(1), None]\nTrue\n")
}
