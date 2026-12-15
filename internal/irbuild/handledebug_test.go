package irbuild

import "testing"

// A task renders as `<task>` (spec §12 *Display and Debug*) by every
// spelling of its Debug: the type's own `Task.inspect`, which names std's
// impl by its type, `Debug.inspect`, `io.inspect`, `dbg` and a generic
// function's `Debug.inspect`. As a part it renders the same in a struct
// through its derived Debug (Counter's is what Config's calls), a List, a
// Vector, a tuple, a Map value, an Option and a Result payload, an enum
// variant's payload and a list of structs.
func TestHandleInspect_EverySpellingPrintsTheSpecsText(t *testing.T) {
	irRunSource(t, `import
    std::io
    std::tasks.Task
end

struct Counter
    job: Task<Int>
end

struct Config
    counter: Counter
end

enum Slot
    Empty
    Full Task<Int>
end

fn show<T>(x: T) -> String
    Debug.inspect(x)
end

fn main()
    concurrent scope
        t = Task.spawn(scope, fn -> 1)
        io.print(Task.inspect(t))
        io.print(Debug.inspect(t))
        io.inspect(t)
        dbg t
        io.print(show(t))
        io.inspect(Config{counter: Counter{job: t}})
        io.print(Debug.inspect([t]))
        io.print(Debug.inspect(Vector[t]))
        io.print(Debug.inspect((t, 1)))
        io.print(Debug.inspect({"a" => t}))
        m: Option<Task<Int>> = Some(t)
        io.print(Debug.inspect(m))
        r: Result<Task<Int>, String> = Ok(t)
        dbg r
        io.inspect(Slot.Full(t))
        io.inspect([Counter{job: t}])
        _ = Task.await(t)
    end
end
`, `<task>
<task>
<task>
dbg line 29: t = <task>
<task>
Config{counter: Counter{job: <task>}}
[<task>]
Vector[<task>]
(<task>, 1)
{"a" => <task>}
Some(<task>)
dbg line 39: r = Ok(<task>)
Full(<task>)
[Counter{job: <task>}]
`)
}
