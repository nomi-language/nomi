package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

const unreadBatchMessage = "`Task.spawn_all` starts its tasks as its results are read, and `_ =` reads none; end the pipe with `Iter.each(fn _ -> Unit)`"

// A `_ =` binding of `Task.spawn_all`'s walk reads no result, so it would
// start no task: an error at the call, however the call is written.
func TestUnreadBatch_ADiscardedWalkIsRejected(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"a pipe's last stage", "_ = [1, 2] |> Task.spawn_all(fn n -> n * 2, max_running: 2)"},
		{"a plain call", "_ = Task.spawn_all([1, 2], fn n -> n * 2, max_running: 2)"},
		{"a walk of another walk", "_ = [1] |> Task.spawn_all(fn n -> n, max_running: 1) |> Task.spawn_all(fn n -> n, max_running: 1)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := "import std::tasks.Task\n\nfn main()\n    " + tc.body + "\nend\n"
			errs := analyzeConcurrentRaw(src)
			if len(errs) != 1 {
				t.Fatalf("want one error, got %d: %v", len(errs), errs)
			}
			e := errs[0]
			if e.Code != analysis.UnreadBatchCode || e.Message != unreadBatchMessage || e.Line != 4 {
				t.Fatalf("got %d:%d %s %q, want line 4 %s %q", e.Line, e.Col, e.Code, e.Message, analysis.UnreadBatchCode, unreadBatchMessage)
			}
		})
	}
}

// A walk a lambda ends in, where the lambda is a callback whose result is
// Unit, is read by nothing either.
func TestUnreadBatch_AWalkEndingAUnitCallbackIsRejected(t *testing.T) {
	want := "`Task.spawn_all` starts its tasks as its results are read, and a function whose result is Unit reads none; end the pipe with `Iter.each(fn _ -> Unit)`"
	for _, tc := range []struct{ name, body string }{
		{"one line", "Iter.each([1, 2], fn n -> [n] |> Task.spawn_all(fn x -> x, max_running: 1))"},
		{"a block's last line", "Iter.each([1, 2], fn n ->\n        m = n + 1\n        Task.spawn_all([m], fn x -> x, max_running: 1)\n    end)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := "import std::tasks.Task\n\nfn main()\n    " + tc.body + "\nend\n"
			errs := analyzeConcurrentRaw(src)
			if len(errs) != 1 || errs[0].Code != analysis.UnreadBatchCode || errs[0].Message != want {
				t.Fatalf("want one %s error %q, got %v", analysis.UnreadBatchCode, want, errs)
			}
		})
	}
}

// A walk whose results are read is not this error, nor is a walk a
// function answers for its caller to read.
func TestUnreadBatch_AReadWalkIsAccepted(t *testing.T) {
	src := `import std::tasks.Task

fn doubled(xs: List<Int>) -> Iter<Int>
    xs |> Task.spawn_all(fn n -> n * 2, max_running: 2)
end

fn main()
    [1, 2] |> Task.spawn_all(fn n -> n * 2, max_running: 2) |> Iter.each(fn _ -> Unit)
    _ = doubled([3]) |> Iter.to_list()
    _ = Iter.map([1], fn n -> [n] |> Task.spawn_all(fn x -> x, max_running: 1)) |> Iter.to_list()
    Iter.each([[1]], fn xs -> xs |> Task.spawn_all(fn x -> x, max_running: 1) |> Iter.each(fn _ -> Unit))
    _ = Task.spawn_all_ok([1], fn n -> if n > 0 then Ok(n) else Err("no"), max_running: 1)
end
`
	expectNoErrorsT(t, analyzeConcurrentRaw(src))
}
