package analysis_test

import (
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// A subtype of a list, vector, set or map takes the named literal (spec §3
// *Literal forms*, §4 *Literals, `try_from` and `unchecked`*): a literal
// with the subtype's name in front is the unnamed literal where the subtype
// is expected, generic or not, checked against its rules.

const subtypeNamedLitDecls = `subtype Short<T> List<T>
    when fn xs -> List.length(xs) <= 3
end

subtype Pair List<Int>
    when fn xs -> List.length(xs) == 2
end

subtype Row Vector<Int>
    when fn v -> Vector.length(v) == 3
end

subtype Trio<T> Vector<T>
    when fn v -> Vector.length(v) == 3
end

subtype Tags Set<String>
    when fn s -> Set.size(s) > 0
end

subtype Scores Map<String, Int>
    when fn m -> Map.size(m) < 5
end

subtype Few<K, V> Map<K, V>
    when fn m -> Map.size(m) <= 2
end

subtype Tiny<T> Short<T>
    when fn xs -> List.length(xs) <= 1
end

subtype Sorted<T> List<T> where T: Comparable
    when fn xs -> Iter.sort(xs) == xs
end

subtype Port Int
    when fn n -> n > 0
end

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
	fa, _, errs := checkSubtypeNodes(src)
	return fa, errs
}

// checkSubtypeNodes is checkSubtypeLits that also answers the file's
// nodes, the generated functions among them.
func checkSubtypeNodes(src string) (*analysis.FileAnalysis, []ast.Node, []analysis.TypeError) {
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(src))
	nodes, _ = analysis.LowerDerives(nodes)
	nodes = analysis.SynthesizeUniversalDebug(nodes)
	lib := loadStd()
	fa := analysis.BuildFileWithStdlib(nodes, lib.Primitives, lib.Modules, "", nil)
	analysis.AttachStdlibProjectImpls(fa, lib.Files)
	all := append([]analysis.TypeError(nil), fa.TypeErrors...)
	all = append(all, analysis.BuildTypes(fa, nodes)...)
	all = append(all, analysis.CheckTypes(fa, nodes)...)
	return fa, nodes, all
}

// Each literal with a subtype's name in front checks, and is recorded for
// the check of its rules at the type arguments its elements or its position
// give it (FileAnalysis.SubtypeLiterals), as the unnamed literal where the
// subtype is expected is.
func TestSubtypeNamedLit_BuildsTheSubtype(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		types      []string
	}{
		{"a generic subtype of a list", "_a = Short[1, 2]", []string{"Short<Int>"}},
		{"a generic subtype where an instance is expected", "_a: Short<PositiveInt> = Short[1, 2]", []string{"PositiveInt", "PositiveInt", "Short<PositiveInt>"}},
		{"an empty literal of a generic subtype of a list", "_a: Short<String> = Short[]", []string{"Short<String>"}},
		{"a subtype of a list", "_a = Pair[1, 2]", []string{"Pair"}},
		{"a subtype of a list where its base is expected", "_a: List<Int> = Pair[1, 2]", []string{"Pair"}},
		{"a subtype of a vector", "_a = Row[1, 2, 3]", []string{"Row"}},
		{"a generic subtype of a vector", "_a = Trio[1, 2, 3]", []string{"Trio<Int>"}},
		{"a subtype of a set", `_a = Tags["a"]`, []string{"Tags"}},
		{"a subtype of a map", `_a = Scores{"a" => 1}`, []string{"Scores"}},
		{"an empty literal of a subtype of a map", "_a = Scores{}", []string{"Scores"}},
		{"a generic subtype of a map", `_a = Few{"a" => 1}`, []string{"Few<String, Int>"}},
		{"an empty literal of a generic subtype of a map", "_a: Few<String, Int> = Few{}", []string{"Few<String, Int>"}},
		{"a generic subtype of a generic subtype", "_a = Tiny[1]", []string{"Tiny<Int>"}},
		{"a generic subtype with a bound", "_a = Sorted[1, 2]", []string{"Sorted<Int>"}},
		{"a std subtype", "_a = NonEmptyList[1, 2]", []string{"NonEmptyList<Int>"}},
		{"a std subtype of a vector", "_a = NonEmptyVector[1]", []string{"NonEmptyVector<Int>"}},
		{"a std subtype of a set", `_a = NonEmptySet["a"]`, []string{"NonEmptySet<String>"}},
		{"a std subtype of a map", `_a = NonEmptyMap{"a" => 1}`, []string{"NonEmptyMap<String, Int>"}},
		{"an argument", `_a = count(Short["a"])`, []string{"Short<String>"}},
		{"a map argument", `_a = size(Few{"a" => 1})`, []string{"Few<String, Int>"}},
		{"an element of a literal", "_a: List<Short<Int>> = [Short[1], [2]]", []string{"Short<Int>", "Short<Int>"}},
		{"an argument of a generic call", "_a: Option<Short<PositiveInt>> = Some(Short[1])", []string{"PositiveInt", "Short<PositiveInt>"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := subtypeNamedLitDecls + "fn main()\n    " + tc.body + "\nend\n"
			fa, errs := checkSubtypeLits(src)
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this, and a subtype of a collection takes the named literal: %v", errs)
			}
			var got []string
			for _, rec := range fa.SubtypeLiterals {
				got = append(got, analysis.Elaborate(rec.Type).String())
			}
			slices.Sort(got)
			if strings.Join(got, ", ") != strings.Join(tc.types, ", ") {
				t.Fatalf("recorded literals of %q, want %q", got, tc.types)
			}
		})
	}
}

// A literal of a std non-empty collection that holds something by its shape
// needs no literal elements, named as unnamed.
func TestSubtypeNamedLit_AStdNonEmptyLiteralHoldsSomethingByItsShape(t *testing.T) {
	src := "fn first(xs: NonEmptyList<Int>) -> Int\n    NonEmptyList.first(xs)\nend\n\n" +
		"fn f(n: Int) -> Int\n    first(NonEmptyList[n, n + 1])\nend\n"
	if _, errs := checkSubtypeLits(src); len(errs) != 0 {
		t.Fatalf("the checker rejects this, and the literal writes two elements: %v", errs)
	}
}

// A named literal of a subtype is checked as the unnamed one where the
// subtype is expected: an element that is no literal, an element of
// another type and an empty literal nothing gives type arguments are each
// that literal's one error.
func TestSubtypeNamedLit_IsCheckedAsTheLiteralWhereTheSubtypeIsExpected(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"an element computed when the program runs", "fn f(n: Int) -> Short<Int>\n    Short[1, n]\nend\n",
			"Short is a subtype: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not"},
		{"a map value computed when the program runs", "fn f(n: Int) -> Scores\n    Scores{\"a\" => n}\nend\n",
			"Scores is a subtype: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not"},
		{"an element of another type", "fn f() -> Pair\n    Pair[1, \"a\"]\nend\n",
			"list element type mismatch: expected Int, got String"},
		{"an empty std literal", "fn f() -> Int\n    xs = NonEmptyList[]\n    List.length(xs)\nend\n",
			"binding 'xs' type is not locally determined: it has unsolved type parameter(s) — add an annotation (`xs: T = …`) or a type argument (`f<T>(…)`)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(subtypeNamedLitDecls + tc.src)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want one reading %q", errs, tc.want)
			}
		})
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
		{"a type over a list", "type Ids List<Int> end\n\nfn main()\n    _a = Ids[1, 2]\nend\n"},
		{"a generic type over a list", "type Box<T> List<T> end\n\nfn main()\n    _a = Box[1, 2]\nend\n"},
		{"a validated type over a list", "type Checked List<Int>\n    when fn xs -> List.length(xs) <= 3\nend\n\nfn main()\n    _a = Checked[1, 2]\nend\n"},
		{"a generic validated type over a list", "type Checked<T> List<T>\n    when fn xs -> List.length(xs) <= 3\nend\n\nfn main()\n    _a = Checked[1, 2]\nend\n"},
		{"a validated type over a map", "type Kvs Map<String, Int>\n    when fn m -> Map.size(m) < 3\nend\n\nfn main()\n    _a = Kvs{\"a\" => 1}\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if _, errs := checkSubtypeLits(tc.src); len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
		})
	}
	for _, tc := range []struct{ name, body, want string }{
		{"a subtype of an Int before brackets", "_a = Port[1]",
			"Port is a subtype of Int, which is no list, vector or set; `Port[...]` requires a subtype of one"},
		{"a subtype of a map before brackets", "_a = Scores[1]",
			"Scores is a subtype of Map<String, Int>, which is no list, vector or set; `Scores[...]` requires a subtype of one"},
		{"a subtype of a list before braces", `_a = Pair{"a" => 1}`,
			"Pair is a subtype of List<Int>, which is no map; `Pair{...}` requires a subtype of one"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(subtypeNamedLitDecls + "fn main()\n    " + tc.body + "\nend\n")
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the first to read %q", errs, tc.want)
			}
		})
	}
}
