package lsp

import "testing"

// A placeholder `&N` of a function the slot rule forms answers with the
// function and which of its parameters the placeholder is.
func TestHover_PlaceholderFuncParameter(t *testing.T) {
	runShapeHoverCases(t, shapeHoverDecls, []shapeHoverCase{
		{"an operator's `&1`", "fn main() {\n  big = [1, 5] |> Iter.filter(▮&1 > 2) |> Iter.to_list()\n  io.inspect(big)\n}\n",
			[]string{"```nomi\n(Int) -> Bool\n```", "`&1` is the first parameter of the function `&1 > 2` forms, of type `Int`."}, nil},
		{"the second of two", "fn main() {\n  add: (Int, Int) -> Int = &1 + ▮&2\n  io.inspect(add(1, 2))\n}\n",
			[]string{"```nomi\n(Int, Int) -> Int\n```", "`&2` is the second parameter of the function `&1 + &2` forms, of type `Int`."}, nil},
		{"a reused parameter", "fn main() {\n  sq: (Int) -> Int = &1 * ▮&1\n  io.inspect(sq(3))\n}\n",
			[]string{"`&1` is the first parameter of the function `&1 * &1` forms"}, nil},
		{"a struct literal's field", "fn main() {\n  mk: (Int) -> Point = #Point{x: ▮&1, y: 0}\n  io.inspect(mk(1))\n}\n",
			[]string{"```nomi\n(Int) -> Point\n```", "of type `Int`."}, nil},
		{"a tuple's element", "fn main() {\n  pair: (Int) -> #(Int, String) = #(▮&1, \"a\")\n  io.inspect(pair(1))\n}\n",
			[]string{"```nomi\n(Int) -> #(Int, String)\n```"}, nil},
		{"a partial application's `&1` shows the parameter it leaves open", "fn main() {\n  inc = Int.max(▮&1, 0)\n  io.inspect(inc(1))\n}\n",
			[]string{"a: Int"}, []string{"parameter of the function"}},
	})
}
