package analysis_test

import (
	"fmt"
	"strings"
	"testing"
)

// A type argument that names no type is the usual unknown-type error at
// the name, on a stdlib generic and on a user one; before, it was dropped
// and `ident<Nope>(1)` ran as `ident(1)`. A type declared in the body is a
// type there.
func TestTurbofishChecker_UnknownTypeArgument_Rejected(t *testing.T) {
	errs := checkWithStdlib(`
fn ident<T>(x: T) -> T
  x
end

fn main()
  _ = Map.size(Map.put<String, Nope>({}, "a", 1))
  _ = ident<Nope>(1)
  type Meters Int end
  _ = ident<Meters>(Meters(2))
end
`)
	var got []string
	for _, e := range errs {
		got = append(got, fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message))
	}
	want := []string{
		`7:32 unknown type "Nope"`,
		`8:13 unknown type "Nope"`,
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("errors:\n%s\nwant:\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// Turbofish pins a return-only type param: `empty<Int>(…)` produces a
// `List<Int>`, so assigning it to a `List<String>`-annotated binding
// conflicts. (Distinguishing test: without turbofish the RHS is `List<?>`
// and would unify `? = String` with no error.)
func TestTurbofishChecker_PinsReturnParam_ConflictRejected(t *testing.T) {
	src := returnOnlyDecl + `fn main() -> Unit
  xs: List<String> = empty<Int>(4)
end`
	expectErrorContaining(t, checkWithStdlib(src), "type mismatch")
}

// Turbofish consistent with the binding annotation is clean (guard).
func TestTurbofishChecker_ConsistentUsage_Clean(t *testing.T) {
	src := returnOnlyDecl + `fn main() -> Unit
  xs: List<Int> = empty<Int>(4)
end`
	expectClean(t, checkWithStdlib(src))
}

// Too many type args for the callee's declared params is rejected.
func TestTurbofishChecker_ArityMismatch_Rejected(t *testing.T) {
	src := returnOnlyDecl + `fn main() -> Unit
  xs = empty<Int, String>(4)
  r = List.concat(xs, [5])
end`
	expectErrorContaining(t, checkWithStdlib(src), "type argument")
}
