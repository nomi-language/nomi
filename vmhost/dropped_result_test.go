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

// A lambda whose result is Unit may end in a `dbg`, which prints and whose
// value is dropped, a Result's included: in a generic, an interface's and a plain function's
// callback, after a `continue` guard, and in a loop's body.
func TestDroppedResult_ACallbackEndsInADbg(t *testing.T) {
	got := runSourceOutput(t, `import std::io

interface Runs
    fn run(value: self, f: (Int) -> Unit) -> Unit
end

impl Runs for Int
    fn run(value: Int, f: (Int) -> Unit) -> Unit
        f(value)
    end
end

fn plain(f: (Int) -> Unit) -> Unit
    f(5)
end

fn show<T>(xs: List<T>) -> Unit
    Iter.each(xs, fn x -> dbg x)
end

fn main()
    Iter.each([1, 2], fn n -> dbg n)
    Iter.each([1, 2, 3], fn n ->
        if n == 2 then
            continue
        end
        io.print("got one")
        dbg n
    end)
    Runs.run(4, fn n -> n |> dbg)
    plain(fn n -> dbg n + 1)
    show(["a"])
    Iter.loop(fn ->
        done = List.length([1]) == 1
        if done then
            break
        end
        dbg done
    end)
    kept = [6] |> Iter.map(fn n -> dbg n) |> Iter.to_list()
    io.print("${kept}")
    Iter.each([7, 8], fn n -> dbg half(n))
    plain(fn n -> half(n) |> dbg)
end

fn half(n: Int) -> Result<Int, String>
    if Int.remainder(n, 2) == 0 then Ok(n / 2) else Err("odd")
end
`)
	want := "dbg line 22: n = 1\ndbg line 22: n = 2\n" +
		"got one\ndbg line 28: n = 1\ngot one\ndbg line 28: n = 3\n" +
		"dbg line 30: n = 4\ndbg line 31: n + 1 = 6\ndbg line 18: x = \"a\"\n" +
		"dbg line 40: n = 6\n[6]\n" +
		"dbg line 42: half(n) = Err(\"odd\")\ndbg line 42: half(n) = Ok(4)\ndbg line 43: half(n) = Err(\"odd\")\n"
	if got != want {
		t.Fatalf("output = %q, want %q", got, want)
	}
}
