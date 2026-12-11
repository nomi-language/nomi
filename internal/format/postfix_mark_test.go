package format

import "testing"

// A parenthesized `_` under a postfix `!` or `?` is written with the
// keyword and no parentheses: `(_)!` is `must _`, which parses, where `_!`
// does not.
func TestFormat_AnUnderscoreUnderAMarkTakesTheKeyword(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"fn main()\n    f((_)!)\nend\n", "fn main()\n    f(must _)\nend\n"},
		{"fn main()\n    f((_)!(0))\nend\n", "fn main()\n    f((must _)(0))\nend\n"},
		{"fn main()\n    f((_)?)\nend\n", "fn main()\n    f(try _)\nend\n"},
		{"fn main()\n    f(((_))!)\nend\n", "fn main()\n    f(must _)\nend\n"},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}

// A postfix mark after a string of several lines becomes the keyword
// before it, and the parentheses the formatter drops around the string go.
func TestFormat_AMarkAfterAStringOfSeveralLinesIsAKeyword(t *testing.T) {
	for mark, word := range map[string]string{"!": "must", "?": "try"} {
		src := "fn main()\n    x = (\n        \"\"\"\n        a\n        \"\"\"\n    )" + mark + "\n\n    dbg x\nend\n"
		want := "fn main()\n    x = " + word + " \"\"\"\n        a\n        \"\"\"\n\n    dbg x\nend\n"
		t.Run(mark, func(t *testing.T) {
			formatsKeepingMeaning(t, src, want)
		})
	}
}
