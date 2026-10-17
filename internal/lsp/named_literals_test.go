package lsp

import "testing"

// Inside a collection literal, the cursor is where a value goes: an element
// of `Vector[` or `Set[`, a key or a value of `Map{`. The names in scope are
// offered there, and no struct field is.
func TestCompletion_InsideNamedCollectionLiteralsOffersValues(t *testing.T) {
	const decls = "struct Point {\n    x: Int\n    y: Int\n}\n\n"
	for _, src := range []string{
		"fn f(count: Int) -> Vector<Int> {\n    Vector[1, co‸]\n}\n",
		"fn f(count: Int) -> Set<Int> {\n    Set[co‸]\n}\n",
		"fn f(count: Int) -> Map<Int, Int> {\n    Map{co‸}\n}\n",
		"fn f(count: Int) -> Map<Int, Int> {\n    Map{1 => co‸}\n}\n",
		"fn f(count: Int, m: Map<Int, Int>) -> Map<Int, Int> {\n    Map{..m, co‸}\n}\n",
	} {
		items := complete(t, decls+src)
		labelsInclude(t, items, "count")
		labelsExclude(t, items, "x", "y")
	}
}

// The head of a collection literal is a reference to the type it names, so
// hover and semantic tokens read `Vector`, `Set` and `Map` as types.
func TestHover_NamedCollectionLiteralHeads(t *testing.T) {
	for _, tc := range []struct{ src, want string }{
		{"fn f() -> Vector<Int> {\n    ▮Vector[1]\n}\n", "Vector"},
		{"fn f() -> Set<Int> {\n    ▮Set[1]\n}\n", "Set"},
		{"fn f() -> Map<Int, Int> {\n    ▮Map{1 => 2}\n}\n", "Map"},
	} {
		input, pos := hoverMarkerPosition(t, tc.src)
		s := NewServer()
		s.docs.Open("file:///heads.nomi", input)
		sym := s.docs.Get("file:///heads.nomi").Analysis.SymbolAt(pos)
		if sym == nil || sym.Name != tc.want {
			t.Errorf("%q: symbol at the head = %v, want %s", tc.src, sym, tc.want)
		}
	}
}

// A `#{` where a struct is expected offers its fields, as `Point{` does.
func TestCompletion_HashBraceOffersTheExpectedStructsFields(t *testing.T) {
	const decls = "struct Point {\n    x: Int\n    y: Int\n}\n\n"
	items := complete(t, decls+"fn f() -> Point {\n    #{x: 1, ‸}\n}\n")
	labelsInclude(t, items, "y")
	labelsExclude(t, items, "x")
}
