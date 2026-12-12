package format

import "testing"

// A pipe stage that ends in a lambda's bare body is parenthesized when
// another stage follows it. The parser builds `x |> assert fn -> y` as the
// stages `fn -> y` and `assert`; the formatter writes a decorating `assert`
// as a stage of its own, and `x |> fn -> y |> assert` would read as one
// lambda whose body is `y |> assert`.
func TestFormat_LambdaStageBeforeAnotherStageKeepsItsEnd(t *testing.T) {
	cases := []struct{ src, want string }{
		{"begin\n    (0)|>assert fn -> 0\nend\n", "begin\n    0 |> (fn -> 0) |> assert\nend\n"},
		{"x |> assert fn -> y\n", "x |> (fn -> y) |> assert\n"},
		{"x |> assert fn -> y + 1\n", "x |> (fn -> y + 1) |> assert\n"},
		{"x |> assert fn v -> v\n", "x |> (fn v -> v) |> assert\n"},
		{"x |> assert fn v -> v |> f\n", "x |> (fn v -> v |> f) |> assert\n"},
		{"x |> assert fn -> y == 1\n", "x |> (fn -> y == 1) |> assert\n"},
		{"x |> assert -fn -> y\n", "x |> (-fn -> y) |> assert\n"},
		{"x |> refute fn -> y\n", "x |> (fn -> y) |> refute\n"},
		{"x |> assert try (fn -> y)\n", "x |> try (fn -> y) |> assert\n"},
		{
			"x\n    // note\n    |> assert fn -> y\n",
			"x\n// note\n|> (fn -> y)\n|> assert\n",
		},
		// The lambda's body takes in the stage on the next line.
		{
			"x\n    // note\n    |> assert fn -> y\n    |> f()\n",
			"x\n// note\n|> (fn ->\n    y\n    |> f()\nend)\n|> assert\n",
		},
		// The last stage needs no parentheses; one a `try` takes does.
		{"x |> try (fn -> y)\n", "x |> try (fn -> y)\n"},
		{"x |> f() |> fn -> y\n", "x |> f() |> fn -> y\n"},
		{"x |> assert f() |> g()\n", "x |> f() |> assert |> g()\n"},
		{"x |> dbg == 1\n", "x |> dbg == 1\n"},
		{"x |> dbg and b\n", "x |> dbg and b\n"},
		{"x |> assert a or fn -> y\n", "x |> a |> assert or fn -> y\n"},
	}
	for _, c := range cases {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}

// Parentheses around a stage that ends in a lambda's bare body do not
// change what the pipe means; around a call they still do.
func TestSameMeaning_LambdaStageParentheses(t *testing.T) {
	if err := SameMeaning("x |> assert fn -> y\n", "x |> (fn -> y) |> assert\n"); err != nil {
		t.Errorf("parenthesizing a lambda stage: %v", err)
	}
	if err := SameMeaning("x |> f() |> dbg\n", "x |> (f()) |> dbg\n"); err == nil {
		t.Error("parenthesizing a call stage kept the meaning, want a change")
	}
}
