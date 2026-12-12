package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// A generic struct's field default is checked once, in terms of the struct's
// type parameters: an empty literal given to a generic call there is recorded
// at the struct's `T`, the type the builder reads at each instance.
func TestGenericFieldDefault_AnEmptyLiteralIsRecordedAtTheParameter(t *testing.T) {
	const decls = `type Short<T> List<T>
    when fn xs -> List.length(xs) < 4
end

fn wrap<T>(xs: List<T>) -> Option<List<T>>
    Some(xs)
end

`
	for _, tc := range []struct{ name, field, want string }{
		{"the empty list alone", "items: List<T> = []", "List<T>"},
		{"given to a validated type's option_from", "items: Option<Short<T>> = Short.option_from([])", "List<T>"},
		{"given to a generic function", "items: Option<List<T>> = wrap([])", "List<T>"},
		{"the empty map alone", "items: Map<String, T> = {}", "Map<String, T>"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := decls + "struct Bag<T>\n    " + tc.field + "\n    n: Int = 0\nend\n\nfn main()\n    b: Bag<String> = Bag{n: 1}\n    dbg b\nend\n"
			fa, nodes, errs := checkSubtypeNodes(src)
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			var empty ast.Node
			for _, n := range nodes {
				sd, ok := n.(*ast.StructDef)
				if !ok || sd.Name != "Bag" {
					continue
				}
				ast.Inspect(sd, func(c ast.Node) bool {
					switch lit := c.(type) {
					case *ast.ListLit:
						if len(lit.Items) == 0 {
							empty = lit
						}
					case *ast.MapLit:
						if len(lit.Entries) == 0 {
							empty = lit
						}
					case *ast.StructLit:
						// `{}` is a brace literal with no entries.
						if lit.TypeName == nil && len(lit.Fields) == 0 {
							empty = lit
						}
					}
					return true
				})
			}
			if empty == nil {
				t.Fatal("the field default holds no empty literal")
			}
			got := fa.ExprTypes[empty]
			if got == nil {
				t.Fatal("the checker recorded no type for the empty literal")
			}
			if s := analysis.Elaborate(got).String(); s != tc.want {
				t.Errorf("the empty literal is recorded as %s, want %s", s, tc.want)
			}
		})
	}
}
