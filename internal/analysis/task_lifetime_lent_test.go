package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// lentDecls declares functions that open a block and give its scope to a
// function the caller passes, whose answer is theirs.
const lentDecls = `import std::tasks.Task

fn group<T>(body: (ConcurrentScope) -> T) -> T
    concurrent scope
        body(scope)
    end
end

struct Job<R>
    run: (ConcurrentScope) -> R
end

fn go<T>(job: Job<T>) -> T
    concurrent scope
        run = job.run
        run(scope)
    end
end

interface Runner
    fn within<T>(r: self, body: (ConcurrentScope) -> T) -> T
end

struct Plain end

impl Runner for Plain
    fn within<T>(_r: Plain, body: (ConcurrentScope) -> T) -> T
        concurrent scope
            body(scope)
        end
    end
end

fn start(scope: ConcurrentScope) -> Task<Int>
    Task.spawn(scope, fn -> 1)
end

`

// A function that lends its block's scope answers what the function it
// lends to answers, so nothing the block owns may be in that answer: not
// through a lambda, a function by name, a function value, a struct's field
// or an interface's function.
func TestTaskLifetime_NothingLeavesAFunctionLentAScope(t *testing.T) {
	const leaves = " cannot leave the function that `"
	for _, tc := range []struct{ name, body, message, at string }{
		{"a lambda's task", "Task.outcome(group(fn s -> Task.spawn(s, fn -> 1)))",
			"Task<T>" + leaves + "group` gives its scope to", "(s, fn"},
		{"a lambda's scope", "group(fn s -> s)", "ConcurrentScope" + leaves + "group` gives its scope to", "s)"},
		{"a lambda's task in a list", "Iter.map(group(fn s -> [start(s)]), Task.await)",
			"Task<T>" + leaves + "group` gives its scope to", "[start"},
		{"a lambda that returns early", "group(fn s ->\n        return Some(start(s))\n    end)",
			"Task<T>" + leaves + "group` gives its scope to", "(start(s))"},
		{"a function that captures the scope", "group(fn s ->\n        fn -> Task.spawn(s, fn -> Unit)\n    end)",
			"this function captures `s`, which" + leaves + "group` gives its scope to", "fn -> Task.spawn(s, fn -> Unit)"},
		{"a function by name", "Task.outcome(group(start))",
			"Task<T>" + leaves + "group` gives its scope to: `T` is `Task<Int>` here", "group(start)"},
		{"a function value", "[start] |> Iter.map(group) |> Iter.map(Task.await) |> Iter.to_list()",
			"Task<T>" + leaves + "group` gives its scope to: `T` is `Task<Int>` here", "group)"},
		{"a struct's field", "Task.outcome(go(Job{run: start}))",
			"Task<T>" + leaves + "go` gives its scope to: `T` is `Task<Int>` here", "go(Job"},
		{"an interface's function", "Task.outcome(Runner.within(Plain{}, start))",
			"Task<T>" + leaves + "Runner.within` gives its scope to: `T` is `Task<Int>` here", "within(Plain"},
		{"a type's function", "Task.outcome(Plain.within(Plain{}, start))",
			"Task<T>" + leaves + "Plain.within` gives its scope to: `T` is `Task<Int>` here", "within(Plain"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			main := "fn main()\n    _ = " + tc.body + "\nend\n"
			errs := analyzeConcurrentRaw(lentDecls + main)
			if len(errs) != 1 {
				t.Fatalf("want one error, got %d: %v", len(errs), errs)
			}
			line, col := positionIn(t, main, tc.at)
			line += strings.Count(lentDecls, "\n")
			if e := errs[0]; e.Code != analysis.EscapesBlockCode || e.Message != tc.message || e.Line != line || e.Col != col {
				t.Fatalf("got %d:%d %s %q, want %d:%d %q", e.Line, e.Col, e.Code, e.Message, line, col, tc.message)
			}
		})
	}
}

// What such a function's caller may do: answer a task's result, pass the
// function on through another that lends its scope, and, inside a block of
// its own, map functions over its own scope.
func TestTaskLifetime_AFunctionLentAScopeAnswersResults(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"a result", `fn main()
    n = group(fn s ->
        a = Task.spawn(s, fn -> 1)
        Task.await(a) + Task.await(start(s))
    end)
    dbg n
end`},
		{"a function of its own that lends", `fn twice<U>(body: (ConcurrentScope) -> U) -> (U, U)
    (group(body), group(body))
end

fn main()
    dbg twice(fn s -> Task.await(start(s)))
end`},
		{"functions mapped over the caller's own scope", `fn main()
    concurrent scope
        [start, start]
        |> Iter.map(fn f -> f(scope))
        |> Iter.to_list()
        |> Iter.map(Task.await)
        |> Iter.sum()
    end
    |> dbg
end`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectNoErrors(t, analyzeConcurrentRaw(lentDecls+tc.src+"\n"))
		})
	}
}
