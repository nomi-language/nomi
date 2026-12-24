package irbuild

import "testing"

// Named arguments to the concurrency functions, in any order, run as the
// same call written positionally (irintrinsicnamed.go): `Task.spawn` and
// `Task.await`, and `Task.spawn` on the program's scope as on a block's, and
// `Task.map`, whose body is Nomi's.
func TestConcurrentNamedArguments_Run(t *testing.T) {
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

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{work: Startup.scope(startup)})
end

fn main()
    n = concurrent scope
        t = Task.spawn(scope, body: fn -> 3)
        Task.await(task: t)
    end
    io.inspect(n)
    one = Task.spawn(body: fn -> io.print("job"), scope: App.work)
    _ = Task.await(task: one)
    Task.map(f: fn x: Int -> io.inspect(x), source: [1], max_running: 1) |> Iter.run()
end
`, "3\njob\n1\n")
}
