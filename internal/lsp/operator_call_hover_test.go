package lsp

import "testing"

// A literal operand of an operator function's call says which parameter it
// fills, as a literal argument of any call does, and a number literal
// anywhere else names its type, which its spelling alone does not: `2` is
// an Int here and a Float beside a Float.
func TestHover_NumberLiteralsNameWhatTheyAre(t *testing.T) {
	for _, tc := range []struct{ src, want string }{
		{"fn f(tick: Int) -> Int\n    Int.remainder(tick, ▮400)\nend\n", "```nomi\nrhs: NonZeroInt\n```"},
		{"fn f(tick: Int) -> Int\n    Int.add(▮1, tick)\nend\n", "```nomi\nlhs: Int\n```"},
		{"fn f(tick: Int) -> Int\n    Int.max(tick, ▮400)\nend\n", "```nomi\nb: Int\n```"},
		{"fn f(tick: Int) -> Int\n    tick - ▮200\nend\n", "```nomi\n200: Int\n```"},
		{"fn f(width: Float) -> Float\n    width * ▮2\nend\n", "```nomi\n2: Float\n```"},
		{"fn f() -> Float\n    x = ▮2.5\n    x\nend\n", "```nomi\n2.5: Float\n```"},
		{"fn f() -> Decimal\n    ▮2.5\nend\n", "```nomi\n2.5: Decimal\n```"},
	} {
		if got := hoverText(t, "numlit", tc.src); got != tc.want {
			t.Errorf("hover in %q:\n%s\nwant:\n%s", tc.src, got, tc.want)
		}
	}
}
