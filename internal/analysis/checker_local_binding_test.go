package analysis_test

import (
	"testing"
)

// returnOnlyDecl declares a generic function whose type parameter appears
// only in its result, so nothing in a call's arguments solves it.
const returnOnlyDecl = `fn empty<T>(_capacity: Int) -> List<T>
  []
end
`

// A binding whose RHS type still has an unsolved type param (return-only,
// nothing on the line pins it) is rejected — it isn't locally determined.
func TestLocallyDetermined_UnannotatedReturnOnlyParam_Rejected(t *testing.T) {
	src := returnOnlyDecl + `fn main() -> Unit
  xs = empty(4)
end`
	expectErrorContaining(t, checkWithStdlib(src), "not locally determined")
}

// An empty-list binding with no annotation is undetermined → rejected.
func TestLocallyDetermined_EmptyList_Rejected(t *testing.T) {
	src := `fn main() -> Unit
  xs = []
end`
	expectErrorContaining(t, checkWithStdlib(src), "not locally determined")
}

// A forward use does not rescue a binding: even though `List.concat` later
// pins the element type, the binding line itself isn't locally determined.
func TestLocallyDetermined_ForwardUseDoesNotRescue(t *testing.T) {
	src := returnOnlyDecl + `fn main() -> Unit
  xs = empty(4)
  r = List.concat(xs, [5])
end`
	expectErrorContaining(t, checkWithStdlib(src), "not locally determined")
}

// A turbofish on the RHS satisfies the rule (pins the type on the line).
func TestLocallyDetermined_TurbofishSatisfies_Clean(t *testing.T) {
	src := returnOnlyDecl + `fn main() -> Unit
  xs = empty<Int>(4)
  r = List.concat(xs, [5])
end`
	expectClean(t, checkWithStdlib(src))
}

// An LHS annotation satisfies the rule.
func TestLocallyDetermined_AnnotationSatisfies_Clean(t *testing.T) {
	src := returnOnlyDecl + `fn main() -> Unit
  xs: List<Int> = empty(4)
  r = List.concat(xs, [5])
end`
	expectClean(t, checkWithStdlib(src))
}

// Self-determining RHSs need no annotation: literals, pinned generics.
func TestLocallyDetermined_ConcreteRHS_Clean(t *testing.T) {
	src := `fn main() -> Unit
  x = 5
  xs = [1, 2, 3]
  s = "hi"
end`
	expectClean(t, checkWithStdlib(src))
}

// once bindings obey the rule too.
func TestLocallyDetermined_OnceUndetermined_Rejected(t *testing.T) {
	src := returnOnlyDecl + `once shared = empty(1)
fn main() -> Unit end`
	expectErrorContaining(t, checkWithStdlib(src), "not locally determined")
}
