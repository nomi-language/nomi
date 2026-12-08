package format

import "testing"

// A parenthesized `_` under a postfix `!!` or `??` keeps its parentheses:
// `(_)!!` parses, and `_!!` does not.
func TestFormat_UnderscoreKeepsItsParenthesesUnderAMark(t *testing.T) {
	for name, src := range map[string]string{
		"unwrap":         "fn main()\n    f((_)!!)\nend\n",
		"unwrap, called": "fn main()\n    f((_)!!(0))\nend\n",
		"try":            "fn main()\n    f((_)??)\nend\n",
	} {
		t.Run(name, func(t *testing.T) {
			got, err := Format(src)
			if err != nil {
				t.Fatal(err)
			}
			if got != src {
				t.Fatalf("got:\n%s\nwant:\n%s", got, src)
			}
		})
	}
	got, err := Format("fn main()\n    f(((_))!!)\nend\n")
	if err != nil {
		t.Fatal(err)
	}
	if want := "fn main()\n    f((_)!!)\nend\n"; got != want {
		t.Errorf("doubled parentheses: got:\n%s\nwant:\n%s", got, want)
	}
}

// A postfix mark follows a string of several lines on the string's last
// line, so the parentheses the formatter drops around the string leave a
// mark the parser reads.
func TestFormat_AMarkFollowsAStringOfSeveralLines(t *testing.T) {
	for _, mark := range []string{"!!", "??"} {
		src := "fn main()\n    x = (\n        \"\"\"\n        a\n        \"\"\"\n    )" + mark + "\n\n    dbg x\nend\n"
		want := "fn main()\n    x = \"\"\"\n        a\n        \"\"\"" + mark + "\n\n    dbg x\nend\n"
		t.Run(mark, func(t *testing.T) {
			formatsKeepingMeaning(t, src, want)
		})
	}
}
