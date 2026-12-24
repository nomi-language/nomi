package irbuild

import "testing"

// `Task.spawn` takes any function value of its type, not only a lambda
// literal: a named function and a bound lambda. It takes its scope from
// any operand, a struct field and a conditional included, and from each
// element's call in an Iter.map. `Task.map` takes any Iter, as std
// declares: a Vector, a Set, a Range and a lazy Iter.
func TestConcurrentOperands_Run(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	irRunSource(t, `import
    std::io
    std::tasks.Task
end

struct App
    work: ConcurrentScope
end

struct Holder
    sup: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{work: Startup.scope(startup)})
end

fn seven() -> Int
    7
end

fn job() -> Unit
    io.print("job")
end

fn double(n: Int) -> Int
    n * 2
end

fn main()
    f = fn -> 8
    n = concurrent scope
        a = Task.spawn(scope, seven)
        b = Task.spawn(scope, f)
        Task.await(a) + Task.await(b)
    end
    io.inspect(n)
    h = Holder{sup: App.work}
    _ = Task.await(Task.spawn(h.sup, job))
    _ = Task.await(Task.spawn(if n > 0 then App.work else h.sup, job))
    from_vector = Vector[1, 2] |> Task.map(double, max_running: 2) |> Iter.to_list()
    from_set = Set[3] |> Task.map(double, max_running: 1) |> Iter.to_list()
    from_range = 1..=2 |> Task.map(double, max_running: 1) |> Iter.to_list()
    from_iter = [4] |> Iter.map(fn x: Int -> x + 1) |> Task.map(double, max_running: 1) |> Iter.to_list()
    io.inspect([from_vector, from_set, from_range, from_iter])
    _ = Vector[1] |> Iter.map(fn x: Int -> Task.spawn(App.work, fn -> io.inspect(x))) |> Iter.map(Task.await) |> Iter.to_list()
    _ = [3] |> Iter.map(fn x: Int -> Task.spawn(App.work, fn -> io.inspect(x))) |> Iter.map(Task.await) |> Iter.to_list()
    _ = 5..=5 |> Iter.map(fn x: Int -> Task.spawn(App.work, fn -> io.inspect(x))) |> Iter.map(Task.await) |> Iter.to_list()
end
`, "15\njob\njob\n[[2, 4], [6], [2, 4], [10]]\n1\n3\n5\n")
}
