package format

import "testing"

// A comment waiting for the end of its line (LineSuffix) cannot end a line
// that ends in a binding's `=`: `A([1, ..]) = // c` does not parse. It ends
// the value's first line instead. The comment below is written after a bare
// `..` whose list holds a literal before it, where the parser leaves it on
// the literal, written after it, and the pipeline value breaks after the
// `=`.
func TestFormat_CommentDoesNotEndABindingsEqualsLine(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{
			"fn main()\n    A([1, .. // c\n    ]) = 0\n    |> f\nend\n",
			"fn main()\n    A([1, ..]) =\n        0 // c\n        |> f\nend\n",
		},
		{
			"begin\nA([0,..//0\n])=0\n|>0/00\nend\n",
			"begin\n    A([0, ..]) =\n        0 //0\n        |> 0 / 00\nend\n",
		},
	} {
		formatsKeepingMeaning(t, c.src, c.want)
	}
}
