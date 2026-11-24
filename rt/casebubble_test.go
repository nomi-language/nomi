package rt

import (
	"context"
	"testing"

	"github.com/nomi-language/nomi/rt/vclock"
)

// bubbleThen is vclock.RunCase with then run inside the bubble after the
// case's own cleanup has returned: what a task the case left running does
// once the case has ended its supervisors and before the bubble does.
func bubbleThen(then func()) func(body func() error, cleanup func()) error {
	return func(body func() error, cleanup func()) error {
		return vclock.RunCase(body, func() {
			cleanup()
			then()
		})
	}
}

// A drain hook a virtual-clock case registers after its cleanup runs at
// once, inside the case's bubble, and the next case's drain does not run
// it. Run by the next case, it would close a channel the first case's
// bubble made, and Go ends the process for that ("close of synctest channel
// from outside bubble"), so a regression stops this test binary.
func TestRunBubbled_AHookRegisteredAfterTheCleanupStaysInItsCase(t *testing.T) {
	ResetSupervisors()
	defer ResetSupervisors()

	var lateClosed bool
	err := RunBubbled(bubbleThen(func() {
		late := ChannelBuffered[Int](1)
		SenderCloseOnDrain(late.Sender)
		lateClosed = ReceiverReceive(NewFrame(context.Background()), late.Receiver).Tag == TagNone
	}), func() error { return nil })
	if err != nil {
		t.Fatalf("the first case: %v", err)
	}
	if !lateClosed {
		t.Error("a channel registered after the case's cleanup was not closed at once")
	}
	if err := RunBubbled(vclock.RunCase, func() error { return nil }); err != nil {
		t.Fatalf("the next case: %v", err)
	}
}
