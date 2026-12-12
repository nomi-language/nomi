package format

import "testing"

// A comment after an operand, before an operator that starts the next
// line, stays at the end of the operand's line, and the operator starts the
// next line one indent in. Every operator a line may start with does this:
// `in`, `is` and the bitwise operators as `and` and `==` do.
func TestFormat_ACommentBeforeAnOperatorOnTheNextLineStays(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"and", "ok = a // c\n        and b", ""},
		{"a comparison", "ok = a // c\n        < b", ""},
		{"is", "ok = o // c\n            is Some(_)", "ok = o // c\n        is Some(_)"},
		{"is with an or pattern", "ok = o // c\n        is (Some(_) or None)", ""},
		{"in", "ok = 1 // c\n      in xs", "ok = 1 // c\n        in xs"},
		{"a bitwise operator", "n = a // c\n        &&& b", ""},
		{"a shift and a bitwise or", "n = a // c\n        <<< b // d\n        ||| a", ""},
		{"not over is", "ok = not o // c\n        is Some(_)", ""},
		{"not over in", "ok = not 1 // c\n        in xs", ""},
		{"is, then and", "ok = o // c\n        is Some(_) // d\n        and b", ""},
		{"in, then a stage", "ok = 1 // c\n        in xs // d\n        |> Iter.to_list()", ""},
		{"a sum before is", "ok = a + b // c\n        is 3", ""},
		{"in parentheses", "ok = (o // c\n        is (Some(_) or None))", ""},
		{"a call's argument", "ok = f(o // c\n        is Some(_))", "ok = f(\n        o // c\n            is Some(_)\n    )"},
		{"an if's condition", "if o // c\n        is Some(_) then\n        1\n    else\n        2\n    end", ""},
		{"an assertion", "assert o // c\n        is Some(_)", ""},
		{"an interpolation", "s = \"a ${o // c\n        is Some(_)} b\"", ""},
		// The comment after a pipeline is the pipeline's, not its last
		// stage's: the stage writes its own comments, and writing this one
		// there too wrote it twice.
		{"a pipeline before and", "ok = xs |> List.empty?() // c\n        and b", ""},
		{"a pipeline before a comparison", "ok = xs |> List.length() // c\n        == 1", ""},
		{"a pipeline before is", "ok = xs |> List.first() // c\n        is Some(_)", ""},
		{"a pipeline before in", "ok = xs |> Iter.to_list() // c\n        in ys", ""},
		{"a pipeline's ? before a comparison", "ok = (xs |> try List.first() // c\n        == 1)", "ok = (xs |> try List.first() // c\n        == 1)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			want := tc.want
			if want == "" {
				want = tc.body
			}
			formatsKeepingMeaning(t, "fn main()\n    "+tc.body+"\nend\n", "fn main()\n    "+want+"\nend\n")
		})
	}
}
