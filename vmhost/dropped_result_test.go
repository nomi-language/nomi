package vmhost_test

import "testing"

// A call that expects a function returning Unit takes no other
// (internal/analysis, dropped_result_test.go). A lambda that discards its
// value with `_ =` returns Unit, and runs what it discards.

// A generic function's Unit callback runs what the lambda discards.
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
    run3(1, fn -> _ = five())
    io.print("done")
end
`)
	if want := "five ran\ndone\n"; got != want {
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

// Iter.each runs a lambda that discards a value, bound to a name, written in
// place and in a pipe.
func TestDroppedResult_IterEachRunsADiscardingLambda(t *testing.T) {
	got := runSourceOutput(t, `import std::io

fn shout(s: String) -> String
    io.print(s)
    s
end

fn main()
    Iter.each(["a", "b"], fn s -> _ = shout(s))
    f = fn s: String -> _ = shout(s)
    Iter.each(["c"], f)
    ["d"] |> Iter.each(fn s -> _ = shout(s))
end
`)
	if want := "a\nb\nc\nd\n"; got != want {
		t.Fatalf("output = %q, want %q", got, want)
	}
}

// A generic type's function takes a callback, after a parameter the call
// leaves to its default, that discards the value of a loop.
func TestDroppedResult_ATypesFunctionRunsADiscardedLoop(t *testing.T) {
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
    end)
    Box.run(3, times: 1, fn n ->
        _ = Iter.loop(n, fn k ->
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

// A stream's producer may discard a loop that never breaks: the reader stops
// it.
func TestDroppedResult_AProducerEndsInALoopThatNeverBreaks(t *testing.T) {
	got := runSourceOutput(t, `import
    std::io
    std::streams.{Emitter, Stream}
end

fn main()
    firsts =
        concurrent scope
            stream = Stream.new(scope, fn emit ->
                _ = Iter.loop(1, fn n ->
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
