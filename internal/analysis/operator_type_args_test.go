package analysis_test

import (
	"testing"
)

// TestCallTypeArgs_AnOperatorCallsImplementorIsItsLeftOperand: the type
// argument of an operator interface's function called through the
// interface names its implementor, which the left operand must be, as an
// argument in a `self` position must be the implementor any interface
// function's type argument names. It is one error at the operand, written,
// piped or open in a partial, and an open left operand takes the
// implementor. The operands do not choose the impl as though the type
// argument were not there: a literal operand is a value of the implementor,
// so `Add.add<Float>(1, 2)` adds two Floats.
func TestCallTypeArgs_AnOperatorCallsImplementorIsItsLeftOperand(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"written", "i = 1\n    Add.add<Float>(i, 2.0)", "argument 1: expected Float, got Int"},
		{"piped", "1 |> Add.add<Float>(2)", "argument 1: expected Float, got Int"},
		{"partial", "i = 2\n    f = fn x: Float -> Add.add<Float>(x, i)\n    f(1.0)", "argument 2: expected Float, got Int"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := "fn run() -> Float\n    " + tc.body + "\nend\n"
			_, _, errs := checkSourceAsWrittenWithStdlib(src)
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("got %v, want the one error %q", errs, tc.want)
			}
		})
	}
	src := `fn run() -> Float
    f = fn x: Float -> Add.add<Float>(x, 2.0)
    g = fn x: Float -> Add.add<Float>(x, 2)
    Add.add<Float>(1.5, 2.5) + (1.5 |> Add.add<Float>(2.5)) + f(1.0) + g(1.0) + Add.add<Float>(1, 2)
end
`
	if _, _, errs := checkSourceAsWrittenWithStdlib(src); len(errs) > 0 {
		t.Fatalf("the checker rejects calls whose left operand is the implementor: %v", errs)
	}
}
