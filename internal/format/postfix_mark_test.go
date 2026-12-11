package format

import "testing"

// A parenthesized `_` under `must` or `try` is written with no
// parentheses: `must (_)` is `must _`.
func TestFormat_AnUnderscoreUnderAKeywordLosesItsParentheses(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"fn main()\n    f(must (_))\nend\n", "fn main()\n    f(must _)\nend\n"},
		{"fn main()\n    f((must (_))(0))\nend\n", "fn main()\n    f((must _)(0))\nend\n"},
		{"fn main()\n    f(try (_))\nend\n", "fn main()\n    f(try _)\nend\n"},
		{"fn main()\n    f(must ((_)))\nend\n", "fn main()\n    f(must _)\nend\n"},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}

// A keyword before a parenthesized string of several lines is written
// before the string, and the parentheses go.
func TestFormat_AKeywordBeforeAStringOfSeveralLines(t *testing.T) {
	for _, word := range []string{"must", "try"} {
		src := "fn main()\n    x = " + word + " (\n        \"\"\"\n        a\n        \"\"\"\n    )\n\n    dbg x\nend\n"
		want := "fn main()\n    x = " + word + " \"\"\"\n        a\n        \"\"\"\n\n    dbg x\nend\n"
		t.Run(word, func(t *testing.T) {
			formatsKeepingMeaning(t, src, want)
		})
	}
}
