package rt

import (
	"context"
	"errors"
	"testing"
	"time"
)

type unstoppableKey struct{}

// A cleanup's frame (Unstoppable) of a canceled task keeps the task's
// context values, does not end with the task's cancellation, and ends with
// the final stop the context carries, here a host's.
func TestUnstoppable_EndsWithTheFinalStopAndNotTheTasksCancel(t *testing.T) {
	deadline := time.Now().Add(time.Hour)
	host, endHost := context.WithDeadline(context.WithValue(context.Background(), unstoppableKey{}, "values"), deadline)
	defer endHost()
	main := NewHostFrame(host)
	task, cancelTask := context.WithCancel(main.ctx)
	cancelTask()
	fr := &Frame{ctx: task, stop: stopFlag(task), inTask: true}
	if !fr.Ended() {
		t.Fatal("the canceled task's frame has not ended; the test needs it ended")
	}

	cleanup := Unstoppable(fr)
	if cleanup.Stoppable() {
		t.Error("the cleanup's frame has a safe point")
	}
	if cleanup.Ended() {
		t.Error("the cleanup's frame ended with the task's cancellation")
	}
	select {
	case <-cleanup.ctx.Done():
		t.Error("the cleanup's context is done before its final stop ended")
	default:
	}
	if got := cleanup.ctx.Value(unstoppableKey{}); got != "values" {
		t.Errorf("the cleanup's context reads %v for the host's value, want %q", got, "values")
	}
	if got, ok := cleanup.ctx.Deadline(); !ok || !got.Equal(deadline) {
		t.Errorf("the cleanup's deadline is %v, %v; want the host's %v", got, ok, deadline)
	}
	// A block the cleanup opens ends with it.
	block, endBlock := context.WithCancel(cleanup.ctx)
	defer endBlock()

	endHost()
	select {
	case <-cleanup.ctx.Done():
	case <-time.After(10 * time.Second):
		t.Fatal("the cleanup's context did not end with its final stop")
	}
	if !errors.Is(cleanup.ctx.Err(), context.Canceled) {
		t.Errorf("the ended cleanup's context answers %v, want context.Canceled", cleanup.ctx.Err())
	}
	select {
	case <-block.Done():
	case <-time.After(10 * time.Second):
		t.Fatal("a context derived from the cleanup's did not end with it")
	}
}

// A lineage with no final stop has cleanups whose waits nothing but their
// own end stops, and a deadlock check counts such a wait as one nothing
// outside the tasks could end; under a final stop with a deadline it
// could.
func TestUnstoppable_AWaitOfACleanupCouldWakeOnlyByItsFinalStop(t *testing.T) {
	task, cancelTask := context.WithCancel(context.Background())
	cancelTask()
	cleanup := Unstoppable(&Frame{ctx: task, stop: stopFlag(task)})
	if cleanup.ctx.Done() != nil {
		t.Error("a cleanup with no final stop has a context that can end")
	}
	w := wait{kind: waitStreamValue, ctx: cleanup.ctx}
	if w.couldWake() {
		t.Error("a cleanup's wait counts as one its task's cancel could wake")
	}

	host, endHost := context.WithTimeout(context.Background(), time.Hour)
	defer endHost()
	under, cancelUnder := context.WithCancel(NewHostFrame(host).ctx)
	cancelUnder()
	w = wait{kind: waitStreamValue, ctx: Unstoppable(&Frame{ctx: under}).ctx}
	if !w.couldWake() {
		t.Error("a cleanup's wait under a final stop with a deadline counts as one nothing could wake")
	}
}

// WithCancel's cancel, a test case's limit or a host's end of a call, is the
// final stop of the frame it answers: it ends a cleanup's waits there, where
// a cancellation under it does not.
func TestWithCancel_IsTheFinalStopOfItsFrame(t *testing.T) {
	fr, cancel := WithCancel(NewFrame(context.Background()))
	defer cancel()
	task, cancelTask := context.WithCancel(fr.ctx)
	cancelTask()
	cleanup := Unstoppable(&Frame{ctx: task})
	if cleanup.Ended() {
		t.Fatal("the cleanup's frame ended with the task's cancellation")
	}
	cancel()
	if !cleanup.Ended() {
		t.Error("the cleanup's frame did not end with WithCancel's cancel")
	}
}

// A supervised task's final stop is the supervisor registry's root, which
// the drain ends, not the final stop of the frame that spawned it.
func TestSupervisorTask_ItsFinalStopIsTheDrainsEnd(t *testing.T) {
	ResetSupervisors()
	defer ResetSupervisors()
	host, endHost := context.WithCancel(context.Background())
	defer endHost()
	spawner := EnterBoot(NewHostFrame(host))
	sup := newTestSupervisor(spawner, 1, 0)
	seen := make(chan context.Context, 1)
	SupervisorSpawn(spawner, Site{}, sup, func(fr *Frame) Unit {
		seen <- finalStopOf(fr.ctx)
		return Unit{}
	})
	if got, want := <-seen, supervisors().root; got != want {
		t.Errorf("the supervised task's final stop is %v, want the registry's root %v", got, want)
	}
}
