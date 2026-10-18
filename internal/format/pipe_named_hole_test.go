package format

import "testing"

// A pipe stage's named `&1` stays where it is written, in a one-line stage,
// a stacked pipeline, and a stage a trailing `try` moves into.
func TestFormat_PipeNamedHoleStays(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{
			"fn main() {\n    s = \"x\" |> tag(1,w:&1)\n}\n",
			"fn main() {\n    s = \"x\" |> tag(1, w: &1)\n}\n",
		},
		{
			"fn main() {\n    s = \"x\"\n    |> tag(w: &1, a: 2)\n    |> String.pad_start(width: 6, s: &1)\n}\n",
			"fn main() {\n    s =\n        \"x\"\n        |> tag(w: &1, a: 2)\n        |> String.pad_start(width: 6, s: &1)\n}\n",
		},
		{
			"fn main() {\n    n = 8 |> halve(by: 2, n: &1) |> try\n}\n",
			"fn main() {\n    n = 8 |> try halve(by: 2, n: &1)\n}\n",
		},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}
