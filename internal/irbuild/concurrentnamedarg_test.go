package irbuild

import "testing"

// Named arguments to the concurrency functions, in any order, run as the
// same call written positionally (irintrinsicnamed.go): `Task.spawn`,
// `Task.await`, `Task.await_all` and `Task.spawn_all`, and `Task.spawn` on
// a pool as on a scope.
func TestConcurrentNamedArguments_Run(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	irRunSource(t, `import
    std::io
    std::supervisors.TaskPool
    std::tasks.Task
end

struct App
    work: TaskPool
end

fn boot() -> Result<App, String>
    Ok(App{work: TaskPool.new(1)})
end

fn main()
    n = concurrent scope
        t = Task.spawn(scope, body: fn -> 3)
        Task.await(task: t)
    end
    io.inspect(n)
    one = Task.spawn(body: fn -> io.print("job"), owner: App.work)
    _ = Task.await_all(tasks: [one])
    _ = concurrent scope
        Task.await_all(Task.spawn_all(f: fn x: Int -> io.inspect(x), source: [1], max_running: 1, scope: scope))
    end
end
`, "3\njob\n1\n")
}
