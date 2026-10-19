package analysis_test

import (
	"fmt"
	"strings"
	"testing"
)

// iterSensitiveUseError is the error at a use of the iter-sensitive function
// name, which uses words (`break`, `continue`, or both), that is not an
// iteration callback itself or a forwarding callback's whole body.
func iterSensitiveUseError(name, words string) string {
	return fmt.Sprintf("`%s` uses %s, so it can only be passed as an iteration callback itself (`Iter.map(xs, %s)`) "+
		"or be the whole body of a callback lambda (`fn x -> %s(x)`)", name, words, name, name)
}

const strayContinueError = "'continue' can only be used inside an iter-callback (e.g. a lambda passed to Iter.map/Iter.filter/Iter.loop/etc.)"

const keepHelpers = `fn keep(acc: Int, x: Int) -> Int {
    if x < 0 { continue }
    acc + x
}

fn skip(x: Int) -> Int {
    if x < 0 { continue }
    if x > 100 { break }
    x
}

fn emit(s: Int, x: Int) -> #(Int, Int) {
    if x < 0 { continue }
    #(x, s + x)
}

fn big(x: Int) -> Bool {
    if x < 0 { continue }
    x > 1
}

fn step(n: Int) -> Int {
    if n > 3 { break n }
    n + 1
}

fn add(acc: #(Int, List<Int>), x: Int) -> #(Int, List<Int>) {
    if x < 0 { continue }
    #(acc.0 + x, acc.1 + [x])
}

struct Acc {
    total: Int
    items: List<Int>
}

fn add_acc(acc: Acc, x: Int) -> Acc {
    if x < 0 { continue }
    #Acc{total: acc.total + x, items: acc.items + [x]}
}

fn apply(f: (Int) -> Int, x: Int) -> Int {
    f(x)
}
`

// iterSensitivityErrors is every error of src that is about where `break`,
// `continue` or an iter-sensitive function stands.
func iterSensitivityErrors(src string) []string {
	_, errs := checkSourceWithStdlib(src)
	var got []string
	for _, e := range errs {
		if strings.Contains(e.Message, "uses `") || strings.Contains(e.Message, "break") || strings.Contains(e.Message, "continue") {
			got = append(got, e.Message)
		}
	}
	return got
}

// The two ways an iter-sensitive function may be used: as an iteration
// callback itself, positional, by name, piped or as a capture, and as the
// whole body of a callback lambda that passes its parameters on, a pattern
// parameter rebuilt as written, for every iteration function.
func TestIterSensitiveCall_AdmitsTheTwoForms(t *testing.T) {
	src := keepHelpers + `
fn main() {
    _ = Iter.map([1, 2], skip) |> Iter.to_list()
    _ = [1, 2] |> Iter.map(skip) |> Iter.to_list()
    _ = Iter.map([1, 2], &skip(&1)) |> Iter.to_list()
    _ = Iter.map([1, 2], fn x -> skip(x)) |> Iter.to_list()
    _ = Iter.find([1, 2], f: big)
    _ = Iter.find([1, 2], f: fn x -> big(x))
    _ = Iter.iterate(1, fn n -> step(n)) |> Iter.take(2) |> Iter.to_list()
    _ = Iter.reduce([1, 2], fn acc = 0, x -> keep(acc, x))
    _ = Iter.scan([1, 2], fn acc = 0, x -> keep(acc, x)) |> Iter.to_list()
    _ = Iter.map_reduce([1, 2], fn s = 0, x -> emit(s, x))
    _ = Iter.loop(fn n = 0 -> step(n))
    _ = Iter.reduce([1, 2], fn #(n, xs) = #(0, []), x -> add(#(n, xs), x))
    _ = Iter.reduce([1, 2], fn #Acc{total, items} = #Acc{total: 0, items: []}, x -> add_acc(#Acc{total, items}, x))
}
`
	if got := iterSensitivityErrors(src); len(got) != 0 {
		t.Errorf("the checker rejects an allowed form: %v\n%s", got, src)
	}
}

// Every other use is an error at the use, which names the keyword the
// function uses: a binding then the call, an `if` or `case` arm, a computed
// argument, a call as another call's argument, a call from another
// function (a two-level chain), a block with other statements, a lambda or
// capture that is not itself an iteration callback, a `defer`, a
// `concurrent` block, a callback lambda whose parameters are not passed on
// as written, and a value.
func TestIterSensitiveCall_RejectsEveryOtherUse(t *testing.T) {
	for _, c := range []struct{ name, body, callee, words string }{
		{"a binding then the call", "_ = Iter.reduce([1], fn acc = 0, x -> {\n        y = x * 10\n        keep(acc, y)\n    })", "keep", "`continue`"},
		{"an if arm", "_ = Iter.reduce([1], fn acc = 0, x -> if x > 1 { keep(acc, x) } else { acc })", "keep", "`continue`"},
		{"a case arm", "_ = Iter.map([1], fn x -> case x {\n        1 -> skip(x)\n        _ -> 0\n    }) |> Iter.to_list()", "skip", "`break` and `continue`"},
		{"a computed argument", "_ = Iter.reduce([1], fn acc = 0, x -> keep(acc, x * 2))", "keep", "`continue`"},
		{"the parameters out of order", "_ = Iter.reduce([1], fn acc = 0, x -> keep(x, acc))", "keep", "`continue`"},
		{"an argument of another call", "_ = Iter.map([1], fn x -> apply(fn y -> y, skip(x))) |> Iter.to_list()", "skip", "`break` and `continue`"},
		{"an operand", "_ = Iter.map([1], fn x -> skip(x) + 1) |> Iter.to_list()", "skip", "`break` and `continue`"},
		{"a lambda passed to another function", "_ = Iter.map([1], fn x -> apply(fn y -> skip(y), x)) |> Iter.to_list()", "skip", "`break` and `continue`"},
		{"a capture passed to another function", "_ = Iter.map([1], fn x -> apply(&skip(&1), x)) |> Iter.to_list()", "skip", "`break` and `continue`"},
		{"a capture with a value argument", "_ = Iter.reduce([1], fn acc = 0, x -> keep(acc, x))\n    _ = Iter.map([1], &keep(1, &1)) |> Iter.to_list()", "keep", "`continue`"},
		{"a defer", "_ = Iter.map([1], fn x -> {\n        defer io.print(skip(x))\n        x\n    }) |> Iter.to_list()", "skip", "`break` and `continue`"},
		{"a concurrent block", "_ = Iter.map([1], fn x -> {\n        concurrent {\n            _ = skip(x)\n        }\n        x\n    }) |> Iter.to_list()", "skip", "`break` and `continue`"},
		{"a value", "f = skip\n    _ = Iter.map([1], f) |> Iter.to_list()", "skip", "`break` and `continue`"},
		{"outside every callback", "_ = skip(1)", "skip", "`break` and `continue`"},
	} {
		t.Run(c.name, func(t *testing.T) {
			src := "import std/io\n\n" + keepHelpers + "\nfn main() {\n    " + c.body + "\n}\n"
			got := iterSensitivityErrors(src)
			want := iterSensitiveUseError(c.callee, c.words)
			for _, g := range got {
				if g == want {
					return
				}
			}
			t.Errorf("the checker admits this or reports something else; want %q, got %v\n%s", want, got, src)
		})
	}
}

// A two-level chain: outer calls inner, which uses `break`. The call in
// outer is the error, and outer, which uses neither keyword, is an ordinary
// function.
func TestIterSensitiveCall_RejectsAChain(t *testing.T) {
	src := `fn inner(x: Int) -> Int {
    if x > 10 { break x } else { x + 1 }
}

fn outer(x: Int) -> Int {
    inner(x)
}

fn main() {
    _ = Iter.map([1, 2, 3], outer) |> Iter.to_list()
}
`
	got := iterSensitivityErrors(src)
	if len(got) != 1 || got[0] != iterSensitiveUseError("inner", "`break`") {
		t.Errorf("want the one error at outer's call of inner; got %v", got)
	}
}

// A `break` or `continue` written in a lambda that is not itself an
// iteration function's callback has nothing to catch it, even inside a
// callback or an iter-sensitive function.
func TestIterSensitiveCall_RejectsABreakInANestedLambda(t *testing.T) {
	for _, src := range []string{
		`fn apply(f: (Int) -> Int, x: Int) -> Int {
    f(x)
}

fn main() {
    _ = Iter.map([1], fn x -> apply(fn y -> {
        if y == 2 { continue }
        y
    }, x)) |> Iter.to_list()
}
`,
		`fn apply(f: (Int) -> Int, x: Int) -> Int {
    f(x)
}

fn skip(x: Int) -> Int {
    apply(fn y -> {
        if y == 2 { continue }
        y
    }, x)
}

fn main() {
    _ = Iter.map([1], skip) |> Iter.to_list()
}
`,
	} {
		got := iterSensitivityErrors(src)
		found := false
		for _, g := range got {
			found = found || g == strayContinueError
		}
		if !found {
			t.Errorf("the checker admits this or reports something else; got %v\n%s", got, src)
		}
	}
}

// A `break` or `continue` directly in a `concurrent` block cannot leave it,
// in a callback or in an iter-sensitive function's own body.
func TestIterSensitiveCall_RejectsASignalInAConcurrentBlock(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{`fn main() {
    _ = Iter.map([1, 2], fn x -> {
        concurrent {
            if x > 1 { continue }
        }
        x
    }) |> Iter.to_list()
}
`, "'continue' cannot leave a `concurrent` block: the block runs as an activation of its own, so no iteration around it sees the signal"},
		{`fn stop(x: Int) -> Int {
    concurrent {
        if x > 1 { break }
    }
    x
}

fn main() {
    _ = Iter.map([1, 2], stop) |> Iter.to_list()
}
`, "'break' cannot leave a `concurrent` block: the block runs as an activation of its own, so no iteration around it sees the signal"},
	} {
		got := iterSensitivityErrors(c.src)
		found := false
		for _, g := range got {
			found = found || g == c.want
		}
		if !found {
			t.Errorf("the checker admits this or reports something else; want %q, got %v\n%s", c.want, got, c.src)
		}
	}
}

// A generic iter-sensitive function passed as a callback or forwarded to is
// a use the checker sees, through the reference each generic call records.
func TestIterSensitiveCall_AdmitsAGenericFunction(t *testing.T) {
	src := `fn head_or_skip<T>(xs: List<T>) -> T {
    case List.head(xs) {
        Some(x) -> x
        None -> continue
    }
}

fn main() {
    _ = Iter.map([[1], []], head_or_skip) |> Iter.to_list()
    _ = Iter.map([["a"], []], fn xs -> head_or_skip(xs)) |> Iter.to_list()
}
`
	if got := iterSensitivityErrors(src); len(got) != 0 {
		t.Errorf("the checker rejects a generic iter-sensitive callback: %v", got)
	}
	bad := strings.Replace(src, "fn xs -> head_or_skip(xs)", "fn xs -> [head_or_skip(xs)]", 1)
	want := iterSensitiveUseError("head_or_skip", "`continue`")
	got := iterSensitivityErrors(bad)
	if len(got) != 1 || got[0] != want {
		t.Errorf("want %q for a generic call in a literal; got %v", want, got)
	}
}
