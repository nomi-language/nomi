package stdlibadapters

import (
	"context"
	"testing"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/rt"
)

// TestRtFuncs_StreamQueues holds std/streams/host's rows to what they do
// through the generated adapters: values come out in the order they were
// put, a closed queue still hands out what it holds and then None, and a
// put on it answers false. rt's channel tests hold the queue's waits, and
// std/streams' attached tests run each row through Nomi programs.
func TestRtFuncs_StreamQueues(t *testing.T) {
	table, err := Bind(&hostadapt.Env{})
	if err != nil {
		t.Fatal(err)
	}
	fr := rt.NewFrame(context.Background())
	call := func(key string, args ...any) any {
		t.Helper()
		v, err := table[key](fr, args)
		if err != nil {
			t.Fatalf("%s: %v", key, err)
		}
		return v
	}
	text := func(v any) string { return canonText(v, false) }
	want := func(what, got, want string) {
		t.Helper()
		if got != want {
			t.Errorf("%s is %s, want %s", what, got, want)
		}
	}

	q := call("streams/host.Queue.new", int64(2))
	want("a put", text(call("streams/host.Queue.put?", q, int64(1))), `Bool(true)`)
	want("a second put", text(call("streams/host.Queue.put?", q, "two")), `Bool(true)`)
	want("an open queue", text(call("streams/host.Queue.closed?", q)), `Bool(false)`)
	want("the first take", text(call("streams/host.Queue.take", q)), `[Int(1)]`)
	want("a close", text(call("streams/host.Queue.close", q)), `Unit`)
	want("a closed queue", text(call("streams/host.Queue.closed?", q)), `Bool(true)`)
	want("a put on a closed queue", text(call("streams/host.Queue.put?", q, int64(3))), `Bool(false)`)
	want("a take of what was put before the close", text(call("streams/host.Queue.take", q)), `[String("two")]`)
	want("a take of a drained closed queue", text(call("streams/host.Queue.take", q)), `[]`)
	if _, isCloser := call("streams/host.Queue.closer", q).(rt.Closer); !isCloser {
		t.Error("a queue's closer is not the Closer an owner takes")
	}
}
