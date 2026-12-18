package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// captureImports is the header of each fixture below.
const captureImports = "import\n    std::actors.Actor\n    std::duration.Duration\n    std::streams.Emitter\n    std::supervisors.Supervisor\n    std::tasks.{ActorOwner, Scope, Task}\nend\n\n"

// positionIn is the line and column of the first occurrence of at in src,
// counted from 1.
func positionIn(t *testing.T, src, at string) (int, int) {
	t.Helper()
	i := strings.Index(src, at)
	if i < 0 {
		t.Fatalf("%q is not in the fixture", at)
	}
	before := src[:i]
	return strings.Count(before, "\n") + 1, i - strings.LastIndex(before, "\n")
}

// expectCapture requires errs to hold exactly one EscapesBlockCode error,
// for a function that captures name, which is what (`Scope` or
// `Task<T>`), at the first occurrence of at in src, with its message, its
// hint and its Args, so a fixture that starts being admitted fails.
func expectCapture(t *testing.T, src string, errs []analysis.TypeError, what, name, at string) {
	t.Helper()
	var found []analysis.TypeError
	for _, e := range errs {
		if e.Code == analysis.EscapesBlockCode {
			found = append(found, e)
		}
	}
	if len(found) != 1 {
		t.Fatalf("want one %s error, got %d of %d errors: %v", analysis.EscapesBlockCode, len(found), len(errs), errs)
	}
	e := found[0]
	message := fmt.Sprintf("this function captures `%s`, which cannot escape its enclosing concurrent block", name)
	hint := fmt.Sprintf("a task started on `%s` after the block has ended is canceled; start the work inside the block, or take a `TaskOwner` or an `ActorOwner` that outlives it", name)
	if what == "Task<T>" {
		message = fmt.Sprintf("this function captures the task `%s`, which cannot escape its enclosing concurrent block", name)
		hint = fmt.Sprintf("await `%s` inside the block and capture its result", name)
	}
	line, col := positionIn(t, src, at)
	if e.Line != line || e.Col != col || e.Message != message ||
		len(e.Args) != 2 || e.Args[0] != what || e.Args[1] != name ||
		len(e.Hints) != 1 || e.Hints[0] != hint {
		t.Fatalf("got %d:%d %q args %v hints %q, want %d:%d %q args [%s %s] hint %q",
			e.Line, e.Col, e.Message, e.Args, e.Hints, line, col, message, what, name, hint)
	}
}

// expectNoErrors requires src to check with no error at all.
func expectNoErrors(t *testing.T, errs []analysis.TypeError) {
	t.Helper()
	for _, e := range errs {
		t.Errorf("unexpected error: %d:%d %s", e.Line, e.Col, e.Message)
	}
}

// A function that captures a block's scope or one of its handles is held
// to rule 3 as what it captures is: it does not leave the block as its
// value, by a `return`, or inside a tuple, a list or a struct that does.
// The error stands at the function, or at the name bound to it.
func TestTaskLifetime_ACapturingFunctionDoesNotLeaveItsBlock(t *testing.T) {
	for _, tc := range []struct {
		name, src, what, captured, at string
	}{
		{"a lambda as the block's value", `fn main()
    later =
        concurrent scope
            t = Task.spawn(scope, fn -> 1)
            _ = Task.await(t)
            fn -> Task.spawn(scope, fn -> 2)
        end

    u = later()
    dbg Task.await(u)
end`, "Scope", "scope", "fn -> Task.spawn(scope, fn -> 2)"},
		{"a lambda that captures a handle", `fn main()
    later =
        concurrent scope
            t = Task.spawn(scope, fn -> 1)
            _ = Task.await(t)
            fn -> Task.cancel(t)
        end

    later()
end`, "Task<T>", "t", "fn -> Task.cancel(t)"},
		{"a lambda that captures in a lambda inside it", `fn main()
    later =
        concurrent scope
            fn -> fn -> Task.spawn(scope, fn -> Unit)
        end

    _ = later()
end`, "Scope", "scope", "fn -> fn ->"},
		{"a lambda that captures in a nested fn", `fn main()
    later =
        concurrent scope
            t = Task.spawn(scope, fn -> 1)
            _ = Task.await(t)
            fn ->
                fn look() -> String
                    Task.inspect(t)
                end

                look()
            end
        end

    _ = later()
end`, "Task<T>", "t", "fn ->\n"},
		{"a nested fn named as the block's value", `fn main()
    later =
        concurrent scope
            fn start() -> Task<Int>
                Task.spawn(scope, fn -> 2)
            end

            start
        end

    _ = later
end`, "Scope", "scope", "start\n        end"},
		{"a name bound to a lambda", `fn main()
    later =
        concurrent scope
            start = fn -> Task.spawn(scope, fn -> 2)
            start
        end

    _ = later
end`, "Scope", "scope", "start\n        end"},
		{"a name bound to a function that names a capturing one", `fn main()
    later =
        concurrent scope
            start = fn -> Task.spawn(scope, fn -> 2)
            again = fn -> start()
            again
        end

    _ = later
end`, "Scope", "scope", "again\n        end"},
		{"returned from the block", `fn f(early: Bool) -> () -> Unit
    concurrent scope
        if early then return fn -> Task.spawn(scope, fn -> Unit) |> Task.cancel()
        fn -> Unit
    end
end`, "Scope", "scope", "fn -> Task.spawn(scope, fn -> Unit) |>"},
		{"in a tuple", `fn main()
    later =
        concurrent scope
            (1, fn -> Task.spawn(scope, fn -> 2))
        end

    _ = later
end`, "Scope", "scope", "fn -> Task.spawn(scope, fn -> 2))"},
		{"in a list", `fn main()
    later =
        concurrent scope
            [fn -> Task.spawn(scope, fn -> 2)]
        end

    _ = later
end`, "Scope", "scope", "fn -> Task.spawn(scope, fn -> 2)]"},
		{"in a struct", `struct Runner
    run: () -> Task<Int>
end

fn main()
    later =
        concurrent scope
            Runner{run: fn -> Task.spawn(scope, fn -> 2)}
        end

    _ = later
end`, "Scope", "scope", "fn -> Task.spawn(scope, fn -> 2)}"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := captureImports + tc.src
			expectCapture(t, src, analyzeConcurrentRaw(src), tc.what, tc.captured, tc.at)
		})
	}
}

// A capturing function handed to another task leaves its block, as a
// handle does: the value of an actor another owner holds, emitted on a
// stream.
func TestTaskLifetime_ACapturingFunctionHandedToAnotherTaskLeaves(t *testing.T) {
	for _, tc := range []struct {
		name, param, call string
	}{
		{"Actor.new's initial_state", "owner: ActorOwner", "Actor.new(owner, initial_state: fn -> Task.cancel(t))"},
		{"Emitter.emit", "out: Emitter<() -> Unit>", "Emitter.emit(out, fn -> Task.cancel(t))"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := captureImports + `fn f(` + tc.param + `) -> Unit
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        _ = ` + tc.call + `
        _ = Task.await(t)
    end
end`
			expectCapture(t, src, analyzeConcurrentRaw(src), "Task<T>", "t", "fn -> Task.cancel(t)")
		})
	}
}

// A capturing function used inside its block stays there, and a function
// that leaves the block capturing nothing it owns, or only a value awaited
// from one of its tasks, is no escape.
func TestTaskLifetime_FunctionsThatStayOrCaptureNothingOwned_OK(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"spawning in Iter.each", `fn fetch(url: String) -> Unit
    _ = url
end

fn main()
    urls = ["a", "b"]
    concurrent scope
        Iter.each(urls, fn url -> _ = Task.spawn(scope, fn -> fetch(url)))
    end
end`},
		{"handles mapped then awaited", `fn main()
    sizes =
        concurrent scope
            Iter.map(["a", "bb"], fn url -> Task.spawn(scope, fn -> String.length(url)))
            |> Iter.to_list()
            |> Iter.map(Task.await)
            |> Iter.to_list()
        end

    dbg sizes
end`},
		{"a task's body that names the scope", `fn main()
    n =
        concurrent scope
            t = Task.spawn(scope, fn -> Task.spawn(scope, fn -> 1) |> Task.await())
            Task.await(t)
        end

    dbg n
end`},
		{"a function that captures nothing owned", `fn main()
    base = 2
    double =
        concurrent scope
            fn n: Int -> n * base
        end

    dbg double(3)
end`},
		{"a function that captures an awaited value", `fn main()
    add =
        concurrent scope
            t = Task.spawn(scope, fn -> 1)
            n = Task.await(t)
            fn m: Int -> m + n
        end

    dbg add(3)
end`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectNoErrors(t, analyzeConcurrentRaw(captureImports+tc.src))
		})
	}
}

// Each hand-off row names the parameters whose arguments leave: the
// function of a call or a change, which an actor runs, the
// `on_undelivered` of `get_and_update` and `wait`, and the value an actor starts with and the functions it
// runs as it starts and ends. A capturing function there leaves the block,
// and so does a handle.
func TestTaskLifetime_AHandOffRowsArgumentLeaves(t *testing.T) {
	for _, tc := range []struct {
		name, params, call, what, captured, at string
	}{
		{"Actor.send's change", "a: Actor<Int>", "Actor.send(a, fn n -> n + Task.await(t))",
			"Task<T>", "t", "fn n"},
		{"Actor.get's read", "a: Actor<Int>", "Actor.get(a, fn n -> n + Task.await(t))",
			"Task<T>", "t", "fn n"},
		{"Actor.update's change", "a: Actor<Option<Task<Int>>>", "Actor.update(a, fn _ -> Some(t))",
			"Task<T>", "t", "fn _"},
		{"Actor.get_and_update's change", "a: Actor<Int>", "Actor.get_and_update(a, fn n -> {answer: n, new_state: n + Task.await(t)})",
			"Task<T>", "t", "fn n"},
		{"Actor.get_and_update's on_undelivered", "a: Actor<Int>",
			"Actor.get_and_update(a, on_undelivered: fn n, _ -> n + Task.await(t), fn n -> {answer: 0, new_state: n})",
			"Task<T>", "t", "fn n, _"},
		{"Actor.wait's change", "a: Actor<Int>", "Actor.wait(a, fn n -> .Ready({answer: n, new_state: n + Task.await(t)}))",
			"Task<T>", "t", "fn n"},
		{"Actor.wait's on_undelivered", "a: Actor<Int>",
			"Actor.wait(a, on_undelivered: fn n, _ -> n + Task.await(t), fn n -> .Ready({answer: 0, new_state: n}))",
			"Task<T>", "t", "fn n, _"},
		{"Actor.new's initial_state", "owner: ActorOwner", "Actor.new(owner, initial_state: fn -> Task.spawn(scope, fn -> Unit))",
			"Scope", "scope", "fn -> Task.spawn(scope, fn -> Unit))"},
		{"Actor.new's on_start", "owner: ActorOwner", "Actor.new(owner, 0, on_start: fn _me -> Task.cancel(t))",
			"Task<T>", "t", "fn _me"},
		{"Actor.new's on_stop", "owner: ActorOwner", "Actor.new(owner, 0, on_stop: fn _last -> Task.cancel(t))",
			"Task<T>", "t", "fn _last"},
		{"Actor.new's on_restart", "owner: ActorOwner", "Actor.new(owner, 0, on_restart: fn n -> n + Task.await(t))",
			"Task<T>", "t", "fn n"},
		{"Actor.send_after's change", "a: Actor<Int>", "Actor.send_after(a, Duration.seconds(1), fn n -> n + Task.await(t))",
			"Task<T>", "t", "fn n"},
		{"Actor.send_or_drop's change", "a: Actor<Int>", "Actor.send_or_drop(a, fn n -> n + Task.await(t))",
			"Task<T>", "t", "fn n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := captureImports + `fn f(` + tc.params + `) -> Unit
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        _ = ` + tc.call + `
        _ = Task.await(t)
    end
end`
			expectCapture(t, src, analyzeConcurrentRaw(src), tc.what, tc.captured, tc.at)
		})
	}
}

// A handle given as an actor's first value leaves the block with it, and
// so does one handed to a hand-off through a pipe, whose head fills the
// parameter that stays.
func TestTaskLifetime_AHandleAHandOffRowTakesLeaves(t *testing.T) {
	for _, tc := range []struct{ name, params, call, at string }{
		{"Actor.new's initial_state", "owner: ActorOwner", "Actor.new(owner, t)", "t)\n"},
		{"Actor.new through a pipe", "owner: ActorOwner", "owner |> Actor.new(t)", "t)\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := captureImports + `fn f(` + tc.params + `) -> Unit
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        _ = ` + tc.call + `
        _ = Task.await(t)
    end
end`
			line, col := positionIn(t, src, tc.at)
			expectEscape(t, analyzeConcurrentRaw(src), "Task<T>", line, col)
		})
	}
}

// An actor the block's own scope owns ends with the block, so what it
// starts with does not leave it, and neither does a call's function that
// names only a value the block already awaited.
func TestTaskLifetime_WhatStaysWithTheBlocksOwnActors_OK(t *testing.T) {
	for _, tc := range []struct{ name, params, use string }{
		{"Actor.new on the block's scope", "", "_ = Actor.new(scope, t)"},
		{"a function value on the block's scope", "", "_ = Actor.new(scope, initial_state: fn -> Task.cancel(t))"},
		{"on_start on the block's scope", "", "_ = Actor.new(scope, 0, on_start: fn _me -> _ = Task.spawn(scope, fn -> Unit))"},
		{"a change that captures an awaited value", "a: Actor<Int>", "n = Task.await(t)\n        _ = Actor.update(a, fn m -> m + n)"},
		{"a read that captures an awaited value", "a: Actor<Int>", "n = Task.await(t)\n        _ = Actor.get(a, fn m -> m + n)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := captureImports + `fn f(` + tc.params + `) -> Unit
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        ` + tc.use + `
        _ = Task.await(t)
    end
end`
			expectNoErrors(t, analyzeConcurrentRaw(src))
		})
	}
}
