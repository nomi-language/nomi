package vmhost_test

import "testing"

// Task.spawn_all given a function whose parameter is wider than the
// source's element (`List<Display>` over `List<Int>` rows, `Display` over
// Ints) runs it on each element: the function enters through an adapter of
// the type the checker instantiated `f` at (ownerSpawnAll, funcWiden).
func TestSpawnAll_AFunctionOverAWiderParameterRuns(t *testing.T) {
	got := runSourceOutput(t, `import
    std::io
    std::tasks.Task
end

fn count(xs: List<Display>) -> Int
    List.length(xs)
end

fn show(x: Display) -> String
    "<${x}>"
end

fn main()
    counts =
        concurrent scope
            [[1], [2, 3]] |> then &Task.spawn_all(scope, &1, count, max_running: 2) |> Task.await_all()
        end
    io.inspect(counts)
    shown =
        concurrent scope
            [4, 5] |> then &Task.spawn_all(scope, &1, show, max_running: 1) |> Task.await_all()
        end
    io.inspect(shown)
end
`)
	if want := "[1, 2]\n[\"<4>\", \"<5>\"]\n"; got != want {
		t.Fatalf("the program printed %q, want %q", got, want)
	}
}
