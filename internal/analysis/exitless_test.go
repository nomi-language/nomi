package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// An early exit written directly in an expression no function encloses (a
// `once` initializer, a parameter default, a field default) has nothing to
// exit, and is an error at the exit.
func TestExitless_EarlyExitWithNoFunctionIsRejected(t *testing.T) {
	cases := []struct {
		name, src string
		line, col int
		msg, hint string
	}{
		{
			name: "try in a once",
			src: `once n = try Ok(3)

fn f() -> Result<Int, String>
    Ok(n)
end`,
			line: 1, col: 10,
			msg:  "`try` cannot be used in the initializer of `once n`: a `once` has no function to return from",
			hint: "bind the Result or Option and handle it where `n` is read, or compute the value inside a function",
		},
		{
			// Read from a function whose own return type would admit the
			// `?`: the once is checked from its read, and the reader's
			// boundary must not count.
			name: "try stage in a once read above it",
			src: `fn f() -> Option<Int>
    Some(n)
end

once n = try Some(3)`,
			line: 5, col: 10,
			msg: "`try` cannot be used in the initializer of `once n`",
		},
		{
			name: "try in a once block",
			src: `once n = begin
    x = if True then try Some(3) else 4
    x + 1
end`,
			line: 2, col: 22,
			msg: "`try` cannot be used in the initializer of `once n`",
		},
		{
			name: "return in a once",
			src: `once n = begin
    if True then
        return 3
    end
    4
end`,
			line: 3, col: 9,
			msg:  "`return` cannot be used in the initializer of `once n`: a `once` has no function to return from",
			hint: "give each branch of an `if` or `case` its own value instead of exiting",
		},
		{
			name: "break in a once",
			src: `once n = begin
    if True then
        break
    end
    4
end`,
			line: 3, col: 9,
			msg: "`break` cannot be used in the initializer of `once n`",
		},
		{
			name: "continue in a once",
			src: `once n = begin
    if True then
        continue
    end
    4
end`,
			line: 3, col: 9,
			msg: "`continue` cannot be used in the initializer of `once n`",
		},
		{
			name: "assert in a once",
			src: `once n = begin
    assert 1 == 1
    4
end`,
			line: 2, col: 5,
			msg:  "`assert` cannot be used in the initializer of `once n`",
			hint: "move the `assert` into a function that returns a Result",
		},
		{
			name: "try in an owner-level once",
			src: `struct P
    x: Int

    once zero: P = P{x: try Some(0)}
end`,
			line: 4, col: 25,
			msg: "`try` cannot be used in the initializer of `once zero`",
		},
		{
			name: "try in a fn parameter default",
			src: `fn f(x: Int = try Some(3)) -> Option<Int>
    Some(x)
end`,
			line: 1, col: 15,
			msg:  "`try` cannot be used in the default of parameter 'x': a default has no function to return from",
			hint: "handle the Result or Option inside the default with `case`, or compute the value inside the function",
		},
		{
			name: "return in a fn parameter default",
			src: `fn f(x: Int = begin
    if True then
        return 3
    end
    4
end) -> Int
    x
end`,
			line: 3, col: 9,
			msg: "`return` cannot be used in the default of parameter 'x'",
		},
		{
			name: "try in a lambda parameter default",
			src: `fn f() -> Option<Int>
    g = fn x: Int = try Some(3) -> x + 1
    Some(g())
end`,
			line: 2, col: 21,
			msg: "`try` cannot be used in the default of parameter 'x'",
		},
		{
			name: "try in an unannotated lambda parameter default",
			src: `fn f() -> Option<Int>
    g = fn x = try Some(3) -> x + 1
    Some(g())
end`,
			line: 2, col: 16,
			msg: "`try` cannot be used in the default of parameter 'x'",
		},
		{
			name: "try in a struct field default",
			src: `struct P
    x: Int = try Some(3)
end`,
			line: 2, col: 14,
			msg:  "`try` cannot be used in the default of field 'x' of P: a default has no function to return from",
			hint: "handle the Result or Option inside the default with `case`, or compute the value in a function and pass the field",
		},
		{
			name: "try in a concurrent block in a once",
			src: `once c: Result<Int, String> = concurrent _scope
    v = try Ok(3)
    Ok(v)
end`,
			line: 2, col: 9,
			msg: "`try` cannot be used in",
		},
		{
			name: "return in a variant field default",
			src: `enum Shape
    Circle {radius: Int = begin
        if True then
            return 1
        end
        2
    end}
end`,
			line: 4, col: 13,
			msg: "`return` cannot be used in the default of field 'radius' of Shape.Circle",
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			errs := analyzeConcurrentRaw(tc.src)
			var got *analysis.TypeError
			for i := range errs {
				if strings.Contains(errs[i].Message, tc.msg) {
					got = &errs[i]
					break
				}
			}
			if got == nil {
				t.Fatalf("the checker admits this source, or rejects it for another reason; want %q, got:\n%s",
					tc.msg, errorList(errs))
			}
			if got.Line != tc.line || got.Col != tc.col {
				t.Errorf("reported at %d:%d, want the exit at %d:%d", got.Line, got.Col, tc.line, tc.col)
			}
			if tc.hint != "" && (len(got.Hints) != 1 || got.Hints[0] != tc.hint) {
				t.Errorf("hints = %q, want [%q]", got.Hints, tc.hint)
			}
			if len(errs) != 1 {
				t.Errorf("want only the exit reported, got:\n%s", errorList(errs))
			}
		})
	}
}

// A lambda and a nested `fn` inside such an expression are boundaries of
// their own: an exit there leaves that boundary.
func TestExitless_ExitInsideANestedBoundaryIsAccepted(t *testing.T) {
	cases := []struct{ name, src string }{
		{"try in a lambda in a once", `once f = fn x: Result<Int, String> ->
    v = try x
    Ok(v + 1)
end`},
		{"return in a lambda in a once", `once k = fn x: Int ->
    if x > 0 then
        return 1
    end
    0
end`},
		{"try in a nested fn in a once", `once g: Option<Int> = begin
    fn h(x: Option<Int>) -> Option<Int>
        Some(try x)
    end
    h(Some(4))
end`},
		{"continue in an iteration callback in a once", `once total = [1, 2, 3] |> Iter.map(fn x ->
    if x == 2 then
        continue
    end
    x
end) |> Iter.to_list()`},
		{"try in a lambda in a parameter default", `fn f(g: (Option<Int>) -> Option<Int> = fn m -> Some(try m + 1)) -> Option<Int>
    g(Some(1))
end`},
		{"try in a lambda in a field default", `struct P
    g: (Option<Int>) -> Option<Int> = fn m -> Some(try m + 1)
end`},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if errs := analyzeConcurrentRaw(tc.src); len(errs) != 0 {
				t.Fatalf("the checker rejects this source:\n%s\n%s", tc.src, errorList(errs))
			}
		})
	}
}

func errorList(errs []analysis.TypeError) string {
	var b strings.Builder
	for _, e := range errs {
		b.WriteString("  " + e.Error() + "\n")
	}
	return b.String()
}
