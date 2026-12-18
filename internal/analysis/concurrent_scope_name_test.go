package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// scopeBindingImports is the header of each fixture below: the names a block
// that binds its Scope is written with.
const scopeBindingImports = "import\n    std::actors.Actor\n    std::streams.Emitter\n    std::tasks.{ActorOwner, Scope, Task, TaskOwner}\nend\n\n"

// expectEscape requires errs to hold exactly one EscapesBlockCode error,
// for what, at line:col, with its message, so a fixture that starts being
// admitted fails.
func expectEscape(t *testing.T, errs []analysis.TypeError, what string, line, col int) {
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
	if e.Line != line || e.Col != col || len(e.Args) != 1 || e.Args[0] != what ||
		e.Message != what+" cannot escape its enclosing concurrent block" {
		t.Fatalf("got %d:%d %q args %v, want %d:%d for %s", e.Line, e.Col, e.Message, e.Args, line, col, what)
	}
}

// A block's Scope is held to rule 3 as its tasks are: it does not leave the
// block as the block's value, as a value returned from inside it, as the
// value of an actor another owner holds or inside a value that leaves.
func TestScopeBinding_DoesNotLeaveItsBlock(t *testing.T) {
	for _, tc := range []struct {
		name, src string
		line, col int
	}{
		{"the block's value", `fn f() -> Scope
    concurrent scope
        scope
    end
end`, 9, 9},
		{"returned", `fn f(early: Bool, other: Scope) -> Scope
    concurrent scope
        if early then return scope
        other
    end
end`, 9, 30},
		{"an actor's state", `fn f(owner: ActorOwner) -> Unit
    concurrent scope
        _ = Actor.new(owner, scope)
    end
end`, 9, 30},
		{"stored in a returned struct", `struct Holder
    scope: Scope
end

fn f() -> Holder
    concurrent scope
        Holder{scope:}
    end
end`, 13, 9},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := scopeBindingImports + tc.src
			expectEscape(t, analyzeConcurrentRaw(src), "Scope", tc.line, tc.col)
		})
	}
}

// A Task handle a block hands to another task leaves it, as the spec's rule
// 3 says: the value of an actor another owner holds, emitted on a stream.
// The owner or emitter it goes through stays, whatever argument it is
// written as.
func TestScopeBinding_TaskHandedToAnotherTaskLeaves(t *testing.T) {
	for _, tc := range []struct {
		name, params, call string
		col                int
	}{
		{"Actor.new", "owner: ActorOwner", "Actor.new(owner, t)", 30},
		{"named arguments", "owner: ActorOwner", "Actor.new(initial_state: t, owner:)", 38},
		{"Emitter.emit", "out: Emitter<Task<Int>>", "Emitter.emit(out, t)", 31},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := scopeBindingImports + `fn f(` + tc.params + `) -> Unit
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        _ = ` + tc.call + `
        _ = Task.await(t)
    end
end`
			expectEscape(t, analyzeConcurrentRaw(src), "Task<T>", 10, tc.col)
		})
	}
}

// A function the program declares that takes a task is no hand-off, even
// one named like std's.
func TestScopeBinding_ACallOfTheProgramsOwnIsNoHandOff(t *testing.T) {
	src := scopeBindingImports + `fn send(_out: Actor<Task<Int>>, _t: Task<Int>) -> Unit
    Unit
end

fn f(out: Actor<Task<Int>>) -> Unit
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        send(out, t)
        _ = Task.await(t)
    end
end`
	for _, e := range analyzeConcurrentRaw(src) {
		t.Errorf("unexpected error: %d:%d %s", e.Line, e.Col, e.Message)
	}
}

// The scope passes to a function that takes a TaskOwner, and a task of a
// Unit body started on it may be discarded: neither is an escape.
func TestScopeBinding_PassingTheScopeIsNoEscape(t *testing.T) {
	src := scopeBindingImports + `fn start(owner: TaskOwner)
    _ = Task.spawn(owner, fn -> Unit)
end

fn f() -> Int
    concurrent scope
        start(scope)
        _ = Task.spawn(scope, fn -> Unit)
        1
    end
end`
	for _, e := range analyzeConcurrentRaw(src) {
		t.Errorf("unexpected error: %d:%d %s", e.Line, e.Col, e.Message)
	}
}
