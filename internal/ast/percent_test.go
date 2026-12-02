package ast

import "testing"

// A percent literal's value is the number before its `%` divided by 100,
// with two more places, and its Float the one nearest that value.
func TestPercentLitValue(t *testing.T) {
	cases := []struct {
		lexeme, decimal string
		float           float64
	}{
		{"250%", "2.50", 2.5},
		{"12.5%", "0.125", 0.125},
		{"5%", "0.05", 0.05},
		{"10%", "0.10", 0.1},
		{"1_000%", "10.00", 10},
		{"0%", "0.00", 0},
		{"0.5%", "0.005", 0.005},
		{"100%", "1.00", 1},
		{"-50%", "-0.50", -0.5},
		{"33.333%", "0.33333", 0.33333},
		{"0012%", "0.12", 0.12},
	}
	for _, c := range cases {
		lit := &PercentLit{Lexeme: c.lexeme}
		if got := lit.Decimal(); got != c.decimal {
			t.Errorf("%s: Decimal() = %q, want %q", c.lexeme, got, c.decimal)
		}
		if got := lit.Float(); got != c.float {
			t.Errorf("%s: Float() = %v, want %v", c.lexeme, got, c.float)
		}
	}
}
