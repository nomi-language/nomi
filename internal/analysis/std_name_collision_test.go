package analysis_test

import "testing"

// A user file may declare a type named after a stdlib type it does not
// import. Its identity is (declaring file, name), so std/tasks' rule that
// a spawned task is awaited, which is about the stdlib's `Task.spawn`, does
// not apply to its functions. The case is paired with the stdlib type spelled the same way, which must still be
// rejected.

func TestConcurrentScope_UserTaskTypeSpawnIsNotTaskSpawn_OK(t *testing.T) {
	src := `struct Task
  n: Int

  fn spawn(n: Int) -> Task
    Task{n:}
  end

  fn spawn_all(t: Task) -> Int
    t.n
  end
end

fn demo() -> Int
  Task.spawn(4) |> Task.spawn_all()
end`
	errs := analyzeConcurrentRaw(src)
	if len(errs) != 0 {
		t.Fatalf("a user Task's functions are rejected: %v", errs)
	}
}

func TestConcurrentScope_StdTaskSpawnBesideNoUserTask_Errors(t *testing.T) {
	src := `import std::tasks.{Task, TaskScope}

fn start(scope: TaskScope) -> Unit
  t = Task.spawn(scope, fn -> 42)
  _ = Task.inspect(t)
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src), "Task bound to 't' is never awaited or canceled")
}
