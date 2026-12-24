package rt

import (
	"context"
	"math"
	"testing"
	"time"
)

// A task TaskScopeSpawnWithTimeout starts answers a deadline the wait away, the
// parent's when that is earlier, and now for a wait of zero or less, and
// the deadline ends nothing: the task's context is still open past it, and
// a cancel ends it.
func TestTaskScopeSpawnWithTimeout_TheTaskAnswersTheWaitsDeadline(t *testing.T) {
	seen := func(parent context.Context, wait Duration) (time.Time, bool, error) {
		fr := EnterScope(NewFrame(parent))
		defer ScopeExit(fr, Site{})
		type answer struct {
			at  time.Time
			ok  bool
			err error
		}
		h := TaskScopeSpawnWithTimeout(fr, Site{}, TaskScopeOfBlock(fr), wait, func(task *Frame) answer {
			at, ok := task.Context().Deadline()
			return answer{at, ok, task.Context().Err()}
		})
		a := TaskAwait(fr, Site{}, h)
		return a.at, a.ok, a.err
	}

	before := time.Now()
	at, ok, err := seen(context.Background(), Duration(time.Hour))
	if !ok || at.Before(before.Add(time.Hour)) || at.After(time.Now().Add(time.Hour)) {
		t.Errorf("an hour's wait answers %v, %v; want a deadline an hour from the spawn", at, ok)
	}
	if err != nil {
		t.Errorf("the task's context ended with %v before any cancel", err)
	}

	early, cancel := context.WithTimeout(context.Background(), time.Minute)
	defer cancel()
	parentAt, _ := early.Deadline()
	if at, ok, _ := seen(early, Duration(time.Hour)); !ok || !at.Equal(parentAt) {
		t.Errorf("under a minute's deadline an hour's wait answers %v, %v; want the parent's %v", at, ok, parentAt)
	}

	for _, wait := range []Duration{0, -1, math.MinInt64} {
		before := time.Now()
		at, ok, err := seen(context.Background(), wait)
		if !ok || at.Before(before) || at.After(time.Now()) {
			t.Errorf("a wait of %d answers %v, %v; want a deadline at the spawn", wait, at, ok)
		}
		if err != nil {
			t.Errorf("a wait of %d ended the task's context with %v; the deadline ends nothing", wait, err)
		}
	}

	before = time.Now()
	if at, ok, _ := seen(context.Background(), math.MaxInt64); !ok || !at.After(before.Add(200*365*24*time.Hour)) {
		t.Errorf("the longest wait answers %v, %v; want a deadline past two hundred years away", at, ok)
	}

	fr := EnterScope(NewFrame(context.Background()))
	defer ScopeExit(fr, Site{})
	started := make(chan struct{})
	h := TaskScopeSpawnWithTimeout(fr, Site{}, TaskScopeOfBlock(fr), 0, func(task *Frame) error {
		close(started)
		<-task.Context().Done()
		return task.Context().Err()
	})
	<-started
	TaskCancel(h)
	if err := TaskAwait(fr, Site{}, h); err != context.Canceled {
		t.Errorf("a canceled task's context ended with %v, want context.Canceled", err)
	}
}
