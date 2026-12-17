package parser

import (
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// A dot and a lower-case name where an expression starts is an error with
// FieldShorthandCode, at the dot, naming the lambda that reads the same
// field path.
func TestFieldShorthand_IsAnErrorWithItsCode(t *testing.T) {
	cases := []struct {
		src, want string
		col       int
	}{
		{"Iter.map(users, .name)\n", "Nomi has no `.name` shorthand: to read a field in a function, write a lambda such as `fn x -> x.name`", 17},
		{"Iter.map(users, .address.city)\n", "Nomi has no `.address.city` shorthand: to read a field in a function, write a lambda such as `fn x -> x.address.city`", 17},
		{"f = .first\n", "Nomi has no `.first` shorthand: to read a field in a function, write a lambda such as `fn x -> x.first`", 5},
		{"user |> .name\n", "Nomi has no `.name` shorthand: to read a field in a function, write a lambda such as `fn x -> x.name`", 9},
	}
	for _, tc := range cases {
		t.Run(tc.src, func(t *testing.T) {
			_, errs := ParseAll(lexer.Lex(tc.src))
			if len(errs) == 0 {
				t.Fatalf("Parse(%q): the parser accepts it", tc.src)
			}
			e := errs[0]
			if e.Code != FieldShorthandCode || e.Message != tc.want || e.Line != 1 || e.Col != tc.col {
				t.Errorf("first error = %d:%d [%s] %q, want 1:%d [%s] %q", e.Line, e.Col, e.Code, e.Message, tc.col, FieldShorthandCode, tc.want)
			}
		})
	}
}

// A capitalized name after a leading dot is a `.Variant`, alone, as a call
// argument, with a payload, and in a pattern.
func TestFieldShorthand_VariantStillParses(t *testing.T) {
	if _, ok := parseExpr(t, ".Red").(*ast.DotVariant); !ok {
		t.Fatalf("`.Red` is not a DotVariant")
	}
	call, ok := parseExpr(t, "paint(shape, .Red)").(*ast.Call)
	if !ok || len(call.Args) != 2 {
		t.Fatalf("`paint(shape, .Red)` is not a two-argument call")
	}
	if v, ok := call.Args[1].(*ast.DotVariant); !ok || v.Name != "Red" {
		t.Fatalf("second argument = %#v, want the variant `.Red`", call.Args[1])
	}
	call, ok = parseExpr(t, "draw(.Circle(2.0))").(*ast.Call)
	if !ok || len(call.Args) != 1 {
		t.Fatalf("`draw(.Circle(2.0))` is not a one-argument call")
	}
	if inner, ok := call.Args[0].(*ast.Call); !ok {
		t.Fatalf("argument = %#v, want the call `.Circle(2.0)`", call.Args[0])
	} else if v, ok := inner.Func.(*ast.DotVariant); !ok || v.Name != "Circle" {
		t.Fatalf("argument's callee = %#v, want the variant `.Circle`", inner.Func)
	}
	src := "fn area(s: Shape) -> Float\n    case s\n        .Circle(r) -> r\n        .Square{side:} -> side\n    end\nend\n"
	if _, errs := ParseAll(lexer.Lex(src)); len(errs) != 0 {
		t.Fatalf("variant patterns: %v", errs)
	}
}

// A file that writes `.name` still reports the errors after it: the
// statement after it in the same body, and a later function.
func TestFieldShorthand_RecoveryReportsLaterErrors(t *testing.T) {
	src := "fn names(users: List<User>) -> List<String>\n" +
		"    Iter.map(users, .name) |> Iter.to_list()\n" +
		"    x = = 1\n" +
		"end\n" +
		"\n" +
		"fn ages(users: List<User>) -> List<Int>\n" +
		"    Iter.map(users, .age) |> Iter.to_list()\n" +
		"end\n"
	_, errs := ParseAll(lexer.Lex(src))
	want := []struct {
		line, col int
		code      string
	}{{2, 21, FieldShorthandCode}, {3, 9, ""}, {7, 21, FieldShorthandCode}}
	if len(errs) != len(want) {
		t.Fatalf("got %d errors, want %d: %v", len(errs), len(want), errs)
	}
	for i, e := range errs {
		if e.Line != want[i].line || e.Col != want[i].col || e.Code != want[i].code {
			t.Errorf("error %d = %d:%d [%s] %q, want %d:%d [%s]", i, e.Line, e.Col, e.Code, e.Message, want[i].line, want[i].col, want[i].code)
		}
	}
}
