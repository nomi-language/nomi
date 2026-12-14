package vmhost_test

import "testing"

// A function of any result but a Result, passed where a generic call expects
// a function returning Unit, runs there with its result dropped: the checker
// records the drop at the argument (analysis.Conversion.DropsResult), and the
// builder wraps the function in an adapter that answers Unit, or, for
// Iter.each, which drops every result, calls it as it is. A Result is
// refused (internal/analysis, dropped_result_test.go).

// A generic function's Unit callback takes a lambda and a named function of
// another result.
func TestDroppedResult_AGenericCallbackRunsTheFunction(t *testing.T) {
	got := runSourceOutput(t, `import std::io

fn five() -> Int
    io.print("five ran")
    5
end

fn run3<T>(_x: T, body: () -> Unit) -> Unit
    body()
end

fn main()
    run3(1, fn -> five())
    run3(1, five)
    io.print("done")
end
`)
	if want := "five ran\nfive ran\ndone\n"; got != want {
		t.Fatalf("output = %q, want %q", got, want)
	}
}

// Owner.spawn takes a body of another result on a block's scope and on a
// supervisor.
func TestDroppedResult_OwnerSpawnTakesABodyOfAnyResult(t *testing.T) {
	got := runSourceOutput(t, `import
    std::io
    std::supervisors.Supervisor
    std::tasks.{Owner, Task}
end

struct App
    context: Context
    work: Supervisor
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{context: Context.root(), work: Supervisor.new(2)})
end

fn five(who: String) -> Int
    io.print("five ran on ${who}")
    5
end

fn main()
    concurrent scope
        _ = Owner.spawn(scope, fn -> five("a scope"))
    end
    t = Owner.spawn(App.work, fn -> five("a supervisor"))
    _ = Task.await(t)
    io.print("done")
end
`)
	if want := "five ran on a scope\nfive ran on a supervisor\ndone\n"; got != want {
		t.Fatalf("output = %q, want %q", got, want)
	}
}

// Iter.each calls a function of another result, by name, through a binding
// and as a lambda.
func TestDroppedResult_IterEachDropsEachResult(t *testing.T) {
	got := runSourceOutput(t, `import std::io

fn shout(s: String) -> String
    io.print(s)
    s
end

fn main()
    Iter.each(["a", "b"], shout)
    f = fn s: String -> shout(s)
    Iter.each(["c"], f)
    ["d"] |> Iter.each(fn s -> shout(s))
end
`)
	if want := "a\nb\nc\nd\n"; got != want {
		t.Fatalf("output = %q, want %q", got, want)
	}
}
