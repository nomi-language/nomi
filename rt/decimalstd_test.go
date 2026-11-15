package rt

import "testing"

// trapMsg runs f and returns the text of the rt fault it raised, or "" when it
// returned normally.
func trapMsg(t *testing.T, f func()) (msg string) {
	t.Helper()
	defer func() {
		if p := recover(); p != nil {
			fault, ok := p.(*Error)
			if !ok {
				panic(p)
			}
			msg = fault.Msg
		}
	}()
	f()
	return ""
}

// The std/decimal host faults name the std function they came from, so
// `Decimal.divide(1d, 0d, 2, HalfEven)` fails naming `Decimal.divide` rather
// than with the bare arithmetic error.
func TestDecimalStdFaultsNameTheirFunction(t *testing.T) {
	cases := []struct {
		name string
		f    func()
		want string
	}{
		{"divide by zero", func() { DecimalDivide(IntToDecimal(SmallInt(1)), IntToDecimal(SmallInt(0)), 2, RoundHalfEven) },
			"Decimal.divide: decimal: division by zero"},
		{"sqrt of a negative", func() { DecimalSqrtExact(mustParse(t, "-4"), 2) },
			"Decimal.sqrt_exact: negative number -4"},
	}
	for _, c := range cases {
		if got := trapMsg(t, c.f); got != c.want {
			t.Errorf("%s: trapped %q, want %q", c.name, got, c.want)
		}
	}
	// And the total paths do not trap, so an empty text above is a real miss.
	if got := trapMsg(t, func() { DecimalRound(mustParse(t, "1.55"), 1, RoundHalfEven) }); got != "" {
		t.Errorf("a HalfEven round trapped %q", got)
	}
}

// round_exact and sqrt_exact answer None where a digit would be lost, and
// the value at the scale asked for where none is.
func TestDecimalExactFormsAnswerNoneWhenInexact(t *testing.T) {
	for _, c := range []struct {
		name string
		got  Maybe[Decimal]
		want string // "" for None
	}{
		{"round 1.50 to 1", DecimalRoundExact(mustParse(t, "1.50"), 1), "1.5"},
		{"round 1.55 to 1", DecimalRoundExact(mustParse(t, "1.55"), 1), ""},
		{"round 1.5 to 3", DecimalRoundExact(mustParse(t, "1.5"), 3), "1.500"},
		{"sqrt 6.25 at 3", DecimalSqrtExact(mustParse(t, "6.25"), 3), "2.500"},
		{"sqrt 2 at 4", DecimalSqrtExact(mustParse(t, "2"), 4), ""},
		{"sqrt 0 at 2", DecimalSqrtExact(mustParse(t, "0"), 2), "0.00"},
	} {
		switch {
		case c.want == "" && c.got.Tag != TagNone:
			t.Errorf("%s = %s, want None", c.name, c.got.Some.Display())
		case c.want != "" && (c.got.Tag != TagSome || c.got.Some.Display() != c.want):
			t.Errorf("%s = %+v, want Some(%s)", c.name, c.got, c.want)
		}
	}
}

// DecimalCompare answers an Ordering whose tag is OrderingTag's for the
// variant it names.
func TestDecimalCompareAnswersOrderingTags(t *testing.T) {
	if got := DecimalCompare(IntToDecimal(SmallInt(1)), IntToDecimal(SmallInt(2))).Tag; got != OrderingTag("Less") {
		t.Errorf("DecimalCompare(1, 2) has tag %d, want Less (%d)", got, OrderingTag("Less"))
	}
}
