package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// `List[...]` as a literal is an error at `List`, spanning it, whose help
// shows the literal without the name and whose fix deletes the name. A
// literal too long for a line is told to drop the name instead.
func TestNamedListLit_IsRefusedAtTheName(t *testing.T) {
	long := strings.Repeat(`"a long element of the list", `, 5)
	for _, tc := range []struct{ name, body, help string }{
		{"elements", "_a = List[1, 2]", "write `[1, 2]`"},
		{"empty", "_a: List<Int> = List[]", "write `[]`"},
		{"a spread", "xs = [1]\n  _a = List[..xs, 3]", "write `[..xs, 3]`"},
		{"nested in a named literal", "_a = Vector[List[1], [2]]", "write `[1]`"},
		{"an argument", "_a = List.length(List[1, 2])", "write `[1, 2]`"},
		{"where a subtype is expected", "_a: NonEmptyList<Int> = List[1, 2]", "write `[1, 2]`"},
		{"too long for a line", "_a = List[" + long + `"z"]`, "write the literal without `List`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := "fn main()\n  " + tc.body + "\nend\n"
			_, errs := checkSourceWithStdlib(src)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this, and a list literal has no named form")
			}
			if len(errs) != 1 {
				t.Fatalf("want one error, got %d: %v", len(errs), errs)
			}
			e := errs[0]
			if want := "a list literal has no name in front"; e.Message != want {
				t.Fatalf("message %q, want %q", e.Message, want)
			}
			if len(e.Hints) != 1 || e.Hints[0] != tc.help {
				t.Fatalf("help %q, want %q", e.Hints, tc.help)
			}
			if e.Code != analysis.NamedListLitCode {
				t.Errorf("code %q, want %q", e.Code, analysis.NamedListLitCode)
			}
			line, col := sourcePos(t, src, "List[")
			if e.Line != line || e.Col != col || e.EndLine != line || e.EndCol != col+4 {
				t.Errorf("span %d:%d-%d:%d, want %d:%d-%d:%d", e.Line, e.Col, e.EndLine, e.EndCol, line, col, line, col+4)
			}
			if e.Fix == nil || e.Fix.Title != "Remove `List`" || len(e.Fix.Edits) != 1 {
				t.Fatalf("fix %+v, want one edit titled Remove `List`", e.Fix)
			}
			ed := e.Fix.Edits[0]
			if ed.Text != "" || ed.Start.Line != line || ed.Start.Col != col || ed.End.Line != line || ed.End.Col != col+4 {
				t.Errorf("edit %+v, want `List` deleted", ed)
			}
		})
	}
}

// The literals that do name a collection, a type or a variant keep their
// names, and `List` keeps its other meanings: a type, and a module.
func TestNamedListLit_OtherNamesAndMeaningsAreAdmitted(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"a vector", "fn main()\n  _a = Vector[1, 2]\nend\n"},
		{"a set", "fn main()\n  _a = Set[1, 2]\nend\n"},
		{"an empty set", "fn main()\n  _a: Set<Int> = Set[]\nend\n"},
		{"a vector with a spread", "fn main()\n  v = Vector[1]\n  _a = Vector[..v, 2]\nend\n"},
		{"a map", "fn main()\n  _a = Map{\"a\" => 1}\nend\n"},
		{"an empty map", "fn main()\n  _a: Map<String, Int> = Map{}\nend\n"},
		{"a distinct type over a list", "type Ids List<Int>\n\nfn main()\n  _a = Ids[1, 2]\nend\n"},
		{"a variant with a list payload", "enum Bag\n  Items(List<Int>)\n  Empty\nend\n\nfn main()\n  _a = Bag.Items[1, 2]\nend\n"},
		{"the unnamed literal", "fn main()\n  _a = [1, 2]\nend\n"},
		{"List as a type", "fn main()\n  _a: List<Int> = [1, 2]\nend\n"},
		{"List as a module", "fn main()\n  _a = List.length([1, 2])\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if _, errs := checkSourceWithStdlib(tc.src); len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
		})
	}
}
