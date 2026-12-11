package format

import "testing"

// A TryOp is written `try` before its operand and an Unwrap `must`,
// whichever spelling the source used, and the keyword form formats to
// itself.
func TestFormat_TryAndMustArePrefixKeywords(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"a = f(x)?\n", "a = try f(x)\n"},
		{"a = try f(x)\n", "a = try f(x)\n"},
		{"a = Map.get(m, k)!\n", "a = must Map.get(m, k)\n"},
		{"a = must Map.get(m, k)\n", "a = must Map.get(m, k)\n"},
		{"a = Row.get<Int>(row, \"n\")!\n", "a = must Row.get<Int>(row, \"n\")\n"},
		{"a = x! == y\n", "a = must x == y\n"},
		{"a = x! != y\n", "a = must x != y\n"},
		{"a = a()? + b()\n", "a = try a() + b()\n"},
		{"a = a() + b()?\n", "a = a() + try b()\n"},
		{"a = -n()!\n", "a = -must n()\n"},
		{"a = not found! and x! == y\n", "a = not must found and must x == y\n"},
		{"a = (f()!)?\n", "a = try (must f())\n"},
		{"a = (f()?)!\n", "a = must (try f())\n"},
		{"a = (f()?)?\n", "a = try (try f())\n"},
		{"a = must try f()\n", "a = must try f()\n"},
		{"a = Iter.map(xs, &half(&1)!)\n", "a = Iter.map(xs, &must half(&1))\n"},
		{"a = Iter.map(xs, &parse(&1)?)\n", "a = Iter.map(xs, &try parse(&1))\n"},
		{"a = Iter.map(xs, &(f(&1))?)\n", "a = Iter.map(xs, &try (f(&1)))\n"},
		{"a = case x\n    _ -> f()\nend?\n", "a =\n    try case x\n        _ -> f()\n    end\n"},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}

// A call or a field read after a try or an unwrap follows the keyword
// form in parentheses, since it would otherwise join the operand.
func TestFormat_APostfixAfterTryKeepsItOutOfTheOperand(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"a = load()?.name\n", "a = (try load()).name\n"},
		{"a = (try load()).name\n", "a = (try load()).name\n"},
		{"a = try load().name\n", "a = try load().name\n"},
		{"a = user.address!.city\n", "a = (must user.address).city\n"},
		{"a = (resp.body)?.city\n", "a = (try resp.body).city\n"},
		{"a = (handler)?(x)\n", "a = (try handler)(x)\n"},
		{"a = a.b()?.c()?\n", "a = try (try a.b()).c()\n"},
		{"a = f((_)!(0))\n", "a = f((must _)(0))\n"},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}

// An operand whose own operator binds looser than a prefix keeps its
// parentheses, and a name needs none: `(found)?` is `try found`.
func TestFormat_ATryOperandKeepsTheParenthesesItNeeds(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"a = (found)?\n", "a = try found\n"},
		{"a = ((found))?\n", "a = try found\n"},
		{"a = (found?)?\n", "a = try found?\n"},
		{"a = (resp.body)?\n", "a = try resp.body\n"},
		{"a = (found)!\n", "a = must found\n"},
		{"a = (f())?\n", "a = try f()\n"},
		{"a = (Config)?\n", "a = try Config\n"},
		{"a = (a + b)?\n", "a = try (a + b)\n"},
		{"a = (a |> f())?\n", "a = try (a |> f())\n"},
		{"a = (a |> b())!\n", "a = must (a |> b())\n"},
		{"a = (not ok())?\n", "a = try (not ok())\n"},
		{"a = (x as Int)!\n", "a = must (x as Int)\n"},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}

// A tried or unwrapped call stage is written with its keyword in front:
// `|> parse()?` is `|> try parse()`. A `?` after a stage that is no call (a
// `then`, a `case`) stays a `?`, since a `try` stage takes a call.
func TestFormat_ATriedStageTakesTheKeyword(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"a = text |> parse()? |> validate()?\n", "a = text |> try parse() |> try validate()\n"},
		{"a = text |> try parse() |> try validate()\n", "a = text |> try parse() |> try validate()\n"},
		{
			"a =\n    text\n    |> parse()?\n    |> validate()?\n",
			"a =\n    text\n    |> try parse()\n    |> try validate()\n",
		},
		{"a = \"4\" |> String.to_int()! |> Int.abs()\n", "a = \"4\" |> must String.to_int() |> Int.abs()\n"},
		{"a = text |> Json.decode<User>()?\n", "a = text |> try Json.decode<User>()\n"},
		{"a = xs |> (found)?\n", "a = xs |> try (found)\n"},
		{"a = x |> (make())!\n", "a = x |> must (make())\n"},
		{"a = xs |> not Iter.empty?()!\n", "a = xs |> not must Iter.empty?()\n"},
		{"a = x |> f()?.name\n", "a = x |> (try f()).name\n"},
		{"a = text |> parse()? // why\n", "a = text |> try parse() // why\n"},
		{
			"a = x |> then? fn v -> parse(v) |> dbg\n",
			"a =\n    x\n    |> then? fn v -> parse(v)\n    |> dbg\n",
		},
		{"a = x |> then? &parse(&1)\n", "a = x |> then? &parse(&1)\n"},
		{
			"a = x |> case\n    _ -> f()\nend?\n",
			"a = x |> case\n    _ -> f()\nend?\n",
		},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}
