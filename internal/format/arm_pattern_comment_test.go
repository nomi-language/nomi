package format

import "testing"

// A comment written inside parentheses that only group the first
// alternative or a literal of an arm's pattern takes the line above the
// arm, at the arm's indent, and the arm keeps its place in the arms'
// alignment (hoistPatternComments). A second format reads it as the arm's
// leading comment and writes the same.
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

// A comment that takes the line above an item (CommentBefore) leaves the
// item's alignment start mark with the item's line. Written before the
// comment, the mark put the comment in the item: it was aligned as a
// comment ending a line of code, and the item, its marks on two lines, lost
// its place among its neighbors.
func TestRender_CommentBeforeAnItemLeavesItsAlignmentMark(t *testing.T) {
	arms := newAlignBlock(alignArms)
	first, second := arms.item(), arms.item()
	doc := Concat(
		first.wrap(Concat(
			CommentBefore("// c"), Text("None or Some(0)"), first.col(0), Text(" -> 0"),
			Hidden(Concat(Text(" "), Text("// t"))),
		)),
		HardLine(),
		second.wrap(Concat(Text("_"), second.col(0), Text(" -> 1"))),
	)
	want := "// c\nNone or Some(0) -> 0 // t\n_               -> 1"
	if got := Render(doc, defaultWidth); got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
}
