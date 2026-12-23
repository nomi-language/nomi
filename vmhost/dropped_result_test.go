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

// Task.spawn takes a body of another result, its handle bound and
// awaited, on a block's scope and on an app's.
func TestDroppedResult_TaskSpawnTakesABodyOfAnyResult(t *testing.T) {
	got := runSourceOutput(t, `import
    std::io
    std::tasks.Task
end

struct App
    work: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{work: Startup.scope(startup)})
end

fn five(who: String) -> Int
    io.print("five ran on ${who}")
    5
end

fn main()
    concurrent scope
        s = Task.spawn(scope, fn -> five("a block's scope"))
        _ = Task.await(s)
    end
    t = Task.spawn(App.work, fn -> five("an app's scope"))
    _ = Task.await(t)
    io.print("done")
end
`)
	if want := "five ran on a block's scope\nfive ran on an app's scope\ndone\n"; got != want {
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

// A generic type's function takes a callback of another result, after a
// parameter the call leaves to its default: a lambda of an Int, and one
// that ends in a loop that breaks with its state.
func TestDroppedResult_ATypesFunctionTakesACallbackOfAnyResult(t *testing.T) {
	got := runSourceOutput(t, `import std::io

struct Box<T>
    value: T

    fn run(seed: T, times: Int = 2, f: (T) -> Unit) -> Unit
        Iter.each(1..=times, fn _ -> f(seed))
    end
end

fn main()
    Box.run(1, fn n ->
        io.print("got ${n}")
        n + 1
    end)
    Box.run(3, times: 1, fn n ->
        Iter.loop(n, fn k ->
            io.print("at ${k}")
            if k > 4 then
                break k
            else
                k + 1
            end
        end)
    end)
end
`)
	if want := "got 1\ngot 1\nat 3\nat 4\nat 5\n"; got != want {
		t.Fatalf("output = %q, want %q", got, want)
	}
}

// A stream's producer may end in a loop that never breaks: the reader stops
// it, and the loop's value, which it never produces, is dropped.
func TestDroppedResult_AProducerEndsInALoopThatNeverBreaks(t *testing.T) {
	got := runSourceOutput(t, `import
    std::io
    std::streams.{Emitter, Stream}
end

fn main()
    firsts =
        concurrent scope
            stream = Stream.new(scope, fn emit ->
                Iter.loop(1, fn n ->
                    Emitter.emit(emit, n)
                    n + 1
                end)
            end)

            defer Stream.stop(stream)
            stream |> Iter.take(3) |> Iter.to_list()
        end

    io.print("${firsts}")
end
`)
	if want := "[1, 2, 3]\n"; got != want {
		t.Fatalf("output = %q, want %q", got, want)
	}
}
