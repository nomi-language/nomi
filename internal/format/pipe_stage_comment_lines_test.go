package format

import (
	"strings"
	"testing"
)

// A comment written on a line of its own above a `|>` stage reads back as
// that stage's comment whatever the line above it ends in and however many
// such lines there are, so the formatter's output parses when it puts one
// there: a comment hoisted out of a piped `subtests` pattern, and a comment
// that could not end a line already ending in one.
func TestFormat_CommentLinesAboveAPipeStageParse(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{
			"a hoisted comment under a rows line ending in a comment",
			"test \"t\"\n" +
				"    rows // c1\n" +
				"    |> subtests ((a // c2\n" +
				"    ), b)\n" +
				"        assert a < b\n" +
				"    end\n" +
				"end\n",
			"test \"t\"\n" +
				"    rows // c1\n" +
				"    // c2\n" +
				"    |> subtests (a, b)\n" +
				"        assert a < b\n" +
				"    end\n" +
				"end\n",
		},
		{
			"two hoisted comments",
			"test \"t\"\n" +
				"    rows\n" +
				"    |> subtests ((a // c2\n" +
				"    ), (b // c3\n" +
				"    ))\n" +
				"        assert a < b\n" +
				"    end\n" +
				"end\n",
			"test \"t\"\n" +
				"    rows\n" +
				"    // c2\n" +
				"    // c3\n" +
				"    |> subtests (a, b)\n" +
				"        assert a < b\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a hoisted comment under the stage's own",
			"test \"t\"\n" +
				"    rows // c0\n" +
				"    // c1\n" +
				"    |> subtests ((a // c2\n" +
				"    ), b), \"n\"\n" +
				"        assert a < b\n" +
				"    end\n" +
				"end\n",
			"test \"t\"\n" +
				"    rows // c0\n" +
				"    // c1\n" +
				"    // c2\n" +
				"    |> subtests (a, b), \"n\"\n" +
				"        assert a < b\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a comment that cannot end the head's line",
			"fn f(xs: List<Int>) -> List<Int>\n" +
				"    [.. // d\n" +
				"    xs] // c1\n" +
				"    |> Iter.to_list()\n" +
				"end\n",
			"fn f(xs: List<Int>) -> List<Int>\n" +
				"    [..xs] // c1\n" +
				"    // d\n" +
				"    |> Iter.to_list()\n" +
				"end\n",
		},
		{
			"comment lines above each stage",
			"fn f(xs: List<Int>) -> List<Int>\n" +
				"    ys = xs // c1\n" +
				"        // c2\n" +
				"        // c3\n" +
				"        |> Iter.map(fn x -> x + 1) // c4\n" +
				"        // c5\n" +
				"        // c6\n" +
				"        |> Iter.to_list()\n" +
				"    ys\n" +
				"end\n",
			"fn f(xs: List<Int>) -> List<Int>\n" +
				"    ys =\n" +
				"        xs // c1\n" +
				"        // c2\n" +
				"        // c3\n" +
				"        |> Iter.map(fn x -> x + 1) // c4\n" +
				"        // c5\n" +
				"        // c6\n" +
				"        |> Iter.to_list()\n" +
				"\n" +
				"    ys\n" +
				"end\n",
		},
		{
			"comment lines above a keyword stage",
			"fn f(xs: Option<Int>) -> Option<Int>\n" +
				"    xs // c1\n" +
				"    // c2\n" +
				"    |> Option.map(fn x -> x)? // c3\n" +
				"    // c4\n" +
				"    // c5\n" +
				"    |> case\n" +
				"        1 -> Some(1)\n" +
				"        _ -> None\n" +
				"    end\n" +
				"end\n",
			"fn f(xs: Option<Int>) -> Option<Int>\n" +
				"    xs // c1\n" +
				"    // c2\n" +
				"    |> try Option.map(fn x -> x) // c3\n" +
				"    // c4\n" +
				"    // c5\n" +
				"    |> case\n" +
				"        1 -> Some(1)\n" +
				"        _ -> None\n" +
				"    end\n" +
				"end\n",
		},
		{
			"comment lines above an if stage and a then? stage",
			"fn f(ok: Bool) -> Option<Int>\n" +
				"    ok // c1\n" +
				"    // c2\n" +
				"    |> if then\n" +
				"        1\n" +
				"    else\n" +
				"        2\n" +
				"    end // c3\n" +
				"    // c4\n" +
				"    |> then? fn v -> Some(v) // c5\n" +
				"    // c6\n" +
				"    |> Some()\n" +
				"end\n",
			"",
		},
		{
			"comments after a lambda stage",
			"fn f(xs: List<Int>) -> Option<Int>\n" +
				"    xs\n" +
				"    |> tap fn v -> io.println(v) // c1\n" +
				"    // c2\n" +
				"    |> then? fn v -> List.first(v) // c3\n" +
				"    // c4\n" +
				"    // c5\n" +
				"    |> then fn v -> v + 1 // c6\n" +
				"    |> Some()\n" +
				"end\n",
			"",
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			want := tc.want
			if want == "" {
				want = tc.src
			}
			formatsKeepingMeaning(t, tc.src, want)
		})
	}
}

// A comment after a `?` stage, before the next stage, stays at the end of
// the `?`'s line.
func TestFormat_ACommentAfterAQuestionStageStays(t *testing.T) {
	for name, body := range map[string]string{
		"a ? stage": "xs\n" +
			"    |> try List.first() // c\n" +
			"    |> Some()",
		"a then? stage": "xs\n" +
			"    |> then? fn v -> List.first(v) // c\n" +
			"    |> Some()",
		"a ? stage in a binding": "ys =\n" +
			"        xs\n" +
			"        |> try List.first() // c\n" +
			"        |> Some()",
	} {
		t.Run(name, func(t *testing.T) {
			src := "fn main()\n    " + body + "\nend\n"
			formatsKeepingMeaning(t, src, src)
			postfix := strings.Replace(src, "|> try List.first() // c", "|> List.first()? // c", 1)
			formatsKeepingMeaning(t, postfix, src)
		})
	}
}
