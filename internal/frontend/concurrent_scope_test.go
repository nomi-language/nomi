package frontend_test

import (
	"strings"
	"testing"
)

// Rule 1 of structured concurrency (spec §16 *Static guarantees*) follows
// calls across files, as the boot-only check does (analysis.CheckBootScope):
// a function in one file that starts a task in its caller's block is legal
// to declare, and another file's call of it outside every block is the
// error, at that call.

const spawningHelper = `import std::tasks.Task

pub fn start() -> Task<Int>
    Task.spawn(fn -> 1)
end
`

func TestConcurrentScope_ACallIntoAnotherFilesSpawningFunctionOutsideABlockIsRejected(t *testing.T) {
	got := checkShop(t, map[string]string{
		"main.nomi": `import
    helper
    std::tasks.Task
end

fn main()
    t = helper.start()
    _ = Task.await(t)
end
`,
		"helper.nomi": spawningHelper,
	})
	want := "main.nomi:7:21: `start` starts a task in its caller's block, so call it inside a `concurrent` block"
	if len(got) != 1 || !strings.HasPrefix(got[0], want) {
		t.Fatalf("got %q; want one error starting %q", got, want)
	}
}

func TestConcurrentScope_ACallIntoAnotherFilesSpawningFunctionInABlockIsAccepted(t *testing.T) {
	got := checkShop(t, map[string]string{
		"main.nomi": `import
    helper
    std::tasks.Task
end

fn main()
    _ =
        concurrent
            t = helper.start()
            Task.await(t)
        end
end
`,
		"helper.nomi": spawningHelper,
	})
	if len(got) != 0 {
		t.Fatalf("the front end rejects a call inside a block: %q", got)
	}
}

// The call may also be in a function that starts a task in its caller's
// block itself, a third file's, which main calls inside a block.
func TestConcurrentScope_ACallInAFunctionCalledInABlockIsAccepted(t *testing.T) {
	got := checkShop(t, map[string]string{
		"main.nomi": `import
    middle
    std::tasks.Task
end

fn main()
    _ =
        concurrent
            t = middle.twice()
            Task.await(t)
        end
end
`,
		"middle.nomi": `import
    helper
    std::tasks.Task
end

pub fn twice() -> Task<Int>
    _ = helper.start()
    helper.start()
end
`,
		"helper.nomi": spawningHelper,
	})
	if len(got) != 0 {
		t.Fatalf("the front end rejects a call through a function called inside a block: %q", got)
	}
}

// A file other than the entry is checked too: an internal function of
// another file that main calls outside every block.
func TestConcurrentScope_AnInternalFunctionOfAnotherFileIsReportedAtMainsCall(t *testing.T) {
	got := checkShop(t, map[string]string{
		"main.nomi": `import helper

fn main()
    helper.go()
end
`,
		"helper.nomi": `import std::tasks.Task

fn go()
    t = Task.spawn(fn -> 1)
    _ = Task.await(t)
end
`,
	})
	want := "main.nomi:4:14: `go` starts a task in its caller's block, so call it inside a `concurrent` block"
	if len(got) != 1 || !strings.HasPrefix(got[0], want) {
		t.Fatalf("got %q; want one error starting %q", got, want)
	}
}
