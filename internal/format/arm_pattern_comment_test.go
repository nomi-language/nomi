package format

import "testing"

// A comment before an arm's pattern, written inside parentheses that only
// group an alternative or a literal, takes the line above the arm. The
// arm's alignment mark was written before the comment, so the comment was
// aligned as one ending the arm's line and the arm lost its place in the
// arms' alignment; the next format, reading it as the arm's leading
// comment, wrote it at the arm's indent.
func TestFormat_CommentBeforeAnArmsPatternKeepsTheArmAligned(t *testing.T) {
	cases := []struct{ name, src, want string }{
		{
			"an alternative",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        (\n" +
				"        // c\n" +
				"        None) or Some(0) -> 0 // t\n" +
				"        _ -> 1\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        // c\n" +
				"        None or Some(0) -> 0 // t\n" +
				"        _               -> 1\n" +
				"    end\n" +
				"end\n",
		},
		{
			"an alternative, no comment after the arm",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        (\n" +
				"        // c\n" +
				"        None) or Some(0) -> 0\n" +
				"        _ -> 1\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        // c\n" +
				"        None or Some(0) -> 0\n" +
				"        _               -> 1\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a literal after another arm",
			"fn f(n: Int) -> String\n" +
				"    case n\n" +
				"        0 -> \"zero\"\n" +
				"        (\n" +
				"        // c\n" +
				"        1) or 2 -> \"one\" // t\n" +
				"        _ -> \"other\"\n" +
				"    end\n" +
				"end\n",
			"fn f(n: Int) -> String\n" +
				"    case n\n" +
				"        0 -> \"zero\"\n" +
				"        // c\n" +
				"        1 or 2 -> \"one\" // t\n" +
				"        _      -> \"other\"\n" +
				"    end\n" +
				"end\n",
		},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			formatsKeepingMeaning(t, c.src, c.want)
		})
	}
}
