package irbuild

import "testing"

// Named arguments to the concurrency functions, in any order, run as the
// same call written positionally (irintrinsicnamed.go): `Task.spawn`,
// `Task.await`, `Task.await_all`, `Owner.spawn` and `Task.spawn_each`.
func TestConcurrentNamedArguments_Run(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	irRunSource(t, `import
    std::io
    std::supervisors.Supervisor
    std::tasks.{Owner, Task}
end

struct App
    work: Supervisor
end

fn boot() -> Result<App, String>
    Ok(App{work: Supervisor.new(1)})
end

fn main()
    n = concurrent scope
        t = Task.spawn(scope, body: fn -> 3)
        Task.await(task: t)
    end
    io.inspect(n)
    one = Owner.spawn(body: fn -> io.print("job"), owner: App.work)
    _ = Task.await_all(tasks: [one])
    hs = Task.spawn_each(f: fn x: Int -> io.inspect(x), source: [1], owner: App.work)
    _ = Task.await_all(hs)
end
`, "3\njob\n1\n")
}
