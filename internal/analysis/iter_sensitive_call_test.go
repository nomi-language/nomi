package analysis_test

import (
	"strings"
	"testing"
)

const iterSensitiveCallError = "'stop' uses break/continue (directly or transitively) and must only be called " +
	"from an iter-callback position (e.g. as a lambda arg to Iter.map/Iter.filter/Iter.loop/etc.)"

const strayContinueError = "'continue' can only be used inside an iter-callback (e.g. a lambda passed to Iter.map/Iter.filter/Iter.loop/etc.)"

// An iter-sensitive function may be called anywhere in an iteration
// callback's own scope, and in another iter-sensitive function's body: its
// signal reaches the iteration through the callback. These all check clean.
func TestIterSensitiveCall_AdmitsACallbacksOwnScope(t *testing.T) {
	src := iterSensitiveStop + `
fn twice(x: Int) -> Int {
    stop(x) * 2
}

fn main() {
    _ = Iter.map([1, 2], fn x -> {
        y = stop(x)
        y + 1
    }) |> Iter.to_list()
    _ = Iter.map([1, 2], fn x -> if x > 1 { stop(x) } else { 0 }) |> Iter.to_list()
    _ = Iter.map([1, 2], fn x -> case x {
        1 -> stop(x)
        _ -> twice(x)
    }) |> Iter.to_list()
    _ = Iter.reduce([1, 2], fn #(a, b) = #(0, 0), x -> #(stop(a + x), b))
    _ = Iter.map([1, 2], &stop(&1)) |> Iter.to_list()
    _ = Iter.loop(fn n = 0 -> stop(n) + 1)
}
`
	_, errs := checkSourceWithStdlib(src)
	for _, e := range errs {
		if strings.Contains(e.Message, "break/continue") || strings.Contains(e.Message, "iter-callback") {
			t.Errorf("the checker rejects a call in a callback's own scope: %s\n%s", e.Message, src)
		}
	}
}

// A call from a function the callback builds, rather than from the
// callback's own scope, runs where no iteration reads its signal: a lambda
// or a capture passed to something other than an iteration function, a
// `defer`, a `concurrent` block. Each is rejected at the call.
func TestIterSensitiveCall_RejectsANestedActivation(t *testing.T) {
	for _, body := range []string{
		"_ = Iter.map([1], fn x -> apply(fn y -> stop(y), x)) |> Iter.to_list()",
		"_ = Iter.map([1], fn x -> apply(&stop(&1), x)) |> Iter.to_list()",
		"_ = Iter.map([1], fn x -> {\n        defer stop(x)\n        x\n    }) |> Iter.to_list()",
		"_ = Iter.map([1], fn x -> {\n        concurrent {\n            _ = stop(x)\n        }\n        x\n    }) |> Iter.to_list()",
		"f = fn x -> stop(x)\n    _ = Iter.map([1], f) |> Iter.to_list()",
	} {
		src := iterSensitiveStop + "\nfn main() {\n    " + body + "\n}\n"
		_, errs := checkSourceWithStdlib(src)
		var got []string
		found := false
		for _, e := range errs {
			got = append(got, e.Message)
			found = found || e.Message == iterSensitiveCallError
		}
		if !found {
			t.Errorf("the checker admits this or reports something else; got %v\n%s", got, src)
		}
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
		_, errs := checkSourceWithStdlib(src)
		var got []string
		found := false
		for _, e := range errs {
			got = append(got, e.Message)
			found = found || e.Message == strayContinueError
		}
		if !found {
			t.Errorf("the checker admits this or reports something else; got %v\n%s", got, src)
		}
	}
}
