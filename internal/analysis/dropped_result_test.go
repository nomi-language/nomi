package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A function that returns a value, passed where a call of any callee expects
// a function returning Unit, is refused (DroppedResultCode). For a Result the
// error says that its Err would be lost.

const droppedResultPrelude = `typealias Saved Result<Int, String>

struct Row
    saved: Result<Int, String>
end

struct Tree
    n: Int
    kids: List<Tree>
end

struct Log
    rest: List<Log>
    saved: Result<Int, String>
end

enum Outcome
    Skipped
    Ran Result<Int, String>
end

enum Step
    Waiting
    Done { saved: Result<Int, String> }
end

type Wrapped Result<Int, String> end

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

fn run_on<T>(x: T, f: (T) -> Unit) -> T
    f(x)
    x
end

fn plain(f: (Int) -> Unit) -> Unit
    f(1)
end

interface Runs
    fn run(value: self, f: (Int) -> Unit) -> Unit
end

impl Runs for Int
    fn run(value: Int, f: (Int) -> Unit) -> Unit
        f(value)
    end
end

fn note(n: Int) -> Unit
    _ = n
end

fn keep(_sup: ConcurrentScope) -> Unit
    Unit
end
`

// droppedResultErrors checks body as start's body after the prelude and
// answers the dropped-result errors with the rest.
func droppedResultErrors(t *testing.T, body string) (dropped, other []analysis.TypeError) {
	t.Helper()
	src := droppedResultPrelude + "\nfn start(sup: ConcurrentScope)\n" + body + "\n    keep(sup)\nend\n"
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
		{"a capture at Iter.each", "    Iter.each([1, 2], fn x -> add(x, 1))", "Result<Int, String>"},
		{"a function value at Iter.each", "    f = fn n: Int -> risky(n)\n    Iter.each([1, 2], f)", "Result<Int, String>"},
		{"a pipe into Iter.each", "    [1, 2] |> Iter.each(risky)", "Result<Int, String>"},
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

// unitCallees are a call of each kind of callee that takes a function
// returning Unit, %s being the function passed.
var unitCallees = []struct{ name, call string }{
	{"a std generic function", "    Iter.each([1, 2], %s)"},
	{"a user generic function", "    _ = run_on(1, %s)"},
	{"a named argument of a generic function", "    _ = run_on(1, f: %s)"},
	{"an interface's function", "    Runs.run(1, %s)"},
	{"a plain function", "    plain(%s)"},
	{"a named argument of a plain function", "    plain(f: %s)"},
}

// The rule is one for every callee: only a function returning Unit is
// taken, and the error is the same wherever another is passed.
func TestDroppedResult_EveryCalleeTakesOnlyAUnitFunction(t *testing.T) {
	const lost = ", so an `Err` would be lost"
	cases := []struct {
		name, fn string
		// shown is the refused result, or "" where fn is accepted.
		shown, tail string
	}{
		{"a named Unit function", "note", "", ""},
		{"a Unit lambda", "fn n -> note(n)", "", ""},
		{"a discarded Int", "fn n -> _ = count(n)", "", ""},
		{"a discarded Result", "fn n -> _ = risky(n)", "", ""},
		{"an Int lambda", "fn n -> n + 1", "Int", ""},
		{"a named Int function", "count", "Int", ""},
		{"a Result lambda", "fn n -> risky(n)", "Result<Int, String>", lost},
		{"a named Result function", "risky", "Result<Int, String>", lost},
		{"a Result in a tuple", "fn n -> (n, risky(n))", "(Int, Result<Int, String>)", lost},
		{"a Result in an Option", "fn n -> Some(risky(n))", "Option<Result<Int, String>>", lost},
		{"a Result in a List", "fn n -> [risky(n)]", "List<Result<Int, String>>", lost},
		{"a function that returns a Result", "fn _n -> risky", "(Int) -> Result<Int, String>", ""},
		{"a dbg", "fn n -> dbg n", "", ""},
		{"a dbg after a statement", "fn n ->\n        note(n)\n        dbg n\n    end", "", ""},
		{"a dbg stage", "fn n -> count(n) |> dbg", "", ""},
		{"a dbg of a function that returns a Result", "fn _n -> dbg risky", "", ""},
		{"a value after a dbg", "fn n ->\n        dbg n\n        n\n    end", "Int", ""},
		{"a discarded dbg of a Result", "fn n -> _ = dbg risky(n)", "", ""},
		{"a dbg of a Result", "fn n -> dbg risky(n)", "", ""},
		{"a dbg stage after a Result", "fn n -> risky(n) |> dbg", "", ""},
		{"a dbg of a struct with a Result field", "fn n -> dbg Row{saved: risky(n)}", "", ""},
		{"a struct with a Result field", "fn n -> Row{saved: risky(n)}", "Row", lost},
		{"a struct in a List", "fn n -> [Row{saved: risky(n)}]", "List<Row>", lost},
		{"a variant with a Result payload", "fn n -> Outcome.Ran(risky(n))", "Outcome", lost},
		{"a variant with a Result field", "fn n -> Step.Done{saved: risky(n)}", "Step", lost},
		{"a distinct type over a Result", "fn n -> Wrapped(risky(n))", "Wrapped", lost},
		{"a recursive struct with a Result field", "fn n -> Log{rest: [], saved: risky(n)}", "Log", lost},
		{"a recursive struct with none", "fn n -> Tree{n: n, kids: []}", "Tree", ""},
	}
	for _, callee := range unitCallees {
		for _, tc := range cases {
			t.Run(callee.name+"/"+tc.name, func(t *testing.T) {
				dropped, other := droppedResultErrors(t, fmt.Sprintf(callee.call, tc.fn))
				if len(other) != 0 {
					t.Fatalf("errors beside the refused result: %v", other)
				}
				if tc.shown == "" {
					if len(dropped) != 0 {
						t.Fatalf("a function returning Unit is refused: %v", dropped)
					}
					return
				}
				if len(dropped) != 1 {
					t.Fatalf("got %d errors, want 1 (the source is admitted, or refused twice): %v", len(dropped), dropped)
				}
				want := "this function returns " + tc.shown + ", but a function returning Unit is expected here" + tc.tail
				if dropped[0].Message != want {
					t.Fatalf("message = %q, want %q", dropped[0].Message, want)
				}
				help := "end its body with `Unit`, or discard the value there with `_ = ...`"
				if tc.tail != "" {
					help = "handle the error in the function's body, or discard it there with `_ = ...`"
				}
				if len(dropped[0].Hints) != 1 || dropped[0].Hints[0] != help {
					t.Fatalf("help = %q, want %q alone", dropped[0].Hints, help)
				}
			})
		}
	}
}

// A `dbg` shows its value, so every position that drops the value takes a
// `dbg` of a Result as it takes any other, and refuses the value alone.
func TestDroppedResult_ADbgMayDropAResultInEveryPosition(t *testing.T) {
	for _, at := range []struct{ name, body string }{
		{"a statement", "    n = 1\n    %s\n    note(n)"},
		{"the end of a function with no return type", "    fn show(n: Int)\n        %s\n    end\n    show(1)"},
		{"the end of a function returning Unit", "    fn show(n: Int) -> Unit\n        %s\n    end\n    show(1)"},
		{"the end of a tap lambda", "    m = 1 |> tap fn n ->\n        %s\n    end\n    note(m)"},
		{"the end of an if without else", "    n = 1\n    if count(n) == 1 then\n        %s\n    end"},
		{"the end of a callback", "    Iter.each([1, 2], fn n -> %s)"},
		{"the end of an annotated lambda", "    f: (Int) -> Unit = fn n -> %s\n    f(1)"},
		{"the end of a Unit loop", "    Iter.loop(Unit, fn _u ->\n        n = 1\n        if n == 1 then\n            break\n        end\n        %s\n    end)"},
		{"the end of a stateless loop", "    Iter.loop(fn ->\n        n = 1\n        if n == 1 then\n            break\n        end\n        %s\n    end)"},
	} {
		t.Run(at.name, func(t *testing.T) {
			for _, value := range []string{"dbg n", "dbg risky(n)", "risky(n) |> dbg", "dbg [risky(n)]", "dbg Row{saved: risky(n)}"} {
				if dropped, other := droppedResultErrors(t, fmt.Sprintf(at.body, value)); len(dropped)+len(other) != 0 {
					t.Errorf("`%s` is refused: %v %v", value, dropped, other)
				}
			}
			for _, value := range []string{"risky(n)", "Row{saved: risky(n)}"} {
				if dropped, other := droppedResultErrors(t, fmt.Sprintf(at.body, value)); len(dropped)+len(other) != 1 {
					t.Errorf("`%s` with no dbg: want one error, got %v %v", value, dropped, other)
				}
			}
		})
	}
}

// A statement whose value holds a Result is refused as any other value is,
// and the error suggests `dbg`, which shows the value.
func TestDroppedResult_AStatementThatHoldsAResultIsRefused(t *testing.T) {
	for _, tc := range []struct{ stmt, shown string }{
		{"risky(1)", "Result<Int, String>"},
		{"Row{saved: risky(1)}", "Row"},
	} {
		dropped, other := droppedResultErrors(t, "    "+tc.stmt)
		want := "non-final expression has type " + tc.shown + ", but only Unit results can be ignored — write `_ = ...` if intentional, use `dbg ...` to inspect it, or move it to the end to return it"
		if len(dropped) != 0 || len(other) != 1 || other[0].Message != want {
			t.Errorf("%s: want the one error %q, got %v %v", tc.stmt, want, dropped, other)
		}
	}
}

// What an opaque type holds is its file's to know: the error for a callback
// that returns one names an `Err` in the type's own file alone.
func TestDroppedResult_AnOpaqueTypeHidesTheResultItHolds(t *testing.T) {
	const lib = `pub opaque struct Ticket
    saved: Result<Int, String>
end

pub struct Stub
    saved: Result<Int, String>
end

pub fn ticket(n: Int) -> Ticket
    Ticket{saved: Ok(n)}
end

pub fn stub(n: Int) -> Stub
    Stub{saved: Ok(n)}
end
`
	const lost = ", so an `Err` would be lost"
	for _, tc := range []struct{ name, src, want string }{
		{"an opaque type from another file", "import lib\n\nfn main()\n    Iter.each([1], fn n -> lib.ticket(n))\nend\n",
			"this function returns Ticket, but a function returning Unit is expected here"},
		{"an open type from another file", "import lib\n\nfn main()\n    Iter.each([1], fn n -> lib.stub(n))\nend\n",
			"this function returns Stub, but a function returning Unit is expected here" + lost},
		{"an opaque type in its own file", lib + "\nfn main()\n    Iter.each([1], fn n -> ticket(n))\nend\n",
			"this function returns Ticket, but a function returning Unit is expected here" + lost},
	} {
		t.Run(tc.name, func(t *testing.T) {
			errs := checkConversions(t, "main", map[string]string{"main": tc.src, "lib": lib})
			if len(errs) != 1 || errs[0].Code != analysis.DroppedResultCode || errs[0].Message != tc.want {
				t.Fatalf("want the one error %q, got %v", tc.want, errs)
			}
		})
	}
}

// A function whose result is not fixed as Unit keeps its dbg's value.
func TestDroppedResult_ADbgIsTheResultWhereTheResultIsOpen(t *testing.T) {
	dropped, other := droppedResultErrors(t, "    xs = [1, 2] |> Iter.map(fn n -> dbg n) |> Iter.to_list()\n    note(List.length(xs) + Iter.sum(xs))")
	if len(dropped)+len(other) != 0 {
		t.Fatalf("the dbg's value is not the callback's result: %v %v", dropped, other)
	}
}

// A function piped into the parameter has the same error, at the function.
func TestDroppedResult_APipedFunctionIsRefusedAtTheFunction(t *testing.T) {
	dropped, other := droppedResultErrors(t, "    risky |> plain()")
	if len(dropped) != 1 || len(other) != 0 {
		t.Fatalf("want one dropped-result error alone, got %v and %v", dropped, other)
	}
	if !strings.Contains(dropped[0].Message, "an `Err` would be lost") || dropped[0].Col != 5 {
		t.Fatalf("got col %d %q, want col 5 and the lost Err", dropped[0].Col, dropped[0].Message)
	}
}

// A callback that ends in a value nothing would read has this error alone:
// a resource it acquires and a `Task.map` it starts are its result.
func TestDroppedResult_AnAcquisitionOrAWalkIsTheCallbacksResult(t *testing.T) {
	for _, tc := range []struct{ name, src, shown string }{
		{"a reader", "import std::fs\n\nfn each(paths: List<String>)\n    Iter.each(paths, fn p -> must fs.open(p))\nend\n", "Reader"},
		{"a walk", "import std::tasks.Task\n\nfn each(xs: List<Int>)\n    Iter.each(xs, fn n -> [n] |> Task.map(fn x -> x, max_running: 1))\nend\n", "Iter<Int>"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, _, errs := checkSourceAsWrittenWithStdlib(tc.src)
			want := "this function returns " + tc.shown + ", but a function returning Unit is expected here"
			if len(errs) != 1 || errs[0].Code != analysis.DroppedResultCode || errs[0].Message != want {
				t.Fatalf("want the one error %q, got %v", want, errs)
			}
		})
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
	src := droppedResultPrelude + "\nfn start(sup: ConcurrentScope)\n"
	line := strings.Count(src, "\n") + 1
	if ed.Text != "_ = " || ed.Start != ed.End || ed.Start.Line != line || ed.Start.Col != len("    Iter.each([1, 2], fn n -> ")+1 {
		t.Fatalf("edit = %+v, want an insert of `_ = ` at %d:%d", ed, line, len("    Iter.each([1, 2], fn n -> ")+1)
	}
}

// A lambda that ends in an `Iter.loop` has the loop's state type, whether or
// not the loop breaks, so it is refused after a parameter the call leaves to
// its default too. One that discards the loop's value returns Unit.
func TestDroppedResult_ALoopsValueIsTheCallbacksResult(t *testing.T) {
	const src = `struct Box<T>
    value: T

    fn run(seed: T, times: Int = 1, f: (T) -> Unit) -> Unit
        Iter.each(1..=times, fn _ -> f(seed))
    end
end

fn start()
    Box.run(1, fn n ->
%s
    end)
end
`
	for _, tc := range []struct {
		name, body string
		refused    bool
	}{
		{"a loop that never breaks", "        Iter.loop(n, fn k -> k + 1)", true},
		{"a loop that breaks", "        Iter.loop(n, fn k ->\n            if k > 3 then\n                break k\n            else\n                k + 1\n            end\n        end)", true},
		{"a loop whose value is discarded", "        _ = Iter.loop(n, fn k -> k + 1)", false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, _, errs := checkSourceAsWrittenWithStdlib(fmt.Sprintf(src, tc.body))
			if !tc.refused {
				if len(errs) != 0 {
					t.Fatalf("the checker refuses it: %v", errs)
				}
				return
			}
			want := "this function returns Int, but a function returning Unit is expected here"
			if len(errs) != 1 || errs[0].Message != want {
				t.Fatalf("want the one error %q, got %v", want, errs)
			}
		})
	}
}
