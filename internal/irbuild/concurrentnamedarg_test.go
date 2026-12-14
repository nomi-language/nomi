package irbuild

import "testing"

// Named arguments to the concurrency functions, in any order, run as the
// same call written positionally (irintrinsicnamed.go): `Sender.send`,
// `Receiver.receive`, `Context.with_value` and `Context.value` (whose type
// witness stays a name), `Task.spawn`, `Task.await`, `Task.await_all`,
// `Owner.spawn` and `Task.spawn_each`. Each declined with "a named
// argument". The operands run in written order, as any call's named
// arguments do: `value` prints before `sender`.
func TestConcurrentNamedArguments_Run(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	irRunSource(t, `import
    std::channels.{Channel, Receiver, Sender}
    std::io
    std::supervisors.Supervisor
    std::tasks.{Owner, Task}
end

type TraceId String end

struct App
    context: Context
    work: Supervisor
end

fn boot() -> Result<App, String>
    Ok(App{context: Context.root(), work: Supervisor.new(1)})
end

fn noisy<T>(label: String, v: T) -> T
    io.print(label)
    v
end

fn main()
    ch = Channel.buffered<Int>(2)
    sent = Sender.send(value: noisy("value", 1), sender: noisy("sender", ch.sender))
    io.print(Result.ok?(sent))
    io.inspect(Receiver.receive(receiver: ch.receiver))
    c = Context.with_value(value: TraceId("t"), c: Context.root())
    io.inspect(Context.value(value_type: TraceId, c:))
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
`, "value\nsender\nTrue\nSome(1)\nSome(TraceId(\"t\"))\n3\njob\n1\n")
}
