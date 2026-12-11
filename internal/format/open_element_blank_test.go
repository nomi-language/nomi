package format

import "testing"

// An element of a sequence laid out one per line is open when it is a
// pipeline or another binary operator chain that breaks at its own
// operator: a line of it starts with `|>`, `and` or another of the chain's
// operators, and no closing bracket or `end` marks where it ends. One blank line sets it apart from the element
// before it and the one after it, never after the opening bracket or before
// the closing one, and two open neighbors share one.
func TestFormat_OpenElementStandsApart(t *testing.T) {
	for _, c := range []struct{ name, src, want string }{
		{
			"a list",
			"fn main()\n" +
				"    picture.group([\n" +
				"        picture.rectangle(170, 110)\n" +
				"        |> picture.fill(.Orange),\n" +
				"        picture.rectangle(40, 70)\n" +
				"        |> picture.fill(.Brown)\n" +
				"        |> picture.move(0, -20),\n" +
				"    ])\n" +
				"end\n",
			"fn main()\n" +
				"    picture.group([\n" +
				"        picture.rectangle(170, 110)\n" +
				"        |> picture.fill(.Orange),\n" +
				"\n" +
				"        picture.rectangle(40, 70)\n" +
				"        |> picture.fill(.Brown)\n" +
				"        |> picture.move(0, -20),\n" +
				"    ])\n" +
				"end\n",
		},
		{
			"a call's arguments",
			"fn split(d: Decimal, n: Int, scale: Int) -> List<Decimal>\n" +
				"    allocated(d, Iter.repeat(1) |> Iter.take(n) |> Iter.to_list(), scale)\n" +
				"end\n",
			"fn split(d: Decimal, n: Int, scale: Int) -> List<Decimal>\n" +
				"    allocated(\n" +
				"        d,\n" +
				"\n" +
				"        Iter.repeat(1)\n" +
				"        |> Iter.take(n)\n" +
				"        |> Iter.to_list(),\n" +
				"\n" +
				"        scale,\n" +
				"    )\n" +
				"end\n",
		},
		{
			"a tuple",
			"fn main()\n" +
				"    pair = (\n" +
				"        state,\n" +
				"        usable(db, state)\n" +
				"        |> Result.flat_map(work),\n" +
				"    )\n" +
				"end\n",
			"fn main()\n" +
				"    pair = (\n" +
				"        state,\n" +
				"\n" +
				"        usable(db, state)\n" +
				"        |> Result.flat_map(work),\n" +
				"    )\n" +
				"end\n",
		},
		{
			"a map's entries and a named argument",
			"fn main()\n" +
				"    m = {\n" +
				"        \"a\" => xs\n" +
				"        |> Iter.to_list(),\n" +
				"        \"b\" => [1],\n" +
				"    }\n" +
				"    q = f(\n" +
				"        name: xs\n" +
				"        |> Iter.sum(),\n" +
				"        other: 2,\n" +
				"    )\n" +
				"end\n",
			"fn main()\n" +
				"    m = {\n" +
				"        \"a\" => xs\n" +
				"        |> Iter.to_list(),\n" +
				"\n" +
				"        \"b\" => [1],\n" +
				"    }\n" +
				"\n" +
				"    q = f(\n" +
				"        name: xs\n" +
				"        |> Iter.sum(),\n" +
				"\n" +
				"        other: 2,\n" +
				"    )\n" +
				"end\n",
		},
		{
			"two open neighbors, first and last",
			"fn main()\n" +
				"    xs = [\n" +
				"        a\n" +
				"        |> f(),\n" +
				"        b\n" +
				"        |> must g(),\n" +
				"        c,\n" +
				"        d\n" +
				"        |> h(),\n" +
				"    ]\n" +
				"end\n",
			"fn main()\n" +
				"    xs = [\n" +
				"        a\n" +
				"        |> f(),\n" +
				"\n" +
				"        b\n" +
				"        |> must g(),\n" +
				"\n" +
				"        c,\n" +
				"\n" +
				"        d\n" +
				"        |> h(),\n" +
				"    ]\n" +
				"end\n",
		},
		{
			"a binary operator chain broken for width",
			"fn main()\n" +
				"    xs = [\n" +
				"        first_rather_long_name(argument_one) == second_rather_long_name(argument_two) and third_name(argument_three),\n" +
				"        2,\n" +
				"    ]\n" +
				"end\n",
			"fn main()\n" +
				"    xs = [\n" +
				"        first_rather_long_name(argument_one) == second_rather_long_name(argument_two)\n" +
				"            and third_name(argument_three),\n" +
				"\n" +
				"        2,\n" +
				"    ]\n" +
				"end\n",
		},
		{
			// The blank line goes outside the element and its comments.
			"an element with comments",
			"fn main()\n" +
				"    xs = [\n" +
				"        c,\n" +
				"        // the doubled ones\n" +
				"        a\n" +
				"        |> f(), // all of them\n" +
				"        b,\n" +
				"    ]\n" +
				"end\n",
			"fn main()\n" +
				"    xs = [\n" +
				"        c,\n" +
				"\n" +
				"        // the doubled ones\n" +
				"        a\n" +
				"        |> f(), // all of them\n" +
				"\n" +
				"        b,\n" +
				"    ]\n" +
				"end\n",
		},
		{
			// A struct field's comments above it are the field's.
			"a struct literal's field with a comment",
			"fn main()\n" +
				"    p = Point{\n" +
				"        y: 2,\n" +
				"        // summed\n" +
				"        x: xs\n" +
				"        |> Iter.sum(),\n" +
				"    }\n" +
				"end\n",
			"fn main()\n" +
				"    p = Point{\n" +
				"        y: 2,\n" +
				"\n" +
				"        // summed\n" +
				"        x: xs\n" +
				"        |> Iter.sum(),\n" +
				"    }\n" +
				"end\n",
		},
		{
			// A chain that spans lines only because a bracket inside it
			// broke stays on its line, and the bracket marks where it ends:
			// not open.
			"a chain broken only inside a bracket, as a field",
			"fn main()\n" +
				"    job = {\n" +
				"        ..unlocked,\n" +
				"        run_at: at,\n" +
				"        errors: stored.errors + [\n" +
				"            JobError{attempt: stored.attempt, at: now, error:},\n" +
				"        ],\n" +
				"        state: .Available,\n" +
				"    }\n" +
				"end\n",
			"fn main()\n" +
				"    job = {\n" +
				"        ..unlocked,\n" +
				"        run_at: at,\n" +
				"        errors: stored.errors + [\n" +
				"            JobError{attempt: stored.attempt, at: now, error:},\n" +
				"        ],\n" +
				"        state: .Available,\n" +
				"    }\n" +
				"end\n",
		},
		{
			"a chain broken only inside a bracket, as an argument",
			"fn main()\n" +
				"    wire.send(\n" +
				"        link,\n" +
				"        messages.bind(\"\", prepared.name, formats, values, prepared.formats) + messages.execute(\n" +
				"            \"\",\n" +
				"            0,\n" +
				"        ) + messages.sync(),\n" +
				"        1,\n" +
				"    )\n" +
				"end\n",
			"fn main()\n" +
				"    wire.send(\n" +
				"        link,\n" +
				"        messages.bind(\"\", prepared.name, formats, values, prepared.formats) + messages.execute(\n" +
				"            \"\",\n" +
				"            0,\n" +
				"        ) + messages.sync(),\n" +
				"        1,\n" +
				"    )\n" +
				"end\n",
		},
		{
			// A pipeline that keeps its stages on one line, its last stage
			// hugging a literal written across lines, does not break at
			// its `|>`.
			"a pipeline broken only inside its last stage",
			"fn main()\n" +
				"    xs = [\n" +
				"        a,\n" +
				"        y |> f(Point{\n" +
				"            a: 1,\n" +
				"        }),\n" +
				"        b,\n" +
				"    ]\n" +
				"end\n",
			"fn main()\n" +
				"    xs = [\n" +
				"        a,\n" +
				"        y |> f(Point{\n" +
				"            a: 1,\n" +
				"        }),\n" +
				"        b,\n" +
				"    ]\n" +
				"end\n",
		},
		{
			// An element on one line is not open, whatever its node.
			"a pipeline on one line",
			"fn main()\n" +
				"    xs = [\n" +
				"        a |> f(),\n" +
				"        b + c,\n" +
				"        d,\n" +
				"    ]\n" +
				"end\n",
			"fn main()\n" +
				"    xs = [\n" +
				"        a |> f(),\n" +
				"        b + c,\n" +
				"        d,\n" +
				"    ]\n" +
				"end\n",
		},
		{
			// An element closed by a bracket or `end` changes nothing, and
			// the formatter still removes a blank line written between two
			// such elements.
			"closed elements",
			"fn main()\n" +
				"    xs = [\n" +
				"        f(\n" +
				"            alpha_rather_long_rather_long_rather_long_rather_long,\n" +
				"            beta_rather_long_rather_long_rather_long_rather_long,\n" +
				"        ),\n" +
				"\n" +
				"        Point{\n" +
				"            x: 1,\n" +
				"        },\n" +
				"        case y\n" +
				"            1 -> a\n" +
				"            _ -> b\n" +
				"        end,\n" +
				"        c,\n" +
				"    ]\n" +
				"end\n",
			"fn main()\n" +
				"    xs = [\n" +
				"        f(\n" +
				"            alpha_rather_long_rather_long_rather_long_rather_long,\n" +
				"            beta_rather_long_rather_long_rather_long_rather_long,\n" +
				"        ),\n" +
				"        Point{\n" +
				"            x: 1,\n" +
				"        },\n" +
				"        case y\n" +
				"            1 -> a\n" +
				"            _ -> b\n" +
				"        end,\n" +
				"        c,\n" +
				"    ]\n" +
				"end\n",
		},
		{
			// A call that writes its last argument, a lambda, after the
			// others on their line is not laid out one argument per line,
			// and the rule does not apply.
			"a hugged lambda",
			"pub fn startup(settings: List<(String, String)>) -> Bytes\n" +
				"    settings\n" +
				"    |> Iter.reduce(Builder.new()\n" +
				"    |> Builder.push_int32_be(protocol_version), fn b, (name, value) ->\n" +
				"        b |> c_string(name) |> c_string(value)\n" +
				"    end)\n" +
				"    |> Builder.to_bytes()\n" +
				"end\n",
			"pub fn startup(settings: List<(String, String)>) -> Bytes\n" +
				"    settings\n" +
				"    |> Iter.reduce(Builder.new()\n" +
				"    |> Builder.push_int32_be(protocol_version), fn b, (name, value) ->\n" +
				"        b |> c_string(name) |> c_string(value)\n" +
				"    end)\n" +
				"    |> Builder.to_bytes()\n" +
				"end\n",
		},
		{
			// In a `//!` prompt the blank line is a bare `//!` line.
			"an attached test",
			"//! xs = [\n" +
				"//!     1\n" +
				"//!     |> add(2),\n" +
				"//!     3,\n" +
				"//! ]\n" +
				"//! assert xs == [3, 3]\n" +
				"pub fn add(a: Int, b: Int) -> Int\n" +
				"    a + b\n" +
				"end\n",
			"//! xs = [\n" +
				"//!     1\n" +
				"//!     |> add(2),\n" +
				"//!\n" +
				"//!     3,\n" +
				"//! ]\n" +
				"//!\n" +
				"//! assert xs == [3, 3]\n" +
				"pub fn add(a: Int, b: Int) -> Int\n" +
				"    a + b\n" +
				"end\n",
		},
		{
			"a call in an attached test",
			"//! assert add(\n" +
				"//!     1,\n" +
				"//!     2\n" +
				"//!     |> add(3),\n" +
				"//! ) == 6\n" +
				"pub fn add(a: Int, b: Int) -> Int\n" +
				"    a + b\n" +
				"end\n",
			"//! assert add(\n" +
				"//!     1,\n" +
				"//!\n" +
				"//!     2\n" +
				"//!     |> add(3),\n" +
				"//! ) == 6\n" +
				"pub fn add(a: Int, b: Int) -> Int\n" +
				"    a + b\n" +
				"end\n",
		},
	} {
		t.Run(c.name, func(t *testing.T) {
			formatsKeepingMeaning(t, c.src, c.want)
			// The output is stable: formatting it again changes nothing,
			// with its blank lines read back as the author's.
			formatsTo(t, c.want, c.want)
		})
	}
}
