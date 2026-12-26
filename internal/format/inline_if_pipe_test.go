package format

import "testing"

// A pipeline that ends an inline `if` stays in its parentheses, and so does
// an inline `if` that is piped. A block form that goes on one line gets the
// parentheses the parser asks for there; they count toward the width. Each
// result formats to itself.
func TestFormat_If_PipelineInTheLastBranch(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"the branch in parentheses", "x = if c then a else (b |> f())\n", "x = if c then a else (b |> f())\n"},
		{"the if in parentheses", "x = (if c then a else b) |> f()\n", "x = (if c then a else b) |> f()\n"},
		{"a then before an else", "x = if c then a |> f() else b\n", "x = if c then a |> f() else b\n"},
		{"a block form that fits",
			"x = if c then\n    a\nelse\n    b |> f()\nend\n",
			"x = if c then a else (b |> f())\n"},
		{"an ascribed pipeline",
			"x = if c then\n    a\nelse\n    b |> f() as Int\nend\n",
			"x = if c then a else (b |> f() as Int)\n"},
		{"a guard",
			"fn g()\n    if c then\n        a |> f()\n    end\nend\n",
			"fn g()\n    if c then (a |> f())\nend\n"},
		{"50 columns bare and 52 in parentheses",
			"x =\n    if condition then\n        first_val\n    else\n        second |> to_it()\n    end\n",
			"x =\n    if condition then\n        first_val\n    else\n        second |> to_it()\n    end\n"},
		{"too wide in parentheses",
			"x = if condition then first_value else (second_value |> convert())\n",
			"x =\n    if condition then\n        first_value\n    else\n        (second_value |> convert())\n    end\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Format(tc.src)
			if err != nil {
				t.Fatal(err)
			}
			if got != tc.want {
				t.Fatalf("got\n%s\nwant\n%s", got, tc.want)
			}
			if again, err := Format(got); err != nil || again != got {
				t.Fatalf("a second format gives %v\n%s", err, again)
			}
		})
	}
}
