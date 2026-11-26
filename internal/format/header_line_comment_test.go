package format

import "testing"

// A comment inside parentheses that only group an `if`'s pattern is the
// pattern's own (DanglingBefore, DanglingAfter), written at the end of the
// line the pattern is on. In the block form that line ends in `then`, where
// the parser reads a comment as the first of the branch below. It was
// written there, and the next format moved it into the branch. It is written
// as the branch's first line at once.
func TestFormat_PatternIfCommentGoesToTheBody(t *testing.T) {
	src := "fn label(option_name_rather_long_rather_long: Option<String>) -> String\n" +
		"            // s1\n" +
		"    if (\n" +
		"    // b2\n" +
		"Some(name)) = option_name_rather_long_rather_long then\n" +
		"        name // t3\n" +
		"    else\n" +
		"        \"unknown\"\n" +
		"    end\n" +
		"end\n"
	want := "fn label(option_name_rather_long_rather_long: Option<String>) -> String\n" +
		"    // s1\n" +
		"    if Some(name) = option_name_rather_long_rather_long then\n" +
		"        // b2\n" +
		"        name // t3\n" +
		"    else\n" +
		"        \"unknown\"\n" +
		"    end\n" +
		"end\n"
	formatsKeepingMeaning(t, src, want)
}

// The same holds for every header whose body starts on the line below it:
// a comment waiting for the end of the header's line is the body's first
// line, which is where the parser puts a comment written after the header.
func TestFormat_HeaderLineCommentGoesToTheBody(t *testing.T) {
	cases := []struct{ name, src, want string }{
		{
			"a pattern if, the comment after the pattern",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if (Some(n) // c\n" +
				"    ) = o then\n" +
				"        n // t\n" +
				"    else\n" +
				"        0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if Some(n) = o then\n" +
				"        // c\n" +
				"        n // t\n" +
				"    else\n" +
				"        0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a pattern if too wide for one line",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if (Some(n) // c\n" +
				"    ) = o then some_rather_long_function_name(n, n, n) else some_other_long_function_name(0, 0, 0)\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if Some(n) = o then\n" +
				"        // c\n" +
				"        some_rather_long_function_name(n, n, n)\n" +
				"    else\n" +
				"        some_other_long_function_name(0, 0, 0)\n" +
				"    end\n" +
				"end\n",
		},
		{
			"before the branch's own comments",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if (Some(n) // c\n" +
				"    ) = o then\n" +
				"        // own\n" +
				"        n // t\n" +
				"    else\n" +
				"        0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if Some(n) = o then\n" +
				"        // c\n" +
				"        // own\n" +
				"        n // t\n" +
				"    else\n" +
				"        0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a branch with no statement",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if (Some(n) // c\n" +
				"    ) = o then\n" +
				"    else\n" +
				"        1 // t\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if Some(n) = o then\n" +
				"        // c\n" +
				"    else\n" +
				"        1 // t\n" +
				"    end\n" +
				"end\n",
		},
		{
			"an else if with a pattern",
			"fn f(o: Option<Int>, b: Bool) -> Int\n" +
				"    if b then\n" +
				"        1\n" +
				"    else if (\n" +
				"        // c\n" +
				"        Some(n)) = o then\n" +
				"        n // t\n" +
				"    else\n" +
				"        2\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>, b: Bool) -> Int\n" +
				"    if b then\n" +
				"        1\n" +
				"    else if Some(n) = o then\n" +
				"        // c\n" +
				"        n // t\n" +
				"    else\n" +
				"        2\n" +
				"    end\n" +
				"end\n",
		},
		{
			"an if below a binding's =",
			"fn f(o: Option<Int>) -> Int\n" +
				"    x = if (Some(n) // c\n" +
				"    ) = o then\n" +
				"        n // t\n" +
				"    else\n" +
				"        0\n" +
				"    end\n" +
				"    x\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    x =\n" +
				"        if Some(n) = o then\n" +
				"            // c\n" +
				"            n // t\n" +
				"        else\n" +
				"            0\n" +
				"        end\n" +
				"\n" +
				"    x\n" +
				"end\n",
		},
		{
			"an is pattern in a condition",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if g(o is (Some(_) // c\n" +
				"    )) then\n" +
				"        1 // t\n" +
				"    else\n" +
				"        0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if g(o is Some(_)) then\n" +
				"        // c\n" +
				"        1 // t\n" +
				"    else\n" +
				"        0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a binding with an else block",
			"fn f(o: Option<Int>) -> Int\n" +
				"    (Some(n) // c\n" +
				"    ) = o else\n" +
				"        return 0 // t\n" +
				"    end\n" +
				"    n\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    Some(n) = o else\n" +
				"        // c\n" +
				"        return 0 // t\n" +
				"    end\n" +
				"    n\n" +
				"end\n",
		},
		{
			"a binding of a pipeline with an else block",
			"fn f(o: Option<Int>) -> Int\n" +
				"    (Some(n) // c\n" +
				"    ) = o |> g() |> h() else\n" +
				"        return 0 // t\n" +
				"    end\n" +
				"    n\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    Some(n) = o |> g() |> h() else\n" +
				"        // c\n" +
				"        return 0 // t\n" +
				"    end\n" +
				"    n\n" +
				"end\n",
		},
		{
			"a binding with else arms",
			"fn f(o: Option<Int>) -> Int\n" +
				"    (Some(n) // c\n" +
				"    ) = o else\n" +
				"        None -> return 0 // t\n" +
				"    end\n" +
				"    n\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    Some(n) = o else\n" +
				"        // c\n" +
				"        None -> return 0 // t\n" +
				"    end\n" +
				"\n" +
				"    n\n" +
				"end\n",
		},
		{
			"a case subject",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o is (Some(_) // c\n" +
				"    )\n" +
				"        True -> 1 // t\n" +
				"        False -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o is Some(_)\n" +
				"        // c\n" +
				"        True  -> 1 // t\n" +
				"        False -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a case subject with no arm",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o is (Some(_) // c\n" +
				"    )\n" +
				"        // only\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o is Some(_)\n" +
				"        // c\n" +
				"        // only\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a test's context pattern",
			"test \"x\", (ctx // c\n" +
				")\n" +
				"    assert ctx == 1 // t\n" +
				"end\n",
			"test \"x\", ctx\n" +
				"    // c\n" +
				"    assert ctx == 1 // t\n" +
				"end\n",
		},
		{
			"a subtests pattern",
			"test \"x\"\n" +
				"    subtests [(1, 2)], ((a, b) // c\n" +
				"    ), \"n\"\n" +
				"        assert a < b // t\n" +
				"    end\n" +
				"end\n",
			"test \"x\"\n" +
				"    subtests [(1, 2)], (a, b), \"n\"\n" +
				"        // c\n" +
				"        assert a < b // t\n" +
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

// What the header rule leaves alone: a comment the pattern's line can end,
// since the statement ends there too; a comment written after the header,
// which the parser gives the body; parentheses around an expression, which
// keep their comment; and a guard's `->`, whose comment goes above its arm.
func TestFormat_HeaderLineCommentsThatDoNotMove(t *testing.T) {
	cases := []struct{ name, src, want string }{
		{
			"a pattern if on one line",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if (Some(n) // c\n" +
				"    ) = o then n else 0\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if Some(n) = o then n else 0 // c\n" +
				"end\n",
		},
		{
			"a binding with else on one line",
			"fn f(o: Option<Int>) -> Int\n" +
				"    (Some(n) // c\n" +
				"    ) = o else return 0\n" +
				"    n\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    Some(n) = o else return 0 // c\n" +
				"    n\n" +
				"end\n",
		},
		{
			"a comment before a binding's pattern",
			"fn f(o: Option<Int>) -> Int\n" +
				"    (\n" +
				"    // c\n" +
				"    Some(n)) = o else\n" +
				"        return 0 // t\n" +
				"    end\n" +
				"    n\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    // c\n" +
				"    Some(n) = o else\n" +
				"        return 0 // t\n" +
				"    end\n" +
				"\n" +
				"    n\n" +
				"end\n",
		},
		{
			"comments written after then and else",
			"fn f(o: Option<Int>, b: Bool) -> Int\n" +
				"    if b then // a\n" +
				"        1\n" +
				"    else if Some(n) = o then // c\n" +
				"        n // t\n" +
				"    else // d\n" +
				"        2\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>, b: Bool) -> Int\n" +
				"    if b then\n" +
				"        // a\n" +
				"        1\n" +
				"    else if Some(n) = o then\n" +
				"        // c\n" +
				"        n // t\n" +
				"    else\n" +
				"        // d\n" +
				"        2\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a comment written after a binding's else",
			"fn f(o: Option<Int>) -> Int\n" +
				"    Some(n) = o else // c\n" +
				"        return 0 // t\n" +
				"    end\n" +
				"    n\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    Some(n) = o else\n" +
				"        // c\n" +
				"        return 0 // t\n" +
				"    end\n" +
				"    n\n" +
				"end\n",
		},
		{
			"a comment written after a case subject",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o // c\n" +
				"        Some(n) -> n // t\n" +
				"        None -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        // c\n" +
				"        Some(n) -> n // t\n" +
				"        None    -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a comment written after a guard's arrow",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        Some(n) when n > 0 -> // c\n" +
				"            n // t\n" +
				"        _ -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        Some(n) when n > 0 ->\n" +
				"            // c\n" +
				"            n // t\n" +
				"\n" +
				"        _ ->\n" +
				"            0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"parentheses around an if condition",
			"fn f(a: Bool) -> Int\n" +
				"    if (\n" +
				"    // c\n" +
				"    a) then\n" +
				"        1 // t\n" +
				"    else\n" +
				"        2\n" +
				"    end\n" +
				"end\n",
			"fn f(a: Bool) -> Int\n" +
				"    if (\n" +
				"        // c\n" +
				"        a\n" +
				"    ) then\n" +
				"        1 // t\n" +
				"    else\n" +
				"        2\n" +
				"    end\n" +
				"end\n",
		},
		{
			"parentheses around a case subject",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case (\n" +
				"        // c\n" +
				"        o)\n" +
				"        Some(n) -> n // t\n" +
				"        None -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case (\n" +
				"        // c\n" +
				"        o\n" +
				"    )\n" +
				"        Some(n) -> n // t\n" +
				"        None    -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"parentheses around a guard",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        Some(n) when (\n" +
				"            // c\n" +
				"            n > 0) -> n // t\n" +
				"        _ -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        Some(n) when (\n" +
				"            // c\n" +
				"            n > 0\n" +
				"        ) -> n // t\n" +
				"        _ -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"an is pattern in a guard whose body is below",
			"fn f(o: Option<Int>, p: Option<Int>) -> Int\n" +
				"    case p\n" +
				"        Some(m) when o is (Some(_) // c\n" +
				"        ) ->\n" +
				"            a = m // t\n" +
				"            a\n" +
				"\n" +
				"        _ -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>, p: Option<Int>) -> Int\n" +
				"    case p\n" +
				"        // c\n" +
				"        Some(m) when o is Some(_) ->\n" +
				"            a = m // t\n" +
				"            a\n" +
				"\n" +
				"        _ ->\n" +
				"            0\n" +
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

// BodyBelow sends the comments waiting for the end of a header's line to
// the body's first line, at the body's indent, in each emitter that opens a
// body: a block's statements, a case's arms and a declaration's members. A
// line with no BodyBelow ends in its comment.
func TestRender_CommentCannotEndALineItsBodyStartsBelow(t *testing.T) {
	header := Concat(Text("header"), LineSuffix("// c"))
	cases := []struct {
		name string
		doc  Doc
		want string
	}{
		{
			"statements",
			Concat(header, emitDocsBlockForceBroken([]Doc{Text("first")}, nil)),
			"header\n    // c\n    first\nend",
		},
		{
			"no statement",
			Concat(header, emitBodyLinesDocs(nil, nil), HardLine(), Text("end")),
			"header\n    // c\nend",
		},
		{
			"members",
			Concat(header, emitDeclBody([]Doc{Text("first")}, nil)),
			"header\n    // c\n    first\nend",
		},
		{
			"arms",
			Concat(header, Nest(defaultIndent, emitCaseArms(nil, nil)), HardLine(), Text("end")),
			"header\n    // c\nend",
		},
		{
			"no body",
			Concat(header, Nest(defaultIndent, Concat(HardLine(), Text("first")))),
			"header // c\n    first",
		},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			if got := Render(c.doc, defaultWidth); got != c.want {
				t.Fatalf("got:\n%s\nwant:\n%s", got, c.want)
			}
		})
	}
}
