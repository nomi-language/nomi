package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// jobEnum is a declared enum whose variants hold a task, positionally and in
// a named field, for the fixtures below.
const jobEnum = `enum Job
    Holding Task<Int>
    Running {task: Task<Int>}
    Idle
end

`

// A variant's payload holds what it is built from as a tuple, a list or a
// struct's field does: a handle, a scope or a function that captures one
// does not leave its block inside one, as the block's value, by a
// `return`, nested in a tuple or a list, or handed to another task. The
// error stands at the value that leaves.
func TestTaskLifetime_AVariantsPayloadDoesNotLeaveItsBlock(t *testing.T) {
	for _, tc := range []struct {
		name, src, what, at string
	}{
		{"Some(t) as the block's value", `fn f() -> Option<Task<Int>>
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        Some(t)
    end
end`, "Task<T>", "(t)\n"},
		{"Ok(t)", `fn f() -> Result<Task<Int>, String>
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        Ok(t)
    end
end`, "Task<T>", "(t)\n"},
		{"Err(t)", `fn f() -> Result<Int, Task<Int>>
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        Err(t)
    end
end`, "Task<T>", "(t)\n"},
		{"a declared enum's variant", jobEnum + `fn f() -> Job
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        Job.Holding(t)
    end
end`, "Task<T>", "(t)\n"},
		{"the dot shorthand", jobEnum + `fn f() -> Job
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        .Holding(t)
    end
end`, "Task<T>", "(t)\n"},
		{"a named-field variant", jobEnum + `fn f() -> Job
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        Job.Running{task: t}
    end
end`, "Task<T>", "Job.Running{task: t}"},
		{"a spawn in the payload", `fn f() -> Option<Task<Int>>
    concurrent scope
        Some(Task.spawn(scope, fn -> 1))
    end
end`, "Task<T>", "(Task.spawn"},
		{"the scope", `fn f() -> Option<Scope>
    concurrent scope
        Some(scope)
    end
end`, "Scope", "(scope)"},
		{"in a list", `fn f() -> List<Option<Task<Int>>>
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        [Some(t)]
    end
end`, "Task<T>", "[Some(t)]"},
		{"in a tuple", `fn f() -> (Int, Option<Scope>)
    concurrent scope
        (1, Some(scope))
    end
end`, "Scope", "(1, Some(scope))"},
		{"returned from the block", `fn f(early: Bool) -> Option<Task<Int>>
    n =
        concurrent scope
            t = Task.spawn(scope, fn -> 1)
            if early then return Some(t)
            Task.await(t)
        end

    _ = n
    None
end`, "Task<T>", "(t)\n"},
		{"a name bound to Some of a spawn", `fn f() -> Option<Task<Int>>
    concurrent scope
        u = Some(Task.spawn(scope, fn -> 1))
        u
    end
end`, "Task<T>", "u\n    end"},
		{"a name bound to a declared enum's variant", jobEnum + `fn f() -> Job
    concurrent scope
        u = Job.Holding(Task.spawn(scope, fn -> 1))
        u
    end
end`, "Task<T>", "u\n    end"},
		{"a name bound to Some of the scope", `fn f() -> Option<Scope>
    concurrent scope
        u = Some(scope)
        u
    end
end`, "Scope", "u\n    end"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := captureImports + tc.src
			line, col := positionIn(t, src, tc.at)
			expectEscape(t, analyzeConcurrentRaw(src), tc.what, line, col)
		})
	}
}

// A handle or a scope handed to another task inside a variant leaves its
// block, as a bare one does.
func TestTaskLifetime_AVariantHandedToAnotherTaskLeaves(t *testing.T) {
	for _, tc := range []struct{ name, param, call, what, at string }{
		{"Actor.cast of Some(t)", "out: Actor<Option<Task<Int>>>", "Actor.cast(out, Some(t))", "Task<T>", "(t))"},
		{"Reply.send of Ok(t)", "out: Reply<Result<Task<Int>, String>>", "Reply.send(out, Ok(t))", "Task<T>", "(t))"},
		{"Emit.emit of Some(scope)", "out: Emit<Option<Scope>>", "Emit.emit(out, Some(scope))", "Scope", "(scope))"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := captureImports + `fn f(` + tc.param + `) -> Unit
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        _ = ` + tc.call + `
        _ = Task.await(t)
    end
end`
			line, col := positionIn(t, src, tc.at)
			expectEscape(t, analyzeConcurrentRaw(src), tc.what, line, col)
		})
	}
}

// A function that captures a handle or the scope does not leave inside a
// variant's payload either, and `Actor.call`'s `unclaimed`, which may run in
// the actor's task, is a hand-off.
func TestTaskLifetime_ACapturingFunctionInAVariantLeaves(t *testing.T) {
	for _, tc := range []struct {
		name, src, what, captured, at string
	}{
		{"Some of a lambda as the block's value", `fn f() -> Option<() -> Int>
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        Some(fn -> Task.await(t))
    end
end`, "Task<T>", "t", "fn -> Task.await(t))"},
		{"a declared enum's variant of a lambda", `enum Later
    Run () -> Task<Int>
end

fn f() -> Later
    concurrent scope
        .Run(fn -> Task.spawn(scope, fn -> 2))
    end
end`, "Scope", "scope", "fn -> Task.spawn(scope, fn -> 2))"},
		{"Actor.call's unclaimed", `enum Msg
    Back Int
    Ask {reply: Reply<Int>}
end

fn f(out: Actor<Msg>) -> Unit
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        _ = Actor.call(out, unclaimed: Some(fn n -> Msg.Back(n + Task.await(t))), fn reply -> .Ask{reply:})
        _ = Task.await(t)
    end
end`, "Task<T>", "t", "fn n -> Msg.Back"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := captureImports + tc.src
			expectCapture(t, src, analyzeConcurrentRaw(src), tc.what, tc.captured, tc.at)
		})
	}
}

// A variant that carries a value awaited from a task leaves nothing the
// block owns, a variant that holds a handle and stays in the block is no
// escape, and an agent the block's own scope owns may start with one.
func TestTaskLifetime_VariantsThatCarryNothingOwned_OK(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"Some of an awaited value", `fn f() -> Option<Int>
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        Some(Task.await(t))
    end
end`},
		{"Ok of a value awaited under try", `fn one() -> Result<Int, String>
    Ok(1)
end

fn f() -> Result<Int, String>
    concurrent scope
        t = Task.spawn(scope, one)
        n = try Task.await(t)
        Ok(n)
    end
end`},
		{"a variant of a handle that stays in the block", `fn f() -> Int
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        pending = Some(t)
        seen =
            case pending
                Some(h) -> Task.inspect(h)
                None    -> ""
            end

        _ = seen
        Task.await(t)
    end
end`},
		{"Agent.new on the block's scope with Some(t)", `fn f() -> Unit
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        _ = Agent.new(scope, Some(t))
        _ = Task.await(t)
    end
end`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectNoErrors(t, analyzeConcurrentRaw(captureImports+tc.src))
		})
	}
}

// A handle put in a variant and awaited only through the variant's
// pattern is not settled by rule 2, which tracks the name it was bound to;
// rule 3 finds nothing leaving the block.
func TestTaskLifetime_AHandleAwaitedThroughAVariantIsNotSettled(t *testing.T) {
	src := captureImports + `fn f() -> Int
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        pending = Some(t)
        case pending
            Some(h) -> Task.await(h)
            None    -> 0
        end
    end
end`
	errs := analyzeConcurrentRaw(src)
	if len(errs) != 1 || errs[0].Code != analysis.TaskNotSettledCode || len(errs[0].Args) != 1 || errs[0].Args[0] != "t" ||
		!strings.HasPrefix(errs[0].Message, "Task bound to 't' is never awaited or canceled") {
		t.Fatalf("want one %s error for t, got %v", analysis.TaskNotSettledCode, errs)
	}
}
