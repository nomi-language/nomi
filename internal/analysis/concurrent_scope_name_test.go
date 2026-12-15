package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// scopeBindingImports is the header of each fixture below: the names a block
// that binds its Scope is written with.
const scopeBindingImports = "import\n    std::actors.{Actor, Reply}\n    std::duration.Duration\n    std::streams.Emit\n    std::tasks.{Owner, Scope, Task}\nend\n\n"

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
// block as the block's value, as a value returned from inside it, as a value
// cast to an actor or inside a value that leaves.
func TestScopeBinding_DoesNotLeaveItsBlock(t *testing.T) {
	for _, tc := range []struct {
		name, src string
		line, col int
	}{
		{"the block's value", `fn f() -> Scope
    concurrent scope
        scope
    end
end`, 10, 9},
		{"returned", `fn f(early: Bool, other: Scope) -> Scope
    concurrent scope
        if early then return scope
        other
    end
end`, 10, 30},
		{"cast to an actor", `fn f(out: Actor<Scope>) -> Unit
    concurrent scope
        _ = Actor.cast(out, scope)
    end
end`, 10, 29},
		{"stored in a returned struct", `struct Holder
    scope: Scope
end

fn f() -> Holder
    concurrent scope
        Holder{scope:}
    end
end`, 14, 9},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := scopeBindingImports + tc.src
			expectEscape(t, analyzeConcurrentRaw(src), "Scope", tc.line, tc.col)
		})
	}
}

// A Task handle a block hands to another task leaves it, as the spec's rule
// 3 says: cast to an actor, sent as a call's reply, emitted on a stream.
// The actor, reply or emitter it goes through stays, whatever argument it
// is written as.
func TestScopeBinding_TaskHandedToAnotherTaskLeaves(t *testing.T) {
	for _, tc := range []struct {
		name, params, call string
		col                int
	}{
		{"Actor.cast", "out: Actor<Task<Int>>", "Actor.cast(out, t)", 29},
		{"named arguments", "out: Actor<Task<Int>>", "Actor.cast(message: t, actor: out)", 33},
		{"Actor.cast_now", "out: Actor<Task<Int>>", "Actor.cast_now(out, t)", 33},
		{"Actor.cast_after", "out: Actor<Task<Int>>", "Actor.cast_after(out, Duration.seconds(1), t)", 56},
		{"Reply.send", "out: Reply<Task<Int>>", "Reply.send(out, t)", 29},
		{"Emit.emit", "out: Emit<Task<Int>>", "Emit.emit(out, t)", 28},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := scopeBindingImports + `fn f(` + tc.params + `) -> Unit
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        _ = ` + tc.call + `
        _ = Task.await(t)
    end
end`
			expectEscape(t, analyzeConcurrentRaw(src), "Task<T>", 11, tc.col)
		})
	}
}

// A function the program declares that takes a task is no hand-off, even
// one named like std's.
func TestScopeBinding_ACallOfTheProgramsOwnIsNoHandOff(t *testing.T) {
	src := scopeBindingImports + `fn cast(_out: Actor<Task<Int>>, _t: Task<Int>) -> Unit
    Unit
end

fn f(out: Actor<Task<Int>>) -> Unit
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        cast(out, t)
        _ = Task.await(t)
    end
end`
	for _, e := range analyzeConcurrentRaw(src) {
		t.Errorf("unexpected error: %d:%d %s", e.Line, e.Col, e.Message)
	}
}

// The scope passes to a function that takes an Owner, and a task started on
// it may be discarded: neither is an escape.
func TestScopeBinding_PassingTheScopeIsNoEscape(t *testing.T) {
	src := scopeBindingImports + `fn start(owner: Owner)
    _ = Owner.spawn(owner, fn -> Unit)
end

fn f() -> Int
    concurrent scope
        start(scope)
        _ = Owner.spawn(scope, fn -> Unit)
        1
    end
end`
	for _, e := range analyzeConcurrentRaw(src) {
		t.Errorf("unexpected error: %d:%d %s", e.Line, e.Col, e.Message)
	}
}
