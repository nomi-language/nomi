package stdlibadapters

import (
	"context"
	"testing"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/rt"
)

// TestRtFuncs_ReplySlots holds std/actors/host's rows to what they do
// through the generated adapters: a slot answered and waited on gives the
// answer, a refused one the refusal, and a withdrawal answers whether an
// untaken answer was left. rt's TestReplySlot_* hold the slot's states and
// races, and std/actors' attached tests run each row through Nomi programs.
func TestRtFuncs_ReplySlots(t *testing.T) {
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

	answered := call("actors/host.Slot.new")
	want("an answer to a waiting slot", text(call("actors/host.Slot.answer?", answered, int64(7))), `Bool(true)`)
	want("the wait", text(call("actors/host.Slot.wait?", answered)), `Bool(true)`)
	want("the answer", text(call("actors/host.Slot.value", answered)), `Int(7)`)
	want("a second answer", text(call("actors/host.Slot.answer?", answered, int64(8))), `Bool(false)`)
	want("a withdrawal after the wait took the answer", text(call("actors/host.Slot.withdraw?", answered)), `Bool(true)`)

	refused := call("actors/host.Slot.new")
	want("a refusal", text(call("actors/host.Slot.refuse", refused, "stopped")), `Unit`)
	want("the wait", text(call("actors/host.Slot.wait?", refused)), `Bool(false)`)
	want("the refusal", text(call("actors/host.Slot.value", refused)), `String("stopped")`)

	left := call("actors/host.Slot.new")
	call("actors/host.Slot.answer?", left, "lent")
	want("a withdrawal from an untaken answer", text(call("actors/host.Slot.withdraw?", left)), `Bool(true)`)
	want("the answer it hands back", text(call("actors/host.Slot.value", left)), `String("lent")`)

	early := call("actors/host.Slot.new")
	want("a withdrawal with no answer", text(call("actors/host.Slot.withdraw?", early)), `Bool(false)`)
	want("an answer after it", text(call("actors/host.Slot.answer?", early, int64(1))), `Bool(false)`)
}

// TestRtFuncs_ActorInboxes holds std/actors/host's inbox rows to what they
// do through the generated adapters: messages are taken in order, a put
// with no room answers it never waited, a hand-back and a delay of zero
// queue past the size, and a closed inbox answers a put closed and a take
// the closed message it was made with once drained. rt's TestActorInbox_*
// hold the waits, timers and feeders.
func TestRtFuncs_ActorInboxes(t *testing.T) {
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

	inbox := call("actors/host.Inbox.new", int64(1), "closed")
	want("a put with room", text(call("actors/host.Inbox.put?", inbox, int64(1))), `Bool(true)`)
	want("a put now to a full inbox", text(call("actors/host.Inbox.put_now", inbox, int64(2))), `option.Option/4.Some{0=Bool(false)}`)
	want("a hand-back", text(call("actors/host.Inbox.hand_back", inbox, int64(3))), `Unit`)
	want("a put after no delay", text(call("actors/host.Inbox.put_after", inbox, hDur(0), int64(4))), `Unit`)
	closer, ok := call("actors/host.Inbox.closer", inbox).(rt.Closer)
	if !ok {
		t.Error("the closer is not an rt.Closer")
	}
	want("the owner of the actor's helpers", text(call("tasks.Owner.of_actor", closer)), `Owner`)
	want("what a run kept, before any", text(call("actors/host.Inbox.kept", inbox, "none")), `String("none")`)
	want("a keep", text(call("actors/host.Inbox.keep", inbox, int64(7))), `Unit`)
	want("what a run kept", text(call("actors/host.Inbox.kept", inbox, "none")), `Int(7)`)
	want("the close", text(call("actors/host.Inbox.close", inbox)), `Unit`)
	want("a put to a closed inbox", text(call("actors/host.Inbox.put?", inbox, int64(5))), `Bool(false)`)
	want("a put now to a closed inbox", text(call("actors/host.Inbox.put_now", inbox, int64(6))), `option.Option/4.None{}`)
	for _, v := range []string{`Int(1)`, `Int(3)`, `Int(4)`, `String("closed")`, `String("closed")`} {
		want("the next take", text(call("actors/host.Inbox.take", inbox)), v)
	}
}
