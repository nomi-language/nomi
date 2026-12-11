package analysis_test

import "testing"

// A `try` on a function's name propagates the function value, so
// `(try size)(xs)` is the ordinary `try` error about a function type.
func TestCheckTryOpAfterAFunctionName(t *testing.T) {
	src := `fn size(xs: List<Int>) -> Int
  Iter.count(xs)
end
fn demo() -> Int
  (try size)([1])
end`
	_, errs := checkSourceWithStdlib(src)
	expectErrorT(t, errs, "`try` requires a Result or Option, got (List<Int>) -> Int")
}

// `(try handler)(x)` propagates an Option of a function and calls its payload.
func TestCheckTryOpThenCall(t *testing.T) {
	src := `fn apply(handler: Option<(Int) -> Int>, x: Int) -> Option<Int>
  Some((try handler)(x))
end`
	_, errs := checkSourceWithStdlib(src)
	expectNoErrorsT(t, errs)
}
