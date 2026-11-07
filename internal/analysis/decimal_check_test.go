package analysis_test

import (
	"strings"
	"testing"
)

// A decimal literal types as Decimal, and the blessed operators on two
// Decimals type-check cleanly.
func TestDecimalLiteralsAndOperatorsTypecheck(t *testing.T) {
	src := `fn f() -> Bool {
  sum = 1.50d + 1.5d
  prod = 1.50d * 1.5d
  quot = Decimal.divide_exact(10.00d, 4d)
  diff = 2.50d - 1d
  sum == 3.00d and prod == 2.250d and quot == Some(2.50d) and diff == 1.50d
}
`
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// Decimal has `/`: written as the operator or through `Divide.divide`, a
// division of two Decimals is a Decimal, and Decimal meets a `Divide` bound.
// An Int or Float on the other side is the operand mismatch `*` gives.
func TestDecimalDivisionTypechecks(t *testing.T) {
	src := `fn quotient(x: Decimal, y: Decimal) -> Decimal {
  x / y
}

fn half<T>(x: T, two: T) -> T where T: Divide<T, T> {
  x / two
}

fn f() -> Decimal {
  a = 1d / 3d
  b = Divide.divide(1d, 3d)
  c = Decimal.divide(1d, 3d)
  a + b + c + quotient(1d, 2d) + half(3d, 2d)
}
`
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

func TestDecimalMixedDivisionRejected(t *testing.T) {
	for _, tc := range []struct{ expr, want string }{
		{"1d / 3", "binary / type mismatch: Decimal vs Int"},
		{"1 / 3d", "binary / type mismatch: Int vs Decimal"},
	} {
		_, errs := checkSourceWithStdlib("fn f() -> Decimal {\n  " + tc.expr + "\n}\n")
		found := false
		for _, e := range errs {
			if e.Message == tc.want {
				found = true
			}
		}
		if !found {
			t.Errorf("%s: want %q, got %v", tc.expr, tc.want, errs)
		}
	}
}

// A Decimal on the right of a type with its own `Divide<Decimal, _>` impl is
// that impl's to answer, not the Decimal division error.
func TestDecimalDivisorOfAUserTypeUsesItsImpl(t *testing.T) {
	src := `struct Money {
  amount: Decimal
}

impl Divide<Decimal, Money> for Money {
  fn divide(lhs: Money, rhs: Decimal) -> Money {
    Money{amount: lhs.amount / rhs}
  }
}

fn f() -> Money {
  Money{amount: 10d} / 4d
}
`
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// Comparisons and equality between two Decimals type-check (Bool result),
// including the scale-insensitive equality 1.50d == 1.5d.
func TestDecimalComparisonsTypecheck(t *testing.T) {
	src := `fn f() -> Bool {
  a = 1.50d < 2d
  b = 1.50d == 1.5d
  c = 1.50d >= 1.5d
  a and b and c
}
`
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// Mixed Int/Decimal arithmetic is rejected (no implicit conversion).
func TestDecimalMixedArithmeticRejected(t *testing.T) {
	src := `fn f() -> Decimal {
  1 + 1.50d
}
`
	_, errs := checkSourceWithStdlib(src)
	expectStdlibError(t, errs, "mismatch")
}

// Mixed Float/Decimal equality is rejected.
func TestDecimalMixedEqualityRejected(t *testing.T) {
	src := `fn f() -> Bool {
  1.0 == 1d
}
`
	_, errs := checkSourceWithStdlib(src)
	expectStdlibError(t, errs, "mismatch")
}

// Mixed Int/Decimal comparison is rejected.
func TestDecimalMixedComparisonRejected(t *testing.T) {
	src := `fn f() -> Bool {
  1 < 2.50d
}
`
	_, errs := checkSourceWithStdlib(src)
	expectStdlibError(t, errs, "mismatch")
}

// Modulo is not defined on Decimal — a Decimal % Decimal is a compile error.
func TestDecimalModuloRejected(t *testing.T) {
	src := `fn f() -> Decimal {
  5.0d % 2d
}
`
	_, errs := checkSourceWithStdlib(src)
	found := false
	for _, e := range errs {
		if strings.Contains(e.Message, "modulo") {
			found = true
			break
		}
	}
	if !found {
		msgs := make([]string, len(errs))
		for i, e := range errs {
			msgs[i] = e.Error()
		}
		t.Fatalf("expected a 'modulo is not defined on Decimal' error, got %d errors:\n  %s",
			len(errs), strings.Join(msgs, "\n  "))
	}
}

// Float has no `%` (spec §8 *Integer division and remainder*), so a Float %
// Float is a compile error, at the operator, rather than a program that
// traps on every run.
func TestFloatModuloRejected(t *testing.T) {
	src := `fn f(a: Float, b: Float) -> Float {
  a % b
}
`
	_, errs := checkSourceWithStdlib(src)
	want := "modulo is not defined on Float; `%` takes two Int operands"
	for _, e := range errs {
		if e.Message == want {
			if e.Line != 2 || e.Col != 5 {
				t.Fatalf("error at %d:%d, want 2:5", e.Line, e.Col)
			}
			return
		}
	}
	msgs := make([]string, len(errs))
	for i, e := range errs {
		msgs[i] = e.Error()
	}
	t.Fatalf("expected %q, got %d errors:\n  %s", want, len(errs), strings.Join(msgs, "\n  "))
}

// Int % Int stays accepted.
func TestIntModuloAccepted(t *testing.T) {
	src := `fn f(a: Int, b: Int) -> Int {
  a % b
}
`
	if _, errs := checkSourceWithStdlib(src); len(errs) != 0 {
		t.Fatalf("Int %% Int rejected: %v", errs)
	}
}
