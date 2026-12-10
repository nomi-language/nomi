package analysis_test

import "testing"

// A decimal literal types as Decimal, and the blessed operators on two
// Decimals type-check cleanly.
func TestDecimalLiteralsAndOperatorsTypecheck(t *testing.T) {
	src := `fn f?() -> Bool
  sum = 1.50d + 1.5d
  prod = 1.50d * 1.5d
  quot = Decimal.divide_exact(10.00d, 4d)
  diff = 2.50d - 1d
  sum == 3.00d and prod == 2.250d and quot == Some(2.50d) and diff == 1.50d
end
`
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// Decimal has `/`: written as the operator or through `Divide.divide`, a
// division of two Decimals is a Decimal, and Decimal meets a `Divide` bound.
// An Int or Float on the other side is the operand mismatch `*` gives.
func TestDecimalDivisionTypechecks(t *testing.T) {
	src := `fn quotient(x: Decimal, y: NonZeroDecimal) -> Decimal
  x / y
end

fn half<T, D>(x: T, two: D) -> T where T: Divide<D, T>
  x / two
end

fn f() -> Decimal
  a = 1d / 3d
  b = Divide.divide(1d, 3d)
  c = Decimal.divide(1d, 3d)
  a + b + c + quotient(1d, 2d) + half(3d, NonZeroDecimal(2d))
end
`
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// Decimal division takes no Int operand. The Int is a parameter, since a
// literal beside a Decimal takes its type (spec §3 *Number literals by
// position*).
func TestDecimalMixedDivisionRejected(t *testing.T) {
	for _, tc := range []struct{ expr, want string }{
		{"1d / i", "`/` needs two values of one type, and these are Decimal and Int"},
		{"i / 3d", "`/` needs two values of one type, and these are Int and Decimal"},
	} {
		_, errs := checkSourceWithStdlib("fn f(i: Int) -> Decimal\n  " + tc.expr + "\nend\n")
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
	src := `struct Money
  amount: Decimal
end

impl Divide<Decimal, Money> for Money
  fn divide(lhs: Money, rhs: Decimal) -> Money
    Money{amount: if rhs == 0d then 0d else lhs.amount / rhs}
  end
end

fn f() -> Money
  Money{amount: 10d} / 4d
end
`
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// Comparisons and equality between two Decimals type-check (Bool result),
// including the scale-insensitive equality 1.50d == 1.5d.
func TestDecimalComparisonsTypecheck(t *testing.T) {
	src := `fn f?() -> Bool
  a = 1.50d < 2d
  b = 1.50d == 1.5d
  c = 1.50d >= 1.5d
  a and b and c
end
`
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// Mixed Int/Decimal arithmetic is rejected (no implicit conversion).
func TestDecimalMixedArithmeticRejected(t *testing.T) {
	src := `fn f(i: Int) -> Decimal
  i + 1.50d
end
`
	_, errs := checkSourceWithStdlib(src)
	expectStdlibError(t, errs, "mismatch")
}

// Mixed Float/Decimal equality is rejected.
func TestDecimalMixedEqualityRejected(t *testing.T) {
	src := `fn f?(x: Float) -> Bool
  x == 1d
end
`
	_, errs := checkSourceWithStdlib(src)
	expectStdlibError(t, errs, "mismatch")
}

// Mixed Int/Decimal comparison is rejected.
func TestDecimalMixedComparisonRejected(t *testing.T) {
	src := `fn f?(i: Int) -> Bool
  i < 2.50d
end
`
	_, errs := checkSourceWithStdlib(src)
	expectStdlibError(t, errs, "mismatch")
}

// `Remainder.remainder` reaches Decimal's, Float's and Duration's impls,
// and Decimal and Float meet a `Remainder` bound.
func TestRemainderOnTheStdNumbersTypechecks(t *testing.T) {
	src := `import std::duration.Duration

fn rem<T, D>(a: T, b: D) -> T where T: Remainder<D, T>
  T.remainder(a, b)
end

fn f?() -> Bool
  d = Decimal.remainder(5.0d, 2d)
  x = Float.remainder(7.5, 2.0)
  quarter = Remainder.remainder(Duration.minutes(40), Duration.minutes(15))
  d == 1.0d and x == 1.5 and rem(10.5d, NonZeroDecimal(3d)) == 1.5d and rem(1.5, 1.0) == 0.5 and quarter == Duration.minutes(10)
end
`
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// A type with no `Remainder` impl is refused at the call of
// `Remainder.remainder`.
func TestRemainderWithoutAnImplRejected(t *testing.T) {
	src := `type Score Int end

fn f(a: Score, b: Score) -> Score
  Remainder.remainder(a, b)
end
`
	errs := buildWithStdlibForDerive(src).TypeErrors
	want := "no matching Remainder impl for Score and Score"
	e, ok := deriveDiag(errs, want)
	if !ok {
		t.Fatalf("expected %q, got %v", want, errs)
	}
	if e.Line != 4 || e.Col != 3 {
		t.Fatalf("error at %d:%d, want 4:3", e.Line, e.Col)
	}
}

// `Int.remainder` takes an Int and a NonZeroInt.
func TestIntModuloAccepted(t *testing.T) {
	src := `fn f(a: Int, b: NonZeroInt) -> Int
  Int.remainder(a, b)
end
`
	if _, errs := checkSourceWithStdlib(src); len(errs) != 0 {
		t.Fatalf("Int.remainder(Int, NonZeroInt) rejected: %v", errs)
	}
}
