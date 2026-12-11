package format

import "testing"

// A `?` is written against the expression it follows, in a pipe stage too,
// and `then?` keeps its `?` on the keyword.
func TestFormat_QuestionStaysGlued(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"a = f(x)?\n", "a = f(x)?\n"},
		{"a = load()?.name\n", "a = load()?.name\n"},
		{"a = (f()!)?\n", "a = (f()!)?\n"},
		{"a = (f()?)!\n", "a = (f()?)!\n"},
		{"a = (f()?)?\n", "a = (f()?)?\n"},
		{"a = Map.get(m, k)!\n", "a = Map.get(m, k)!\n"},
		{"a = x! == y\n", "a = x! == y\n"},
		{"a = x! != y\n", "a = x! != y\n"},
		{"a = text |> parse()? |> validate()?\n", "a = text |> parse()? |> validate()?\n"},
		{
			"a =\n    text\n    |> parse()?\n    |> validate()?\n",
			"a =\n    text\n    |> parse()?\n    |> validate()?\n",
		},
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

// A try on a name or a field keeps its parentheses, since the name would
// take a `?` written against it: `(found)?` is a try and `found?` another
// name. Extra parentheses go, and so do the parentheses of a name under a
// `!`, which no name takes. The formatter never adds or removes a `?`.
func TestFormat_ATryOnANameKeepsItsParentheses(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"a = (found)?\n", "a = (found)?\n"},
		{"a = ((found))?\n", "a = (found)?\n"},
		{"a = (resp.body)?\n", "a = (resp.body)?\n"},
		{"a = (resp.body)?.city\n", "a = (resp.body)?.city\n"},
		{"a = (handler)?(x)\n", "a = (handler)?(x)\n"},
		{"a = found?\n", "a = found?\n"},
		{"a = (found?)?\n", "a = (found?)?\n"},
		{"a = (found)!\n", "a = found!\n"},
		{"a = (resp.body)!\n", "a = resp.body!\n"},
		{"a = (f())?\n", "a = f()?\n"},
		{"a = (Config)?\n", "a = Config?\n"},
		{"a = xs |> (found)?\n", "a = xs |> (found)?\n"},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}
