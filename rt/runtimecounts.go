package rt

import "sync/atomic"

// taskCounts counts the process's Nomi tasks, for std/system's `runtime`:
// started is every task ever started on a scope, and live those not yet settled. Both task paths (blockScope.start and
// programScope.start) count through taskBegan and taskEnded, so an atomic add
// is all a spawn pays.
var taskCounts struct {
	started, live atomic.Int64
}

// taskBegan counts a task its spawn has started; its goroutine defers
// taskEnded.
func taskBegan() {
	taskCounts.started.Add(1)
	taskCounts.live.Add(1)
}

func taskEnded() { taskCounts.live.Add(-1) }

// RuntimeCounts is the process's live tasks and tasks ever started, read
// without stopping anything.
func RuntimeCounts() (live, started int64) {
	return taskCounts.live.Load(), taskCounts.started.Load()
}
