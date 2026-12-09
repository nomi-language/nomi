package format

import "testing"

// A pattern never keeps parentheses for a comment. A comment written inside
// parentheses that only group a pattern goes to a line of its own above the
// line the pattern's construct starts on, and the parentheses go. Each row
// is one place the grammar takes a pattern; formatsKeepingMeaning also
// requires the output to format to itself and to hold every comment.
func TestFormat_PatternParenCommentGoesAboveItsConstruct(t *testing.T) {
	cases := []struct{ name, src, want string }{
		{
			"a case arm, which stays in its neighbors' alignment",
			"fn f(found: Option<Int>) -> Int\n" +
				"    case found\n" +
				"        (\n" +
				"            // only when the cache is warm\n" +
				"            Some(n)\n" +
				"        ) -> n\n" +
				"        None -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(found: Option<Int>) -> Int\n" +
				"    case found\n" +
				"        // only when the cache is warm\n" +
				"        Some(n) -> n\n" +
				"        None    -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a case arm, the comment after the pattern",
			"fn f(found: Option<Int>) -> Int\n" +
				"    case found\n" +
				"        None -> 0\n" +
				"        (Some(n) // c\n" +
				"        ) -> n // t\n" +
				"    end\n" +
				"end\n",
			"fn f(found: Option<Int>) -> Int\n" +
				"    case found\n" +
				"        None -> 0\n" +
				"        // c\n" +
				"        Some(n) -> n // t\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a case arm whose body is below",
			"fn f(found: Option<Int>) -> Int\n" +
				"    case found\n" +
				"        (Some(n) // c\n" +
				"        ) ->\n" +
				"            a = n\n" +
				"            a\n" +
				"\n" +
				"        None ->\n" +
				"            0\n" +
				"    end\n" +
				"end\n",
			"fn f(found: Option<Int>) -> Int\n" +
				"    case found\n" +
				"        // c\n" +
				"        Some(n) ->\n" +
				"            a = n\n" +
				"            a\n" +
				"\n" +
				"        None ->\n" +
				"            0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a pipe stage's case arm",
			"fn f(found: Option<Int>) -> Int\n" +
				"    found |> case\n" +
				"        (Some(n) // c\n" +
				"        ) -> n\n" +
				"        None -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(found: Option<Int>) -> Int\n" +
				"    found |> case\n" +
				"        // c\n" +
				"        Some(n) -> n\n" +
				"        None    -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a pattern if on one line",
			"fn f(found: Option<Int>) -> Int\n" +
				"    if (\n" +
				"        // only when the cache is warm\n" +
				"        Some(n)\n" +
				"    ) = found then n else 0\n" +
				"end\n",
			"fn f(found: Option<Int>) -> Int\n" +
				"    // only when the cache is warm\n" +
				"    if Some(n) = found then n else 0\n" +
				"end\n",
		},
		{
			"a pattern if, after the statement's own comments",
			"fn label(option_name_rather_long_rather_long: Option<String>) -> String\n" +
				"            // s1\n" +
				"    if (\n" +
				"    // b2\n" +
				"Some(name)) = option_name_rather_long_rather_long then\n" +
				"        name // t3\n" +
				"    else\n" +
				"        \"unknown\"\n" +
				"    end\n" +
				"end\n",
			"fn label(option_name_rather_long_rather_long: Option<String>) -> String\n" +
				"    // s1\n" +
				"    // b2\n" +
				"    if Some(name) = option_name_rather_long_rather_long then\n" +
				"        name // t3\n" +
				"    else\n" +
				"        \"unknown\"\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a pattern if, the branch keeps its own comments",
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
				"    // c\n" +
				"    if Some(n) = o then\n" +
				"        // own\n" +
				"        n // t\n" +
				"    else\n" +
				"        0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a pattern if below a binding's =",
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
				"    // c\n" +
				"    x =\n" +
				"        if Some(n) = o then\n" +
				"            n // t\n" +
				"        else\n" +
				"            0\n" +
				"        end\n" +
				"\n" +
				"    x\n" +
				"end\n",
		},
		{
			"an else if, above its line as a comment written there is",
			"fn f(o: Option<Int>, b: Bool) -> Int\n" +
				"    if b then\n" +
				"        1\n" +
				"    else if (\n" +
				"        // c\n" +
				"        Some(n)) = o then\n" +
				"        n // t\n" +
				"    else if o is (None // d\n" +
				"    ) then\n" +
				"        3\n" +
				"    else\n" +
				"        2\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>, b: Bool) -> Int\n" +
				"    if b then\n" +
				"        1\n" +
				"        // c\n" +
				"    else if Some(n) = o then\n" +
				"        n // t\n" +
				"        // d\n" +
				"    else if o is None then\n" +
				"        3\n" +
				"    else\n" +
				"        2\n" +
				"    end\n" +
				"end\n",
		},
		{
			"an else if written on one line",
			"fn f(o: Option<Int>, b: Bool) -> Int\n" +
				"    if b then 1 else if (Some(n) // c\n" +
				"    ) = o then n else 2\n" +
				"end\n",
			"fn f(o: Option<Int>, b: Bool) -> Int\n" +
				"    if b then\n" +
				"        1\n" +
				"        // c\n" +
				"    else if Some(n) = o then\n" +
				"        n\n" +
				"    else\n" +
				"        2\n" +
				"    end\n" +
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
				"    // c\n" +
				"    Some(n) = o else return 0\n" +
				"    n\n" +
				"end\n",
		},
		{
			"a binding with an else block",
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
				"    // c\n" +
				"    Some(n) = o |> g() |> h() else\n" +
				"        return 0 // t\n" +
				"    end\n" +
				"    n\n" +
				"end\n",
		},
		{
			"a binding with else arms, and an arm's pattern",
			"fn f(o: Option<Int>) -> Int\n" +
				"    (Some(n) // c\n" +
				"    ) = o else\n" +
				"        (None // d\n" +
				"        ) -> return 0 // t\n" +
				"    end\n" +
				"    n\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    // c\n" +
				"    Some(n) = o else\n" +
				"        // d\n" +
				"        None -> return 0 // t\n" +
				"    end\n" +
				"\n" +
				"    n\n" +
				"end\n",
		},
		{
			"a binding with no else",
			"fn f(d: Meters) -> Int\n" +
				"    Meters((n // c\n" +
				"    )) = d\n" +
				"    n\n" +
				"end\n",
			"fn f(d: Meters) -> Int\n" +
				"    // c\n" +
				"    Meters(n) = d\n" +
				"    n\n" +
				"end\n",
		},
		{
			"a binding whose pipeline breaks after the =",
			"fn main()\n" +
				"    A((// c\n" +
				"    0)) = 0\n" +
				"    |> f\n" +
				"end\n",
			"fn main()\n" +
				"    // c\n" +
				"    A(0) =\n" +
				"        0\n" +
				"        |> f\n" +
				"end\n",
		},
		{
			"a statement that is a file's last",
			"Ok(z) = f() else return // x\n" +
				"\n" +
				"(Some(n) // a2\n" +
				") = (None) else 0 // y\n",
			"Ok(z) = f() else return // x\n" +
				"\n" +
				"// a2\n" +
				"Some(n) = None else 0 // y\n",
		},
		{
			"an assert",
			"fn f(o: Option<Int>) -> Int\n" +
				"    assert (Some(n) // c\n" +
				"    ) = o\n" +
				"    n\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    // c\n" +
				"    assert Some(n) = o\n" +
				"    n\n" +
				"end\n",
		},
		{
			"an is test, above its statement",
			"fn f?(o: Option<Int>) -> Bool\n" +
				"    a = 1 // t\n" +
				"    b = o is (Some(_) // c\n" +
				"    ) // u\n" +
				"    b\n" +
				"end\n",
			"fn f?(o: Option<Int>) -> Bool\n" +
				"    a = 1 // t\n" +
				"    // c\n" +
				"    b = o is Some(_) // u\n" +
				"    b\n" +
				"end\n",
		},
		{
			"an is test in a condition",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if g(o is (Some(_) // c\n" +
				"    )) then\n" +
				"        1 // t\n" +
				"    else\n" +
				"        0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    // c\n" +
				"    if g(o is Some(_)) then\n" +
				"        1 // t\n" +
				"    else\n" +
				"        0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"an is test in a case subject",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o is (Some(_) // c\n" +
				"    )\n" +
				"        True -> 1 // t\n" +
				"        False -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    // c\n" +
				"    case o is Some(_)\n" +
				"        True  -> 1 // t\n" +
				"        False -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"an is test in a guard, above its arm",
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
		{
			"an is test in a case with no subject, above its arm",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case\n" +
				"        o is (Some(_) // c\n" +
				"        ) -> 1\n" +
				"        _ -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case\n" +
				"        // c\n" +
				"        o is Some(_) -> 1\n" +
				"        _            -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"an is test in a branch on the if's line, above its statement",
			"fn f?(o: Option<Int>, b: Bool) -> Bool\n" +
				"    if b then o is (Some(_) // c\n" +
				"    ) else False\n" +
				"end\n",
			"fn f?(o: Option<Int>, b: Bool) -> Bool\n" +
				"    if b then\n" +
				"        // c\n" +
				"        o is Some(_)\n" +
				"    else\n" +
				"        False\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a test's context pattern",
			"test \"x\", (ctx // c\n" +
				")\n" +
				"    assert ctx == 1 // t\n" +
				"end\n",
			"// c\n" +
				"test \"x\", ctx\n" +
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
				"    // c\n" +
				"    subtests [(1, 2)], (a, b), \"n\"\n" +
				"        assert a < b // t\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a piped subtests pattern, above the stage's line",
			"test \"x\"\n" +
				"    [(1, 2)]\n" +
				"    |> subtests ((a // c\n" +
				"    ), b), \"n\"\n" +
				"        assert a < b\n" +
				"    end\n" +
				"end\n",
			"test \"x\"\n" +
				"    [(1, 2)]\n" +
				"    // c\n" +
				"    |> subtests (a, b), \"n\"\n" +
				"        assert a < b\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a group's subtests pattern and a test in it",
			"group \"g\"\n" +
				"    subtests [(\"memory\", 1), (\"sqlite\", 2)], ((store // c\n" +
				"    ), n), store\n" +
				"        setup n\n" +
				"\n" +
				"        test \"t\", (v // d\n" +
				"        )\n" +
				"            assert v == n\n" +
				"        end\n" +
				"    end\n" +
				"end\n",
			"group \"g\"\n" +
				"    // c\n" +
				"    subtests [(\"memory\", 1), (\"sqlite\", 2)], (store, n), store\n" +
				"        setup n\n" +
				"\n" +
				"        // d\n" +
				"        test \"t\", v\n" +
				"            assert v == n\n" +
				"        end\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a parameter pattern, above the fn and its doc comment",
			"/// Doc of f.\n" +
				"fn f(Meters((n // c\n" +
				")), (a, (b // d\n" +
				"))) -> Int\n" +
				"    n\n" +
				"end\n",
			"// c\n" +
				"// d\n" +
				"/// Doc of f.\n" +
				"fn f(Meters(n), (a, b)) -> Int\n" +
				"    n\n" +
				"end\n",
		},
		{
			"a parameter pattern of an impl's fn",
			"impl Meters\n" +
				"    /// Doc.\n" +
				"    fn f(Meters((n // c\n" +
				"    ))) -> Int\n" +
				"        n\n" +
				"    end\n" +
				"end\n",
			"impl Meters\n" +
				"    // c\n" +
				"    /// Doc.\n" +
				"    fn f(Meters(n)) -> Int\n" +
				"        n\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a parameter pattern of an interface's fn",
			"interface Shape\n" +
				"    /// Doc.\n" +
				"    fn scale(s: self, (w, (h // c\n" +
				"    )): (Int, Int)) -> Int\n" +
				"        w * h\n" +
				"    end\n" +
				"end\n",
			"interface Shape\n" +
				"    // c\n" +
				"    /// Doc.\n" +
				"    fn scale(s: self, (w, h): (Int, Int)) -> Int\n" +
				"        w * h\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a parameter pattern of a keyword declaration",
			"/// Items in the cart.\n" +
				"pub phrase cart_items((count, (n // c\n" +
				")): (Int, Int)) `{$count :integer} items`\n",
			"// c\n" +
				"/// Items in the cart.\n" +
				"pub phrase cart_items((count, n): (Int, Int)) `{$count :integer} items`\n",
		},
		{
			"a parameter pattern of a fn in a body, above that fn",
			"fn outer() -> Int\n" +
				"    a = 1\n" +
				"    fn inner((a, (b // c\n" +
				"    )): (Int, Int)) -> Int\n" +
				"        a\n" +
				"    end\n" +
				"    inner((a, 2))\n" +
				"end\n",
			"fn outer() -> Int\n" +
				"    a = 1\n" +
				"\n" +
				"    // c\n" +
				"    fn inner((a, b): (Int, Int)) -> Int\n" +
				"        a\n" +
				"    end\n" +
				"\n" +
				"    inner((a, 2))\n" +
				"end\n",
		},
		{
			"a lambda parameter pattern, above the statement holding the lambda",
			"fn f(xs: List<(Int, Int)>) -> Int\n" +
				"    xs |> Iter.each(fn ((a // c\n" +
				"    ), b) -> a) |> Iter.count()\n" +
				"end\n",
			"fn f(xs: List<(Int, Int)>) -> Int\n" +
				"    // c\n" +
				"    xs |> Iter.each(fn (a, b) -> a) |> Iter.count()\n" +
				"end\n",
		},
		{
			"a lambda parameter pattern, and a pattern in the lambda's body",
			"fn f() -> Int\n" +
				"    xs = [(1, 2)] |> Iter.map(fn ((a // c\n" +
				"    ), b) ->\n" +
				"        t = a is (1 // inner\n" +
				"        )\n" +
				"        a + b\n" +
				"    end)\n" +
				"    0\n" +
				"end\n",
			"fn f() -> Int\n" +
				"    // c\n" +
				"    xs =\n" +
				"        [(1, 2)]\n" +
				"        |> Iter.map(fn (a, b) ->\n" +
				"            // inner\n" +
				"            t = a is 1\n" +
				"            a + b\n" +
				"        end)\n" +
				"\n" +
				"    0\n" +
				"end\n",
		},
		{
			"a lambda whose body is one expression, above that expression",
			"fn f?(o: Option<Int>) -> Bool\n" +
				"    [o] |> Iter.all(fn x -> x is (Some(_) // c\n" +
				"    ))\n" +
				"end\n",
			"fn f?(o: Option<Int>) -> Bool\n" +
				"    [o]\n" +
				"    |> Iter.all(fn x ->\n" +
				"        // c\n" +
				"        x is Some(_)\n" +
				"    end)\n" +
				"end\n",
		},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			formatsKeepingMeaning(t, c.src, c.want)
		})
	}
}

// A name in parentheses is a pattern too, where the tree keeps no node for
// it: a parameter that is a name, `_` or a type alone, and a name a tuple
// or struct destructuring binds. The parser records the comments of those
// parentheses on the parameter, the name's node or the field, and they go
// above the construct as any pattern's do. A comment of the list the name
// is in stays in the list.
func TestFormat_ParenthesizedNameCommentGoesAboveItsConstruct(t *testing.T) {
	cases := []struct{ name, src, want string }{
		{
			"a parameter that is a name and one that is _, above the fn and its doc comment",
			"/// Doc of g.\n" +
				"fn g((x // c\n" +
				"), ( // d\n" +
				"_), y: Int) -> Int\n" +
				"    x + y\n" +
				"end\n",
			"// c\n" +
				"// d\n" +
				"/// Doc of g.\n" +
				"fn g(x, _, y: Int) -> Int\n" +
				"    x + y\n" +
				"end\n",
		},
		{
			"a parameter that is a type alone",
			"fn g((Request // c\n" +
				"), y: Int) -> Int\n" +
				"    y\n" +
				"end\n",
			"// c\n" +
				"fn g(Request, y: Int) -> Int\n" +
				"    y\n" +
				"end\n",
		},
		{
			"a parameter name with an annotation and a default",
			"fn g(( // c\n" +
				"    x): Int = 1) -> Int\n" +
				"    x\n" +
				"end\n",
			"// c\n" +
				"fn g(x: Int = 1) -> Int\n" +
				"    x\n" +
				"end\n",
		},
		{
			"a parameter name, and a comment of the parameter list, which stays in it",
			"fn g( // list\n" +
				"    (x // c\n" +
				"    ), y: Int) -> Int\n" +
				"    x + y\n" +
				"end\n",
			"// c\n" +
				"fn g(\n" +
				"    // list\n" +
				"    x,\n" +
				"    y: Int,\n" +
				") -> Int\n" +
				"    x + y\n" +
				"end\n",
		},
		{
			"a parameter name of an interface's fn and of an impl's",
			"interface Shape\n" +
				"    fn area((k // c\n" +
				"    ): Int) -> Int\n" +
				"end\n" +
				"\n" +
				"impl Shape for Sq\n" +
				"    fn area(( // d\n" +
				"    k): Int) -> Int\n" +
				"        k\n" +
				"    end\n" +
				"end\n",
			"interface Shape\n" +
				"    // c\n" +
				"    fn area(k: Int) -> Int\n" +
				"end\n" +
				"\n" +
				"impl Shape for Sq\n" +
				"    // d\n" +
				"    fn area(k: Int) -> Int\n" +
				"        k\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a parameter name of a keyword declaration",
			"/// Items in the cart.\n" +
				"pub phrase cart_items((count // c\n" +
				"): Int) `{$count :integer} items`\n",
			"// c\n" +
				"/// Items in the cart.\n" +
				"pub phrase cart_items(count: Int) `{$count :integer} items`\n",
		},
		{
			"a lambda parameter name, above the statement holding the lambda",
			"fn f(xs: List<Int>) -> List<Int>\n" +
				"    Iter.map(xs, fn (x // c\n" +
				"    ) -> x)\n" +
				"end\n",
			"fn f(xs: List<Int>) -> List<Int>\n" +
				"    // c\n" +
				"    Iter.map(xs, fn x -> x)\n" +
				"end\n",
		},
		{
			"two lambda parameters, in order",
			"fn f(xs: List<Int>) -> Int\n" +
				"    total = Iter.reduce(xs, 0, fn ( // c\n" +
				"    acc), (_ // d\n" +
				"    ) -> acc)\n" +
				"    total\n" +
				"end\n",
			"fn f(xs: List<Int>) -> Int\n" +
				"    // c\n" +
				"    // d\n" +
				"    total = Iter.reduce(xs, 0, fn acc, _ -> acc)\n" +
				"    total\n" +
				"end\n",
		},
		{
			"a name a tuple destructuring binds, after the statement's own comments",
			"fn f(pair: (Int, Int)) -> Int\n" +
				"    // own\n" +
				"    ((a // c\n" +
				"    ), b) = pair\n" +
				"    a + b\n" +
				"end\n",
			"fn f(pair: (Int, Int)) -> Int\n" +
				"    // own\n" +
				"    // c\n" +
				"    (a, b) = pair\n" +
				"    a + b\n" +
				"end\n",
		},
		{
			"a later name and a _ of a tuple destructuring",
			"fn f(t: (Int, Int, Int)) -> Int\n" +
				"    (a, ( // c\n" +
				"    _), (b // d\n" +
				"    )) = t\n" +
				"    a + b\n" +
				"end\n",
			"fn f(t: (Int, Int, Int)) -> Int\n" +
				"    // c\n" +
				"    // d\n" +
				"    (a, _, b) = t\n" +
				"    a + b\n" +
				"end\n",
		},
		{
			"a tuple destructuring's name, and a comment of the tuple, which stays in it",
			"fn f(pair: (Int, Int)) -> Int\n" +
				"    ((a // c\n" +
				"    ), // list\n" +
				"    b) = pair\n" +
				"    a + b\n" +
				"end\n",
			"fn f(pair: (Int, Int)) -> Int\n" +
				"    // c\n" +
				"    (\n" +
				"        a, // list\n" +
				"        b\n" +
				"    ) = pair\n" +
				"\n" +
				"    a + b\n" +
				"end\n",
		},
		{
			"a name a struct destructuring binds",
			"fn f(p: Point) -> Int\n" +
				"    {x: (m // c\n" +
				"    ), y: ( // d\n" +
				"    n)} = p\n" +
				"    m + n\n" +
				"end\n",
			"fn f(p: Point) -> Int\n" +
				"    // c\n" +
				"    // d\n" +
				"    {x: m, y: n} = p\n" +
				"    m + n\n" +
				"end\n",
		},
		{
			"a tuple destructuring with else",
			"fn f(pair: (Int, Int)) -> Int\n" +
				"    ((a // c\n" +
				"    ), 2) = pair else 0\n" +
				"    a\n" +
				"end\n",
			"fn f(pair: (Int, Int)) -> Int\n" +
				"    // c\n" +
				"    (a, 2) = pair else 0\n" +
				"    a\n" +
				"end\n",
		},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			formatsKeepingMeaning(t, c.src, c.want)
		})
	}
}

// The same holds at any depth of a pattern: a payload, a tuple's or a
// list's element, a rest, an `as` pattern's inner pattern, a field's and a
// map entry's pattern, an alternative and a literal. The comments go above
// the line the outermost construct starts on, here the arm.
func TestFormat_NestedPatternParenCommentGoesAboveItsConstruct(t *testing.T) {
	cases := []struct{ name, src, want string }{
		{
			"a variant's payload, in a lambda's case",
			"fn f(fragments: List<Fragment<String>>) -> String\n" +
				"    Iter.reduce(fragments, \"\", fn acc, frag ->\n" +
				"        case frag\n" +
				"            .Static(s) -> acc + s\n" +
				"            .Dynamic((\n" +
				"                // b5\n" +
				"                v)\n" +
				"            ) -> acc + v // t6\n" +
				"        end\n" +
				"    end\n" +
				"    )\n" +
				"end\n",
			"fn f(fragments: List<Fragment<String>>) -> String\n" +
				"    Iter.reduce(fragments, \"\", fn acc, frag ->\n" +
				"        case frag\n" +
				"            .Static(s) -> acc + s\n" +
				"            // b5\n" +
				"            .Dynamic(v) -> acc + v // t6\n" +
				"        end\n" +
				"    end)\n" +
				"end\n",
		},
		{
			"a tuple's element",
			"fn f(p: (Int, Int)) -> Int\n" +
				"    case p\n" +
				"        (x, (y // c1\n" +
				"        )) -> x // t1\n" +
				"        (x, y) -> x + y\n" +
				"    end\n" +
				"end\n",
			"fn f(p: (Int, Int)) -> Int\n" +
				"    case p\n" +
				"        // c1\n" +
				"        (x, y) -> x // t1\n" +
				"        (x, y) -> x + y\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a list's elements and its rest",
			"fn f(xs: List<Int>) -> Int\n" +
				"    case xs\n" +
				"        [(\n" +
				"            // c2\n" +
				"            h), ..rest] -> h // t2\n" +
				"        [(h // c3\n" +
				"        ), ..(rest // c4\n" +
				"        )] -> h // t5\n" +
				"        _ -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(xs: List<Int>) -> Int\n" +
				"    case xs\n" +
				"        // c2\n" +
				"        [h, ..rest] -> h // t2\n" +
				"        // c3\n" +
				"        // c4\n" +
				"        [h, ..rest] -> h // t5\n" +
				"        _           -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"an as pattern's inner pattern and a field's pattern",
			"fn f(frag: Fragment<String>) -> Int\n" +
				"    case frag\n" +
				"        .Dynamic((\n" +
				"            // c6\n" +
				"            v) as w) -> 1 // t6\n" +
				"        .Other(Point{x: (\n" +
				"            // c7\n" +
				"            px)}) -> px // t7\n" +
				"    end\n" +
				"end\n",
			"fn f(frag: Fragment<String>) -> Int\n" +
				"    case frag\n" +
				"        // c6\n" +
				"        .Dynamic(v as w) -> 1 // t6\n" +
				"        // c7\n" +
				"        .Other(Point{x: px}) -> px // t7\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a map entry's pattern",
			"fn f(m: Map<String, Int>) -> Int\n" +
				"    case m\n" +
				"        {\"a\" => (\n" +
				"            // c8\n" +
				"            v)} -> v\n" +
				"        _ -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(m: Map<String, Int>) -> Int\n" +
				"    case m\n" +
				"        // c8\n" +
				"        {\"a\" => v} -> v\n" +
				"        _          -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"parentheses around the whole pattern and inside it, in order",
			"fn f(o: Option<Int>) -> Int\n" +
				"    // lead\n" +
				"    case o\n" +
				"        // own\n" +
				"        (\n" +
				"            // one\n" +
				"            // two\n" +
				"            Some((n // three\n" +
				"            )) // four\n" +
				"        ) -> n // t\n" +
				"        None -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    // lead\n" +
				"    case o\n" +
				"        // own\n" +
				"        // one\n" +
				"        // two\n" +
				"        // three\n" +
				"        // four\n" +
				"        Some(n) -> n // t\n" +
				"        None    -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a variant's payload in a binding",
			"Ok(z) = f() else return // x\n" +
				"\n" +
				"Some(( // a2\n" +
				"\tn)) = (None) else 0 // y\n",
			"Ok(z) = f() else return // x\n" +
				"\n" +
				"// a2\n" +
				"Some(n) = None else 0 // y\n",
		},
		{
			"a case in an arm's body, above the inner arm",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        Some(n) ->\n" +
				"            case n\n" +
				"                (1 // c\n" +
				"                ) -> 1\n" +
				"                _ -> 2\n" +
				"            end\n" +
				"\n" +
				"        None ->\n" +
				"            0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        Some(n) ->\n" +
				"            case n\n" +
				"                // c\n" +
				"                1 -> 1\n" +
				"                _ -> 2\n" +
				"            end\n" +
				"\n" +
				"        None ->\n" +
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

// Parentheses the grammar needs stay, without the comment: around an `or`
// pattern after `is`, where a bare `or` is the Boolean one, and around an
// `as` pattern that is one alternative, since `as` names the whole `or`
// pattern. A parenthesized `or` inside another is that pattern's
// alternatives, and its comments hoist as the rest do.
func TestFormat_PatternParenthesesTheGrammarNeedsLoseTheirComment(t *testing.T) {
	cases := []struct{ name, src, want string }{
		{
			"an or pattern after is",
			"fn f?(o: Option<Int>) -> Bool\n" +
				"    o is (\n" +
				"        // c\n" +
				"        Some(_) or None)\n" +
				"end\n",
			"fn f?(o: Option<Int>) -> Bool\n" +
				"    // c\n" +
				"    o is (Some(_) or None)\n" +
				"end\n",
		},
		{
			"an as pattern that is an alternative",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        (Some(n) as x // c\n" +
				"        ) or None -> 1 // t\n" +
				"        _ -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        // c\n" +
				"        (Some(n) as x) or None -> 1 // t\n" +
				"        _                      -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"an or pattern in another, the comment before it",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        ((\n" +
				"        // c\n" +
				"        None or Some(1)) or Some(0)) -> 0 // t\n" +
				"        _ -> 1\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        // c\n" +
				"        None or Some(1) or Some(0) -> 0 // t\n" +
				"        _                          -> 1\n" +
				"    end\n" +
				"end\n",
		},
		{
			"an or pattern in another, the comment after it",
			"fn f(o: Option<Int>) -> Int\n" +
				"    if (None or (Some(1) or Some(2) // c\n" +
				"        ) or Some(0)) = o then\n" +
				"        0 // t\n" +
				"    else\n" +
				"        1\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    // c\n" +
				"    if None or Some(1) or Some(2) or Some(0) = o then\n" +
				"        0 // t\n" +
				"    else\n" +
				"        1\n" +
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

// What the rule leaves where it was written: a comment that is an item's in
// a pattern's own brackets, one after an `or`, which is the next
// alternative's whether or not parentheses follow it, parentheses around an
// expression, and a comment already above the construct, which a second
// format reads as the first wrote it.
func TestFormat_CommentsThePatternRuleLeaves(t *testing.T) {
	cases := []struct{ name, src, want string }{
		{
			"a comment after an or, before an alternative",
			"fn f(n: Int) -> Int\n" +
				"    case n\n" +
				"        1 or // c\n" +
				"            2 or 3 -> 1\n" +
				"        _ -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(n: Int) -> Int\n" +
				"    case n\n" +
				"        1 or // c\n" +
				"            2 or\n" +
				"            3 ->\n" +
				"            1\n" +
				"\n" +
				"        _ ->\n" +
				"            0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a comment after an or, before a parenthesized or pattern",
			"fn f(n: Int) -> Int\n" +
				"    case n\n" +
				"        1 or // c\n" +
				"            (2 or 3) -> 1\n" +
				"        _ -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(n: Int) -> Int\n" +
				"    case n\n" +
				"        1 or // c\n" +
				"            2 or\n" +
				"            3 ->\n" +
				"            1\n" +
				"\n" +
				"        _ ->\n" +
				"            0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a comment in a payload's own parentheses",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        Some( // c\n" +
				"            n) -> n\n" +
				"        None -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case o\n" +
				"        Some(\n" +
				"            // c\n" +
				"            n\n" +
				"        ) -> n\n" +
				"        None -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a comment in a tuple pattern's own parentheses",
			"fn f(p: (Int, Int)) -> Int\n" +
				"    case p\n" +
				"        (x, // c\n" +
				"            y) -> x\n" +
				"    end\n" +
				"end\n",
			"fn f(p: (Int, Int)) -> Int\n" +
				"    case p\n" +
				"        (\n" +
				"            x, // c\n" +
				"            y\n" +
				"        ) -> x\n" +
				"    end\n" +
				"end\n",
		},
		{
			"parentheses around an if's condition",
			"fn f(ready: Bool) -> Int\n" +
				"    if ( // c\n" +
				"        ready ) then 1 else 0\n" +
				"end\n",
			"fn f(ready: Bool) -> Int\n" +
				"    if (\n" +
				"        // c\n" +
				"        ready\n" +
				"    ) then 1 else 0\n" +
				"end\n",
		},
		{
			"parentheses around the condition of a case with no subject",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case\n" +
				"        (\n" +
				"            // c\n" +
				"            o == None\n" +
				"        ) -> 1\n" +
				"        _ -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(o: Option<Int>) -> Int\n" +
				"    case\n" +
				"        (\n" +
				"            // c\n" +
				"            o == None\n" +
				"        ) -> 1\n" +
				"        _ -> 0\n" +
				"    end\n" +
				"end\n",
		},
		{
			"a comment above an arm",
			"fn f(found: Option<Int>) -> Int\n" +
				"    case found\n" +
				"        // only when the cache is warm\n" +
				"        Some(n) -> n\n" +
				"        None    -> 0\n" +
				"    end\n" +
				"end\n",
			"fn f(found: Option<Int>) -> Int\n" +
				"    case found\n" +
				"        // only when the cache is warm\n" +
				"        Some(n) -> n\n" +
				"        None    -> 0\n" +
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
