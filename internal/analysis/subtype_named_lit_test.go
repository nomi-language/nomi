package analysis_test

import (
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// A subtype has no named literal (spec §4 *Literals, `try_from` and
// `unchecked`*): a literal with a subtype's name in front is an error at
// the name, and a literal of a subtype is the unnamed literal where the
// subtype is expected or the argument of its call form, generic or not.

const subtypeNamedLitDecls = `subtype Short<T> List<T> when fn xs -> List.length(xs) <= 3

subtype Pair List<Int> when fn xs -> List.length(xs) == 2

subtype Row Vector<Int> when fn v -> Vector.length(v) == 3

subtype Trio<T> Vector<T> when fn v -> Vector.length(v) == 3

subtype Tags Set<String> when fn s -> Set.size(s) > 0

subtype Scores Map<String, Int> when fn m -> Map.size(m) < 5

subtype Few<K, V> Map<K, V> when fn m -> Map.size(m) <= 2

subtype Tiny<T> Short<T> when fn xs -> List.length(xs) <= 1

subtype Sorted<T> List<T> where T: Comparable when fn xs -> Iter.sort(xs) == xs

subtype Port Int when fn n -> n > 0

fn count<T>(xs: Short<T>) -> Int
    List.length(xs)
end

fn size(m: Few<String, Int>) -> Int
    Map.size(m)
end

`

// checkSubtypeLits checks src as written, with what the front end writes
// for its declarations, the subtypes' `try_from` among them, and answers
// the analysis with its errors.
func checkSubtypeLits(src string) (*analysis.FileAnalysis, []analysis.TypeError) {
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(src))
	nodes, _ = analysis.LowerDerives(nodes)
	nodes = analysis.SynthesizeUniversalDebug(nodes)
	lib := loadStd()
	fa := analysis.BuildFileWithStdlib(nodes, lib.Primitives, lib.Modules, "", nil)
	analysis.AttachStdlibProjectImpls(fa, lib.Files)
	all := append([]analysis.TypeError(nil), fa.TypeErrors...)
	all = append(all, analysis.BuildTypes(fa, nodes)...)
	all = append(all, analysis.CheckTypes(fa, nodes)...)
	return fa, all
}

// Each literal with a subtype's name in front is one error at the name,
// spanning it, whose help writes the subtype's call form on the literal and
// whose fix puts the literal in the call form's parentheses. The fixed
// program checks.
func TestSubtypeNamedLit_IsRefusedAtTheName(t *testing.T) {
	long := strings.Repeat(`"a long element of the list", `, 5)
	for _, tc := range []struct{ name, body, head, call, fixed string }{
		{"a generic subtype of a list", "_a = Short[1, 2]", "Short", "Short([1, 2])", "_a = Short([1, 2])"},
		{"a generic subtype at written arguments", "_a: Short<Int> = Short[1, 2]", "Short", "Short([1, 2])", "_a: Short<Int> = Short([1, 2])"},
		{"a subtype of a list", "_a = Pair[1, 2]", "Pair", "Pair([1, 2])", "_a = Pair([1, 2])"},
		{"a subtype of a vector", "_a = Row[1, 2, 3]", "Row", "Row([1, 2, 3])", "_a = Row([1, 2, 3])"},
		{"a generic subtype of a vector", "_a = Trio[1, 2, 3]", "Trio", "Trio([1, 2, 3])", "_a = Trio([1, 2, 3])"},
		{"a subtype of a set", `_a = Tags["a"]`, "Tags", `Tags(["a"])`, `_a = Tags(["a"])`},
		{"a subtype of a map", `_a = Scores{"a" => 1}`, "Scores", `Scores({"a" => 1})`, `_a = Scores({"a" => 1})`},
		{"an empty literal of a subtype of a map", "_a = Scores{}", "Scores", "Scores({})", "_a = Scores({})"},
		{"a generic subtype of a map", `_a = Few{"a" => 1}`, "Few", `Few({"a" => 1})`, `_a = Few({"a" => 1})`},
		{"an empty literal of a generic subtype of a map", "_a: Few<String, Int> = Few{}", "Few", "Few({})", "_a: Few<String, Int> = Few({})"},
		{"a generic subtype of a generic subtype", "_a = Tiny[1]", "Tiny", "Tiny([1])", "_a = Tiny([1])"},
		{"a generic subtype with a bound", "_a = Sorted[1, 2]", "Sorted", "Sorted([1, 2])", "_a = Sorted([1, 2])"},
		{"a std subtype", "_a = NonEmptyList[1, 2]", "NonEmptyList", "NonEmptyList([1, 2])", "_a = NonEmptyList([1, 2])"},
		{"an argument", `_a = count(Short["a"])`, "Short", `Short(["a"])`, `_a = count(Short(["a"]))`},
		{"a map argument", `_a = size(Few{"a" => 1})`, "Few", `Few({"a" => 1})`, `_a = size(Few({"a" => 1}))`},
		{"an element of a literal", "_a: List<Short<Int>> = [Short[1], [2]]", "Short", "Short([1])", "_a: List<Short<Int>> = [Short([1]), [2]]"},
		{"a literal too long for a line", "_a = Short[" + long + `"z"]`, "Short", "Short(...)", "_a = Short([" + long + `"z"])`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := subtypeNamedLitDecls + "fn main()\n    " + tc.body + "\nend\n"
			_, errs := checkSubtypeLits(src)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this, and a subtype has no named literal")
			}
			if len(errs) != 1 {
				t.Fatalf("want one error, got %d: %v", len(errs), errs)
			}
			e := errs[0]
			if want := "`" + tc.head + "` is a subtype and has no named literal: its call form `" + tc.head + "(...)` takes the literal"; e.Message != want {
				t.Fatalf("message %q, want %q", e.Message, want)
			}
			help := "write `" + tc.call + "`, which is checked as a " + tc.head + " when the program is compiled"
			if len(e.Hints) != 1 || e.Hints[0] != help {
				t.Fatalf("help %q, want %q", e.Hints, help)
			}
			if e.Code != analysis.SubtypeNamedLitCode {
				t.Errorf("code %q, want %q", e.Code, analysis.SubtypeNamedLitCode)
			}
			open := "["
			if strings.Contains(tc.body, tc.head+"{") {
				open = "{"
			}
			line, col := sourcePos(t, src, tc.head+open)
			end := col + len(tc.head)
			if e.Line != line || e.Col != col || e.EndLine != line || e.EndCol != end {
				t.Errorf("span %d:%d-%d:%d, want %d:%d-%d:%d", e.Line, e.Col, e.EndLine, e.EndCol, line, col, line, end)
			}
			if title := "Write `" + tc.head + "(...)`"; e.Fix == nil || e.Fix.Title != title || len(e.Fix.Edits) != 2 {
				t.Fatalf("fix %+v, want two edits titled %s", e.Fix, title)
			}
			fixed := applyFix(t, src, e.Fix)
			if want := strings.Replace(src, tc.body, tc.fixed, 1); fixed != want {
				t.Fatalf("the fix writes\n%s\nwant\n%s", fixed, want)
			}
			if _, errs := checkSubtypeLits(fixed); len(errs) != 0 {
				t.Fatalf("the fixed program does not check: %v\n%s", errs, fixed)
			}
		})
	}
}

// A literal with a subtype's name in front whose element is no literal is
// reported at the name and at the element, as the call form's is.
func TestSubtypeNamedLit_IsCheckedAsTheLiteralWhereTheSubtypeIsExpected(t *testing.T) {
	src := subtypeNamedLitDecls + "fn f(n: Int) -> Short<Int>\n    Short[1, n]\nend\n"
	_, errs := checkSubtypeLits(src)
	want := []string{
		"`Short` is a subtype and has no named literal: its call form `Short(...)` takes the literal",
		"Short is a subtype: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not",
	}
	if len(errs) != len(want) {
		t.Fatalf("want %d errors, got %d: %v", len(want), len(errs), errs)
	}
	for i, e := range errs {
		if e.Message != want[i] {
			t.Errorf("error %d reads %q, want %q", i, e.Message, want[i])
		}
	}
}

// The forms the spec gives a literal of a subtype of a collection are
// admitted for a generic subtype as for any other, and each is recorded
// for the check of its rule at the literal's type arguments
// (FileAnalysis.SubtypeLiterals): the unnamed literal where the subtype is
// expected, a literal headed by the collection's name, the call form, an
// argument, and a literal nested in another.
func TestSubtypeNamedLit_TheLiteralsOfAGenericSubtypeAreRecorded(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		types      []string
	}{
		{"an annotated list", "_a: Short<Int> = [1, 2]", []string{"Short<Int>"}},
		{"an annotated empty list", "_a: Short<String> = []", []string{"Short<String>"}},
		{"the call form", "_a = Short([1, 2])", []string{"Short<Int>"}},
		{"an argument", `_a = count(["a", "b"])`, []string{"Short<String>"}},
		{"an annotated vector", "_a: Trio<Int> = [1, 2, 3]", []string{"Trio<Int>"}},
		{"a vector headed by its collection", "_a: Trio<Int> = Vector[1, 2, 3]", []string{"Trio<Int>"}},
		{"the call form on a headed vector", "_a = Trio(Vector[1, 2, 3])", []string{"Trio<Int>"}},
		{"an annotated set", `_a: NonEmptySet<String> = Set["a"]`, []string{"NonEmptySet<String>"}},
		{"an annotated map", `_a: Few<String, Int> = {"a" => 1}`, []string{"Few<String, Int>"}},
		{"an annotated empty map", "_a: Few<String, Int> = {}", []string{"Few<String, Int>"}},
		{"the call form on a map", `_a = Few({"a" => 1})`, []string{"Few<String, Int>"}},
		{"a map argument", `_a = size({"a" => 1, "b" => 2})`, []string{"Few<String, Int>"}},
		{"a generic subtype of a generic subtype", `_a: Tiny<String> = ["x"]`, []string{"Tiny<String>"}},
		{"a rule that calls a std generic function", "_a: Sorted<Int> = [1, 2, 3]", []string{"Sorted<Int>"}},
		{"elements of a list", "_a: List<Short<Int>> = [[1], [2, 3]]", []string{"Short<Int>", "Short<Int>"}},
		{"a value of a map", `_a: Map<String, Short<Int>> = {"a" => [1]}`, []string{"Short<Int>"}},
		{"an element of a tuple", `_a: (Short<Int>, Few<String, Int>) = ([1], {"a" => 1})`, []string{"Few<String, Int>", "Short<Int>"}},
		{"an argument of a generic call", "_a: Option<Short<Int>> = Some([1])", []string{"Short<Int>"}},
		{"a subtype of a subtype's elements", "_a: Short<Short<Int>> = [[1], [2]]", []string{"Short<Int>", "Short<Int>", "Short<Short<Int>>"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := subtypeNamedLitDecls + "fn main()\n    " + tc.body + "\nend\n"
			fa, errs := checkSubtypeLits(src)
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			var got []string
			for _, rec := range fa.SubtypeLiterals {
				got = append(got, analysis.Elaborate(rec.Type).String())
				if len(rec.Steps) == 0 {
					t.Errorf("the %s literal has no rule to check", analysis.Elaborate(rec.Type))
				}
				for _, step := range rec.Steps {
					if step.Check == nil && step.TryFrom == nil {
						t.Errorf("the %s literal's check against %s names no `try_from`", analysis.Elaborate(rec.Type), step.Type)
					}
				}
			}
			slices.Sort(got)
			if strings.Join(got, ", ") != strings.Join(tc.types, ", ") {
				t.Fatalf("recorded literals of %q, want %q", got, tc.types)
			}
		})
	}
}

// The names that do head a literal keep it: a type over a collection, with
// a rule or without, builds itself from the elements. A subtype of another
// shape than the literal's is reported as any type the literal does not
// fit.
func TestSubtypeNamedLit_OtherNamesKeepTheirMeaning(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"a type over a list", "type Ids List<Int>\n\nfn main()\n    _a = Ids[1, 2]\nend\n"},
		{"a generic type over a list", "type Box<T> List<T>\n\nfn main()\n    _a = Box[1, 2]\nend\n"},
		{"a validated type over a list", "type Checked List<Int> when fn xs -> List.length(xs) <= 3\n\nfn main()\n    _a = Checked[1, 2]\nend\n"},
		{"a generic validated type over a list", "type Checked<T> List<T> when fn xs -> List.length(xs) <= 3\n\nfn main()\n    _a = Checked[1, 2]\nend\n"},
		{"a validated type over a map", "type Kvs Map<String, Int> when fn m -> Map.size(m) < 3\n\nfn main()\n    _a = Kvs{\"a\" => 1}\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if _, errs := checkSubtypeLits(tc.src); len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
		})
	}
	for _, tc := range []struct{ name, body, want string }{
		{"a subtype of an Int before brackets", "_a = Port[1]",
			"Port wraps Int, not a list; type-prefixed list literal requires `type Port List<T>`"},
		{"a subtype of a map before brackets", "_a = Scores[1]",
			"Scores wraps Map<String, Int>, not a list; type-prefixed list literal requires `type Scores List<T>`"},
		{"a subtype of a list before braces", `_a = Pair{"a" => 1}`,
			"Pair wraps List<Int>, not a map; type-prefixed map literal requires `type Pair Map<K, V>`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(subtypeNamedLitDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the first to read %q", errs, tc.want)
			}
			if errs[0].Code == analysis.SubtypeNamedLitCode {
				t.Errorf("the error carries %q, whose fix would write a call form that does not check", errs[0].Code)
			}
		})
	}
}
