package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// unwrapDecls are the declarations the postfix `!` cases read.
const unwrapDecls = `struct User
    name: String
    nickname: Option<String>
end

fn half(n: Int) -> Result<Int, String>
    if Int.remainder(n, 2) == 0 then
        Ok(n / 2)
    else
        Err("odd")
    end
end

fn found(n: Int) -> Option<String>
    if n > 0 then Some("yes") else None
end

fn count(n: Int) -> Int
    n
end

fn small?(n: Int) -> Bool
    n < 10
end
`

// A postfix `!`'s type is the payload of the Result's Ok or the Option's
// Some, on a call, a pipe stage, a field, a binding or a group.
func TestUnwrap_IsThePayloadsType(t *testing.T) {
	src := unwrapDecls + `
fn main()
    u = User{name: "a", nickname: Some("b")}
    option = found(2)
    a = must half(4)
    b = must found(1)
    c = 8 |> must half()
    d = must Map.get({"k" => 1.5}, "k")
    e = "3" |> must String.to_int() |> Int.abs()
    f = must u.nickname
    g = must option
    h = must (8 |> half()) + 1
    _ = (a, b, c, d, e, f, g, h)
end
`
	fa, errs := checkSourceWithStdlib(src)
	if len(errs) > 0 {
		t.Fatalf("errors: %v", errs)
	}
	want := map[string]string{"a": "Int", "b": "String", "c": "Int", "d": "Float", "e": "NonNegativeInt", "f": "String", "g": "String", "h": "Int"}
	got := map[string]string{}
	for n := range fa.ExprTypes {
		if b, ok := n.(*ast.Binding); ok {
			if ty := fa.ExprTypes[b.Value]; ty != nil {
				got[b.Name] = ty.String()
			}
		}
	}
	for name, ty := range want {
		if got[name] != ty {
			t.Errorf("%s: %q, want %s", name, got[name], ty)
		}
	}
}

// A `must` on anything but a Result or an Option is an error at the `must`;
// on a Bool, its hint says to write an assertion. `try` over a `must` whose
// payload is not a Result or an Option is `try`'s own error.
func TestUnwrap_RejectsOtherTypes(t *testing.T) {
	cases := []struct {
		body, msg, hint string
		col             int
	}{
		{"    _ = must count(1)", "`must` unwraps a Result or an Option, and `count(1)` is Int", "remove the `must`", 9},
		{"    _ = must small?(1)", "`must` unwraps a Result or an Option, and `small?(1)` is Bool", "write `assert small?(1)`", 9},
		{"    _ = [1] |> must Iter.sum()", "`must` unwraps a Result or an Option, and `[1] |> Iter.sum()` is Int", "remove the `must`", 16},
	}
	for _, tc := range cases {
		_, errs := checkSourceWithStdlib(unwrapDecls + "\nfn main()\n" + tc.body + "\nend\n")
		var hit bool
		for _, e := range errs {
			if e.Message == tc.msg {
				hit = true
				if e.Col != tc.col || len(e.Hints) == 0 || !strings.Contains(e.Hints[0], tc.hint) {
					t.Errorf("%s: at column %d with hints %q, want column %d and %q", tc.body, e.Col, e.Hints, tc.col, tc.hint)
				}
			}
		}
		if !hit {
			t.Errorf("%s: no %q in %v", tc.body, tc.msg, errs)
		}
	}
	_, errs := checkSourceWithStdlib(unwrapDecls + "\nfn g() -> Result<Int, String>\n    Ok(try (must half(4)))\nend\n")
	var tryErr bool
	for _, e := range errs {
		tryErr = tryErr || strings.Contains(e.Message, "`try` requires a Result or Option, got Int")
	}
	if !tryErr {
		t.Errorf("`(half(4)!)?`: %v", errs)
	}
}
