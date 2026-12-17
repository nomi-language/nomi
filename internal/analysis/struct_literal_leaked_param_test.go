package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// A generic struct's literal whose type argument only its position gives
// (a return, an annotated binding, an argument, a list element, an outer
// literal's field) records each field's value at the instance it builds.
// `None` is an `Option<?a>` until something solves ?a, and unifying it with
// the field's `Option<List<T>>` binds ?a to `List<T>`, T the struct's own
// parameter. The literal opens T to the variable its type holds, as a call
// opens a callee's parameter, so the position's type solves the field's
// value too, and VerifyElaboration finds no type parameter of another
// declaration in it.
func TestStructLiteral_AFieldsVariableTakesTheInstanceBuilt(t *testing.T) {
	fa, nodes, errs := checkSourceNodesWithStdlib(`struct B<T>
    v: Option<List<T>>
end

struct Outer<T>
    inner: B<T>
end

struct Back<T>
    give: Option<(T) -> Int>
end

fn returned() -> B<Int>
    B{v: None}
end

fn bound() -> B<String>
    b: B<String> = B{v: None}
    b
end

fn take(b: B<Int>) -> B<Int>
    b
end

fn pass<T>(b: B<T>, _x: T) -> B<T>
    b
end

fn argument() -> B<Int>
    take(B{v: None})
end

fn generic_argument() -> B<Int>
    pass(B{v: None}, 3)
end

fn element() -> List<B<Int>>
    [B{v: None}, B{v: Some([1])}]
end

fn nested() -> Outer<Int>
    Outer{inner: B{v: None}}
end

fn function_field() -> Back<Int>
    Back{give: None}
end
`)
	expectNoStdlibErrors(t, errs)
	nones := 0
	for _, n := range nodes {
		ast.Inspect(n, func(m ast.Node) bool {
			if id, ok := m.(*ast.TypeIdent); ok && id.Name == "None" {
				nones++
				if ty := fa.ExprTypes[m]; ty == nil || analysis.ContainsTypeParam(ty) {
					t.Errorf("None at %d:%d is recorded as %v, which names a type parameter", id.Line, id.Col, ty)
				}
			}
			return true
		})
	}
	if nones != 7 {
		t.Fatalf("found %d None values, want 7", nones)
	}
	for _, v := range analysis.VerifyElaboration(fa, nodes) {
		t.Errorf("%s", v)
	}
}

// A literal with no type its position gives leaves the parameter as
// unsolved as before: its binding is still not locally determined.
func TestStructLiteral_ALeakedParameterWithNoPositionIsUndetermined(t *testing.T) {
	_, errs := checkSourceWithStdlib(`struct B<T>
    v: Option<List<T>>
end

fn later() -> Bool
    x = B{v: None}
    x == x
end
`)
	for _, e := range errs {
		if e.Message == "binding 'x' type is not locally determined: it has unsolved type parameter(s) — add an annotation (`x: T = …`) or a type argument (`f<T>(…)`)" {
			return
		}
	}
	t.Fatalf("the binding of an undetermined literal is admitted, or rejected with another message: %v", errs)
}
