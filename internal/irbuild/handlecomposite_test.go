package irbuild

import "testing"

// A struct field and an enum variant's field may hold a task of a
// structural composite (`Map<String, Int>`, `List<Int>`, `(Int,
// List<String>)`): the composite's parts end, so the field's check does
// too. The handle reads back through the field and is awaited through it.
func TestIRHandleOfCompositeInAField_Runs(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	const src = `import
    std::io
    std::tasks.Task
end

pub struct M
    state: Task<Map<String, Int>>
end

struct Pair
    job: Task<(Int, List<String>)>
end

struct Job
    task: Task<List<Int>>
end

enum Msg
    Put {rows: Task<List<Int>>}
end

fn size(m: M) -> Int
    Task.await(m.state) |> Map.size()
end

fn main()
    results =
        concurrent scope
            m = M{state: Task.spawn(scope, fn -> {"b" => 2, "c" => 3})}
            p = Pair{job: Task.spawn(scope, fn -> (7, ["x"]))}
            j = Job{task: Task.spawn(scope, fn -> [1, 2, 3])}
            rows = Task.spawn(scope, fn -> [4])

            msg =
                case (Msg.Put{rows:})
                    Msg.Put{rows: r} -> Task.await(r) == [4]
                end

            _ = Task.await(rows)

            [
                "awaited ${size(m)}",
                "pair ${Task.await(p.job) == (7, ["x"])}",
                "msg ${msg}",
                "job ${Task.await(j.task) == [1, 2, 3]}",
            ]
        end

    Iter.each(results, io.print)
end
`
	irRunSource(t, src, "awaited 2\npair True\nmsg True\njob True\n")
}
