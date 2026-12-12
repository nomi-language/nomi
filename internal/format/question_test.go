package format

import "testing"

// A TryOp is written `try` before its operand and an Unwrap `must`, and
// each keyword form formats to itself.
func TestFormat_TryAndMustArePrefixKeywords(t *testing.T) {
	for _, src := range []string{
		"a = try f(x)\n",
		"a = must Map.get(m, k)\n",
		"a = must Row.get<Int>(row, \"n\")\n",
		"a = must x == y\n",
		"a = must x != y\n",
		"a = try a() + b()\n",
		"a = a() + try b()\n",
		"a = -must n()\n",
		"a = not must found and must x == y\n",
		"a = try (must f())\n",
		"a = must (try f())\n",
		"a = try (try f())\n",
		"a = must try f()\n",
		"a = Iter.map(xs, &must half(&1))\n",
		"a = Iter.map(xs, &try parse(&1))\n",
		"a = Iter.map(xs, &try (f(&1)))\n",
		"a =\n    try case x\n        _ -> f()\n    end\n",
	} {
		formatsKeepingMeaning(t, src, src)
	}
}

// A call or a field read after `try` or `must` follows the keyword form in
// parentheses, since it would otherwise join the operand.
func TestFormat_APostfixAfterTryKeepsItOutOfTheOperand(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"a = (try load()).name\n", "a = (try load()).name\n"},
		{"a = try load().name\n", "a = try load().name\n"},
		{"a = (must user.address).city\n", "a = (must user.address).city\n"},
		{"a = (try (resp.body)).city\n", "a = (try resp.body).city\n"},
		{"a = (try (handler))(x)\n", "a = (try handler)(x)\n"},
		{"a = try (try a.b()).c()\n", "a = try (try a.b()).c()\n"},
		{"a = f((must _)(0))\n", "a = f((must _)(0))\n"},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}

// An operand whose own operator binds looser than a prefix keeps its
// parentheses, and a name needs none: `try (found)` is `try found`.
func TestFormat_ATryOperandKeepsTheParenthesesItNeeds(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"a = try (found)\n", "a = try found\n"},
		{"a = try ((found))\n", "a = try found\n"},
		{"a = try (found?)\n", "a = try found?\n"},
		{"a = try (resp.body)\n", "a = try resp.body\n"},
		{"a = must (found)\n", "a = must found\n"},
		{"a = try (f())\n", "a = try f()\n"},
		{"a = try (Config)\n", "a = try Config\n"},
		{"a = try (a + b)\n", "a = try (a + b)\n"},
		{"a = try (a |> f())\n", "a = try (a |> f())\n"},
		{"a = must (a |> b())\n", "a = must (a |> b())\n"},
		{"a = try (not ok())\n", "a = try (not ok())\n"},
		{"a = must (x as Int)\n", "a = must (x as Int)\n"},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}

// A stage that can fail is written with its keyword in front: a call, a
// parenthesized expression, and a `then`, `case` or `if` stage.
func TestFormat_ATriedStageTakesTheKeyword(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"a = text |> try parse() |> try validate()\n", "a = text |> try parse() |> try validate()\n"},
		{
			"a =\n    text\n    |> try parse()\n    |> try validate()\n",
			"a =\n    text\n    |> try parse()\n    |> try validate()\n",
		},
		{"a = \"4\" |> must String.to_int() |> Int.abs()\n", "a = \"4\" |> must String.to_int() |> Int.abs()\n"},
		{"a = text |> try Json.decode<User>()\n", "a = text |> try Json.decode<User>()\n"},
		{"a = xs |> try (found)\n", "a = xs |> try (found)\n"},
		{"a = x |> must (make())\n", "a = x |> must (make())\n"},
		{"a = xs |> not must Iter.empty?()\n", "a = xs |> not must Iter.empty?()\n"},
		{"a = text |> try parse() // why\n", "a = text |> try parse() // why\n"},
		{
			"a = x |> try then fn v -> parse(v) |> dbg\n",
			"a =\n    x\n    |> try then fn v -> parse(v)\n    |> dbg\n",
		},
		{"a = x |> try then &parse(&1)\n", "a = x |> try then &parse(&1)\n"},
		{"a = x |> must then &parse(&1)\n", "a = x |> must then &parse(&1)\n"},
		{
			"a = x |> try case\n    _ -> f()\nend\n",
			"a = x |> try case\n    _ -> f()\nend\n",
		},
		{
			"a = x |> must case g()\n    _ -> f()\nend\n",
			"a = x |> must case g()\n    _ -> f()\nend\n",
		},
		{"a = x |> must if then f() else g()\n", "a = x |> must if then f() else g()\n"},
		{"a = x |> try if ok?() then f() else g()\n", "a = x |> try if ok?() then f() else g()\n"},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}
