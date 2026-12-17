package vmhost_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// A function that captures a block's scope and leaves the block is a
// compile error at the function, so the task it would start once the block
// has ended, which would be canceled, is never started.
func TestLoad_AFunctionCapturingABlocksScopeIsACompileError(t *testing.T) {
	_, err := vmhost.Load(writeProgram(t, `import std::tasks.Task

fn main()
    later =
        concurrent scope
            t = Task.spawn(scope, fn -> 1)
            _ = Task.await(t)
            fn -> Task.spawn(scope, fn -> 2)
        end

    u = later()
    dbg Task.await(u)
end
`))
	want := "main.nomi:8:13: this function captures `scope`, which cannot escape its enclosing concurrent block"
	if err == nil || !strings.Contains(err.Error(), want) {
		t.Fatalf("load error %v, want one holding %q", err, want)
	}
}
