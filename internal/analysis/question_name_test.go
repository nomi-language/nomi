package analysis_test

import "testing"

// A `?` after a function's name propagates the function value, so
// `(size)?(xs)` is the ordinary `?` error about a function type.
func TestCheckTryOpAfterAFunctionName(t *testing.T) {
	src := `fn size(xs: List<Int>) -> Int
  Iter.count(xs)
end
fn demo() -> Int
  (size)?([1])
end`
	_, errs := checkSourceWithStdlib(src)
	expectErrorT(t, errs, "`?` requires a Result or Option, got (List<Int>) -> Int")
}

// `(handler)?(x)` propagates an Option of a function and calls its payload.
func TestCheckTryOpThenCall(t *testing.T) {
	src := `fn apply(handler: Option<(Int) -> Int>, x: Int) -> Option<Int>
  Some((handler)?(x))
end`
	_, errs := checkSourceWithStdlib(src)
	expectNoErrorsT(t, errs)
}

// `try` is an ordinary name.
func TestCheckTryIsAName(t *testing.T) {
	src := `fn try(x: Int) -> Int
  x * 2
end
fn demo() -> Int
  try = try(3)
  try + 1
end`
	_, errs := checkSourceWithStdlib(src)
	expectNoErrorsT(t, errs)
}
