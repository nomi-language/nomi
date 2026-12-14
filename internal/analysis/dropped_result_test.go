package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A function whose result is a Result, passed where a generic or
// interface-qualified call expects a function returning Unit, is refused
// (DroppedResultCode): the call would drop the Result and lose its Err. Any
// other result is still dropped.

const droppedResultPrelude = `import
    std::supervisors.Supervisor
    std::tasks.{Owner, Scope}
end

typealias Saved Result<Int, String>

fn risky(n: Int) -> Result<Int, String>
    if n > 1 then Err("big") else Ok(n)
end

fn add(a: Int, b: Int) -> Result<Int, String>
    Ok(a + b)
end

fn saved(n: Int) -> Saved
    Ok(n)
end

fn count(n: Int) -> Int
    n
end

fn run_with<T>(x: T, body: () -> Unit) -> T
    body()
    x
end

fn uses(_s: Scope, _owner: Owner) -> Unit
    Unit
end

fn keep(_sup: Supervisor) -> Unit
    Unit
end
`

// droppedResultErrors checks body as start's body after the prelude and
// answers the dropped-result errors with the rest.
func droppedResultErrors(t *testing.T, body string) (dropped, other []analysis.TypeError) {
	t.Helper()
	src := droppedResultPrelude + "\nfn start(sup: Supervisor)\n" + body + "\n    keep(sup)\nend\n"
	_, _, errs := checkSourceAsWrittenWithStdlib(src)
	for _, e := range errs {
		if e.Code == analysis.DroppedResultCode {
			dropped = append(dropped, e)
		} else {
			other = append(other, e)
		}
	}
	return dropped, other
}

func TestDroppedResult_AResultIsRefused(t *testing.T) {
	cases := []struct{ name, body, shown string }{
		{"a lambda at Iter.each", "    Iter.each([1, 2], fn n -> risky(n))", "Result<Int, String>"},
		{"a named function at Iter.each", "    Iter.each([1, 2], risky)", "Result<Int, String>"},
		{"a capture at Iter.each", "    Iter.each([1, 2], &add(&1, 1))", "Result<Int, String>"},
		{"a function value at Iter.each", "    f = fn n: Int -> risky(n)\n    Iter.each([1, 2], f)", "Result<Int, String>"},
		{"a pipe into Iter.each", "    [1, 2] |> Iter.each(risky)", "Result<Int, String>"},
		{"a lambda at Owner.spawn on a scope", "    concurrent scope\n        _ = Owner.spawn(scope, fn -> risky(1))\n        uses(scope, sup)\n    end", "Result<Int, String>"},
		{"a named function at Owner.spawn on a supervisor", "    _ = Owner.spawn(sup, fn -> risky(2))", "Result<Int, String>"},
		{"a lambda at a user generic function", "    _ = run_with(1, fn -> risky(1))", "Result<Int, String>"},
		{"a function of an alias of Result", "    Iter.each([1, 2], saved)", "Result<Int, String>"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			dropped, other := droppedResultErrors(t, tc.body)
			if len(dropped) != 1 {
				t.Fatalf("got %d dropped-result errors, want 1 (the source is admitted, or refused twice); other errors: %v", len(dropped), other)
			}
			if len(other) != 0 {
				t.Fatalf("errors beside the dropped result: %v", other)
			}
			e := dropped[0]
			if !strings.Contains(e.Message, "this function returns "+tc.shown) || !strings.Contains(e.Message, "an `Err` would be lost") {
				t.Fatalf("message = %q, want it to name %s and the lost Err", e.Message, tc.shown)
			}
			if len(e.Args) != 1 || e.Args[0] != tc.shown {
				t.Fatalf("args = %q, want [%q]", e.Args, tc.shown)
			}
		})
	}
}

func TestDroppedResult_OtherResultsAreDropped(t *testing.T) {
	for _, body := range []string{
		"    Iter.each([1, 2], count)",
		"    Iter.each([1, 2], fn n -> count(n))",
		"    Iter.each([1, 2], fn n -> _ = risky(n))",
		"    _ = Owner.spawn(sup, fn -> count(1))",
		"    _ = run_with(1, fn -> count(1))",
	} {
		dropped, other := droppedResultErrors(t, body)
		if len(dropped)+len(other) != 0 {
			t.Fatalf("%s: refused: %v %v", body, dropped, other)
		}
	}
}

// The fix on a lambda puts `_ = ` before its body's last expression.
func TestDroppedResult_ALambdaGetsTheDiscardFix(t *testing.T) {
	dropped, _ := droppedResultErrors(t, "    Iter.each([1, 2], fn n -> risky(n))")
	if len(dropped) != 1 {
		t.Fatalf("got %d dropped-result errors, want 1", len(dropped))
	}
	fix := dropped[0].Fix
	if fix == nil || len(fix.Edits) != 1 {
		t.Fatalf("fix = %+v, want one edit", fix)
	}
	ed := fix.Edits[0]
	src := droppedResultPrelude + "\nfn start(sup: Supervisor)\n"
	line := strings.Count(src, "\n") + 1
	if ed.Text != "_ = " || ed.Start != ed.End || ed.Start.Line != line || ed.Start.Col != len("    Iter.each([1, 2], fn n -> ")+1 {
		t.Fatalf("edit = %+v, want an insert of `_ = ` at %d:%d", ed, line, len("    Iter.each([1, 2], fn n -> ")+1)
	}
}
