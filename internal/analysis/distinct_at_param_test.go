package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

const expectedArgsAtParamDecls = `type Ids<T> List<Option<T>> end

type Path<T> Vector<Option<T>> end

type Tags<T> Set<Option<T>> end

type Kvs<T> Map<String, Option<T>> end

type Short<T> List<Option<T>>
    when fn xs -> List.length(xs) < 4
end

struct Box<T>
    items: Ids<T>
end

fn take<T>(_x: T, ids: Ids<T>) -> Int
    Ids(xs) = ids
    List.length(xs)
end

`

// namedLiteralTypeAt is the type the checker recorded for the literal with
// a name in front that starts on the line of needle.
func namedLiteralTypeAt(t *testing.T, fa *analysis.FileAnalysis, nodes []ast.Node, src, needle string) string {
	t.Helper()
	line, _ := sourcePos(t, src, needle)
	var got string
	for _, n := range nodes {
		ast.Inspect(n, func(c ast.Node) bool {
			named := false
			switch lit := c.(type) {
			case *ast.ListLit:
				named = lit.TypeName != nil && lit.Line == line
			case *ast.MapLit:
				named = lit.TypeName != nil && lit.Line == line
			case *ast.StructLit:
				named = lit.EmptyMap && lit.Line == line
			}
			if named {
				if ty := fa.ExprTypes[c]; ty != nil {
					got = analysis.Elaborate(ty).String()
				}
			}
			return true
		})
	}
	return got
}

// An instance at a type parameter of the declaration a literal is written
// in is a decided instance there, so the named literal builds it as it
// builds any other: nothing in `None` says what `T` is, and the literal is
// an `Ids<T>` all the same.
func TestDistinctExpectedArgs_TheNamedLiteralBuildsAnInstanceAtAnEnclosingParameter(t *testing.T) {
	for _, tc := range []struct{ name, src, at, want string }{
		{"a typed binding", "fn f<T>(_x: T) -> Ids<T>\n    s: Ids<T> = Ids[None, None]\n    s\nend\n", "Ids[None", "Ids<T>"},
		{"a result", "fn f<T>(_x: T) -> Ids<T>\n    Ids[None]\nend\n", "Ids[None", "Ids<T>"},
		{"an empty list", "fn f<T>(_x: T) -> Ids<T>\n    s: Ids<T> = Ids[]\n    s\nend\n", "Ids[]", "Ids<T>"},
		{"a vector", "fn f<T>(_x: T) -> Path<T>\n    s: Path<T> = Path[None]\n    s\nend\n", "Path[None", "Path<T>"},
		{"a set", "fn f<T>(_x: T) -> Tags<T>\n    s: Tags<T> = Tags[None]\n    s\nend\n", "Tags[None", "Tags<T>"},
		{"a map", "fn f<T>(_x: T) -> Kvs<T>\n    s: Kvs<T> = Kvs{\"a\" => None}\n    s\nend\n", "Kvs{\"a\"", "Kvs<T>"},
		{"an empty map", "fn f<T>(_x: T) -> Kvs<T>\n    s: Kvs<T> = Kvs{}\n    s\nend\n", "Kvs{}", "Kvs<T>"},
		{"a field of a generic struct", "fn f<T>(_x: T) -> Box<T>\n    Box{items: Ids[None]}\nend\n", "Ids[None", "Ids<T>"},
		{"in an impl of a generic type", "impl Box<T>\n    fn empty() -> Box<T>\n        ids: Ids<T> = Ids[None]\n        Box{items: ids}\n    end\nend\n", "Ids[None", "Ids<T>"},
		{"in a lambda of a generic function", "fn f<T>(x: T) -> Int\n    g = fn ->\n        s: Ids<T> = Ids[None]\n        s\n    end\n    take(x, g())\nend\n", "Ids[None", "Ids<T>"},
		// A callee's parameter is still to be solved: the other argument
		// solves it, to the enclosing parameter or to a fixed type.
		{"an argument of a generic call", "fn f<T>(x: T) -> Int\n    take(x, Ids[None, None])\nend\n", "Ids[None", "Ids<T>"},
		{"an argument of a generic call at a fixed type", "fn f() -> Int\n    take(\"a\", Ids[None])\nend\n", "Ids[None", "Ids<String>"},
		// A fixed instance is built as before.
		{"a fixed instance in a generic function", "fn f<T>(_x: T) -> Ids<Int>\n    s: Ids<Int> = Ids[None]\n    s\nend\n", "Ids[None", "Ids<Int>"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := expectedArgsAtParamDecls + tc.src
			fa, nodes, errs := checkSubtypeNodes(src)
			if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			if got := namedLiteralTypeAt(t, fa, nodes, src, tc.at); got != tc.want {
				t.Errorf("the literal is recorded as %q, want %s", got, tc.want)
			}
		})
	}
}

// With a rule, the same literal has no type arguments to be checked at: it
// is the one error for a literal at a type parameter, and never a literal
// checked at some other type.
func TestDistinctExpectedArgs_ALiteralWithARuleAtAnEnclosingParameterIsRefused(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"a typed binding", "fn f<T>(_x: T) -> Short<T>\n    s: Short<T> = Short[None, None, None]\n    s\nend\n"},
		{"a result", "fn f<T>(_x: T) -> Short<T>\n    Short[None]\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(expectedArgsAtParamDecls + tc.src)
			errs = withoutUnusedBindingErrors(errs)
			const want = "this Short<T> literal cannot be checked when the program is compiled: `T` is a type parameter, which stands for another type at each use, and a rule is checked at the literal's type arguments"
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", want)
			}
			if len(errs) != 1 || errs[0].Message != want || errs[0].Code != analysis.OpenLiteralCode {
				t.Fatalf("errors %v, want the one %q with code %q", errs, want, analysis.OpenLiteralCode)
			}
			if len(fa.SubtypeLiterals) != 0 {
				t.Errorf("recorded %v, want no literal left for the builder", recordedChecks(fa))
			}
		})
	}
}
