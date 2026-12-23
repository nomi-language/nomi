package vmhost_test

import (
	"bytes"
	"context"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/rt"
	"github.com/nomi-language/nomi/vmhost"
)

// A task `_ = Task.spawn(scope, body)` starts on a block's scope is one the
// block waits for when its body returns. A trap or a cancellation leaving
// the block cancels it, and a task its starter canceled is not waited for.

// A helper hands a short task to the caller's scope and returns; the block
// ends only after the task has run to its end.
func TestUnawaitedSpawn_ABlockWaitsForAHelpersTask(t *testing.T) {
	src := `
import std::duration.Duration
import std::io
import std::tasks.{Task, TaskScope}
import std::timer

fn hand_off(scope: TaskScope)
  _ = Task.spawn(scope, fn ->
    timer.sleep(Duration.seconds(30))
    io.print("task finished")
  end)
end

fn main() -> Unit
  n = concurrent scope
    hand_off(scope)
    io.print("body returns")
    1
  end
  io.print("block ended with ${n}")
end
`
	_, elapsed := runInBubble(t, src, "body returns\ntask finished\nblock ended with 1")
	assertVirtualized(t, elapsed, "a block waiting for its unawaited task")
}

// A block that a trap leaves, and one a cancellation from outside stops
// while it waits at its end, cancel the task: it never prints.
func TestUnawaitedSpawn_ATrapOrACancelLeavingTheBlockCancelsTheTask(t *testing.T) {
	src := `
import std::duration.Duration
import std::io
import std::tasks.{Outcome, Task, TaskScope}
import std::timer

fn hand_off(scope: TaskScope, name: String)
  _ = Task.spawn(scope, fn ->
    timer.sleep(Duration.hours(1))
    io.print("${name} finished")
  end)
end

fn trapped() -> Int
  concurrent scope
    hand_off(scope, "trapped")
    must Iter.find([1, 2], fn x -> x > 5)
  end
end

fn waiting() -> Int
  concurrent scope
    hand_off(scope, "waiting")
    1
  end
end

fn ending(o: Outcome<Int>) -> String
  case o
    Outcome.Completed(_) -> "completed"
    Outcome.Canceled     -> "canceled"
    Outcome.Failed(_)    -> "failed"
  end
end

fn main() -> Unit
  (a, b) = concurrent scope
    first = Task.spawn(scope, fn -> trapped())
    second = Task.spawn(scope, fn -> waiting())
    timer.sleep(Duration.seconds(1))
    Task.cancel(second)
    (Task.outcome(first), Task.outcome(second))
  end
  io.print("trapped ${ending(a)}, waiting ${ending(b)}")
end
`
	out, elapsed := runInBubble(t, src, "trapped failed, waiting canceled")
	if strings.Contains(out, "finished") {
		t.Errorf("a task of a block that did not reach its end ran on: %q", out)
	}
	assertVirtualized(t, elapsed, "tasks canceled by a trap and a cancellation")
}

// A task its starter canceled with Task.cancel does not hold the block:
// it stops, and the block ends without its hour-long sleep finishing.
func TestUnawaitedSpawn_ACanceledHandleIsNotWaitedFor(t *testing.T) {
	src := `
import std::duration.Duration
import std::io
import std::tasks.Task
import std::timer

fn main() -> Unit
  concurrent scope
    handle = Task.spawn(scope, fn ->
      timer.sleep(Duration.hours(1))
      io.print("slept")
    end)
    Task.cancel(handle)
  end
  io.print("block ended")
end
`
	out, elapsed := runInBubble(t, src, "block ended")
	if strings.Contains(out, "slept") {
		t.Errorf("the canceled task ran to its end: %q", out)
	}
	assertVirtualized(t, elapsed, "a canceled task on a scope")
}

// A block whose only work left is a task that waits for an answer nothing
// will send is a deadlock: the block's end waits for the task, and the run
// stops with the report rather than hanging. The actor the task calls
// belongs to an outer block, so it is still taking messages.
func TestUnawaitedSpawn_ABlockWaitingOnATaskNothingCanWakeIsADeadlock(t *testing.T) {
	src := `
import std::actors.Actor
import std::actors.Change
import std::actors.Turn.{self, Wait}
import std::tasks.Task

fn main() -> Unit
  concurrent outer
    silent = Actor.new(outer, Unit)
    concurrent scope
      _ = Task.spawn(scope, fn ->
        _ = Actor.wait(silent, fn _ -> Wait as Turn<Change<Int, Unit>>)
      end)
    end
  end
end
`
	p, err := vmhost.LoadSource("main", src)
	if err != nil {
		t.Fatal(err)
	}
	ended := make(chan error, 1)
	go func() {
		var out bytes.Buffer
		ended <- p.Run(context.Background(), &out, nil, false)
	}()
	select {
	case err = <-ended:
	case <-time.After(30 * time.Second):
		t.Fatal("the run still waits: the deadlock was not reported")
	}
	if err == nil {
		t.Fatal("a deadlocked block's run answered no error")
	}
	for _, want := range []string{rt.DeadlockText, "waits for the tasks of its concurrent block to end", "waits for an actor to answer a call"} {
		if !strings.Contains(err.Error(), want) {
			t.Errorf("the run answered %q, want it to hold %q", err, want)
		}
	}
}
