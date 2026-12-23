package frontend_test

import (
	"testing"
)

// A function in one file starts a task in the block whose scope another
// file's caller passes it: the task is that block's, and the caller settles
// the handle it binds.
func TestConcurrentScope_AnotherFilesFunctionSpawnsOnThePassedScope(t *testing.T) {
	got := checkShop(t, map[string]string{
		"main.nomi": `import
    helper
    std::tasks.Task
end

fn main()
    _ =
        concurrent scope
            t = helper.start(scope)
            Task.await(t)
        end
end
`,
		"helper.nomi": `import std::tasks.{Task, TaskScope}

pub fn start(scope: TaskScope) -> Task<Int>
    Task.spawn(scope, fn -> 1)
end
`,
	})
	if len(got) != 0 {
		t.Fatalf("the front end rejects a spawn on a passed scope: %q", got)
	}
}
