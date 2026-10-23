package parser

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// A struct pattern's or literal's fields are separated by commas. A line
// break alone does not separate them, so two fields with no comma between
// them are an error at the second, naming the first.
func TestStructFields_NoCommaIsRejected(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"renamed pattern field", "x = case r {\n    #{err: a b} -> 0\n}\n", "line 2, col 14: expected `,` or `}` after the field `err`"},
		{"punned pattern fields", "x = case p {\n    #Point{x y} -> 0\n}\n", "line 2, col 14: expected `,` or `}` after the field `x`"},
		{"nested pattern field", "x = case p {\n    #Point{x: #(a, b) y} -> 0\n}\n", "line 2, col 23: expected `,` or `}` after the field `x`"},
		{"pattern fields on two lines", "x = case p {\n    #Point{\n        x\n        y\n    } -> 0\n}\n", "line 4, col 9: expected `,` or `}` after the field `x`"},
		{"destructure", "#{a b} = p\n", "line 1, col 5: expected `,` or `}` after the field `a`"},
		{"renamed destructure field", "#{x: c y} = p\n", "line 1, col 8: expected `,` or `}` after the field `x`"},
		{"named literal", "q = #Point{x: 1 y: 2}\n", "line 1, col 17: expected `,` or `}` after the field `x`"},
		{"punned named literal", "q = #Point{x y}\n", "line 1, col 14: expected `,` or `}` after the field `x`"},
		{"named literal on two lines", "q = #Point{\n    x: 1\n    y: 2\n}\n", "line 3, col 5: expected `,` or `}` after the field `x`"},
		{"anonymous literal", "q = #{x: 1 y: 2}\n", "line 1, col 12: expected `,` or `}` after the field `x`"},
	} {
		err := parseError(t, tc.src)
		if !strings.Contains(err.Error(), tc.want) {
			t.Errorf("%s: got %q, want %q", tc.name, err, tc.want)
		}
	}
}

// Commas, a trailing comma, and one field per line with a comma after
// each (the layout `nomi fmt` writes) all parse, as does a struct update
// whose fields stack on lines of their own.
func TestStructFields_CommasAreAccepted(t *testing.T) {
	for _, tc := range []struct {
		name, src string
		fields    int
	}{
		{"pattern", "x = case p {\n    #Point{x, y: b} -> 0\n}\n", 2},
		{"pattern with a trailing comma", "x = case p {\n    #Point{x, y,} -> 0\n}\n", 2},
		{"anonymous pattern", "x = case r {\n    #{err: a, b} -> 0\n}\n", 2},
		{"pattern one field per line", "x = case p {\n    #Point{\n        x,\n        y,\n    } -> 0\n}\n", 2},
		{"pattern with no comma before its brace", "x = case p {\n    #Point{\n        x,\n        y\n    } -> 0\n}\n", 2},
		{"pattern with a comment between fields", "x = case p {\n    #Point{\n        x, // first\n        // then\n        y,\n    } -> 0\n}\n", 2},
		{"destructure", "#{a, b: c} = p\n", 2},
		{"destructure one field per line", "#{\n    a,\n    b,\n} = p\n", 2},
		{"named literal", "q = #Point{x: 1, y}\n", 2},
		{"named literal one field per line", "q = #Point{\n    x: 1,\n    y: 2,\n}\n", 2},
		{"anonymous literal with a trailing comma", "q = #{x: 1, y: 2,}\n", 2},
		{"struct update stacked", "q = #{\n    ..base\n    x: 9\n    y: 1\n}\n", 2},
	} {
		nodes := parse(t, tc.src)
		got := -1
		for _, n := range nodes {
			ast.Inspect(n, func(n ast.Node) bool {
				if got >= 0 {
					return false
				}
				switch n := n.(type) {
				case *ast.StructPattern:
					got = len(n.Fields)
				case *ast.StructDestructure:
					got = len(n.Fields)
				case *ast.StructLit:
					got = len(n.Fields)
				}
				return got < 0
			})
		}
		if got != tc.fields {
			t.Errorf("%s: got %d fields, want %d", tc.name, got, tc.fields)
		}
	}
}
