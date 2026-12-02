package analysis_test

import "testing"

// An operator interface's function called on a type parameter's values is
// checked against the parameter's bound, as the operator is: the bound's
// right-hand type is what argument 2 must be, and with no bound the call is
// refused at its name.
func TestOperatorCallOnATypeParameter_ReadsItsBound(t *testing.T) {
	_, errs := checkSourceWithStdlib("fn sum<T>(a: T, b: T) -> T where T: Add<T, T>\n  Add.add(a, b)\nend\n")
	if len(errs) != 0 {
		t.Fatalf("the front end rejects a call its bound allows: %v", errs)
	}
	_, errs = checkSourceWithStdlib("fn sum<T>(a: T, b: Int) -> T where T: Add<T, T>\n  Add.add(a, b)\nend\n")
	expectStdlibError(t, errs, "argument 2: expected T, got Int")
	_, errs = checkSourceWithStdlib("fn sum<T>(a: T, b: T) -> T\n  Add.add(a, b)\nend\n")
	expectStdlibError(t, errs, "type parameter T cannot use `Add.add` without an Add bound")
}
