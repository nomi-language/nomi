package vmhost_test

import (
	"context"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// A task's body that is passed its block's scope starts tasks on it,
// directly or through a helper at any depth, and they join that block: the
// block waits for them, and their failure and cancellation are a block
// task's.

// A helper called from a task body spawns, and the task awaits what it spawned.
func TestNestedSpawn_AwaitedByTheTaskThatSpawnedIt(t *testing.T) {
	src := `
import std::tasks.{Scope, Task}
import std::io

fn square(n: Int) -> Int
  n * n
end

fn sum_of_squares(scope: Scope, a: Int, b: Int) -> Int
  x = Task.spawn(scope, fn -> square(a))
  y = Task.spawn(scope, fn -> square(b))
  Task.await(x) + Task.await(y)
end

fn deeper(scope: Scope, n: Int) -> Int
  t = Task.spawn(scope, fn -> sum_of_squares(scope, n, n + 1))
  Task.await(t)
end

fn main() -> Unit
  total = concurrent scope
    a = Task.spawn(scope, fn -> sum_of_squares(scope, 3, 4))
    b = Task.spawn(scope, fn -> deeper(scope, 1))
    Task.await(a) + Task.await(b)
  end
  io.print("total ${total}")
end
`
	runInBubble(t, src, "total 30")
}

// A task a task starts on the block's scope with Owner.spawn, which nobody
// awaits, belongs to the block: the block cancels it on exit and waits for
// it, so nothing outlives the block and the run does not hang on its
// five-minute sleep.
func TestNestedSpawn_UnawaitedIsCanceledAndWaitedForAtBlockExit(t *testing.T) {
	src := `
import std::tasks.{Owner, Scope, Task}
import std::duration.Duration
import std::io
import std::timer

fn background() -> Unit
  timer.sleep(Duration.minutes(5))
  io.print("background finished")
end

fn start(scope: Scope) -> Int
  _ = Owner.spawn(scope, fn -> background())
  1
end

fn main() -> Unit
  n = concurrent scope
    parent = Task.spawn(scope, fn -> start(scope))
    Task.await(parent)
  end
  io.print("after block ${n}")
end
`
	out, elapsed := runInBubble(t, src, "after block 1")
	if strings.Contains(out, "background finished") {
		t.Fatalf("the unawaited nested task ran to the end: %q", out)
	}
	assertVirtualized(t, elapsed, "an unawaited nested task canceled at block exit")
}

// A nested task's failure fails the task that awaits it, which fails the
// block, and the block's other tasks are canceled.
func TestNestedSpawn_FailurePropagatesToTheBlock(t *testing.T) {
	src := `
import std::tasks.{Scope, Task}
import std::duration.Duration
import std::io
import std::timer

fn fast_fail() -> Result<Int, String>
  Err("boom")
end

fn slow() -> Result<Int, String>
  timer.sleep(Duration.minutes(5))
  Ok(0)
end

fn outer(scope: Scope) -> Result<Int, String>
  inner = Task.spawn(scope, fn -> fast_fail())
  Ok(try Task.await(inner))
end

fn main() -> Unit
  outcome: Result<Int, String> = concurrent scope
    parent = Task.spawn(scope, fn -> outer(scope))
    sibling = Task.spawn(scope, fn -> slow())
    first = try Task.await(parent)
    Ok(first + try Task.await(sibling))
  end
  case outcome
    Ok(v) -> io.print("ok:" + Display.to_string(v))
    Err(e) -> io.print("err:" + e)
  end
end
`
	_, elapsed := runInBubble(t, src, "err:boom")
	assertVirtualized(t, elapsed, "a nested failure past a 5m sibling")
}

// A trap in a nested task is the awaiting task's failure, and awaiting that
// task fails the program with the trap's text.
func TestNestedSpawn_TrapFailsTheAwaiter(t *testing.T) {
	src := `
import std::tasks.{Scope, Task}

fn divide(n: Int) -> Int
  100 / must NonZeroInt.option_from(n)
end

fn outer(scope: Scope) -> Int
  inner = Task.spawn(scope, fn -> divide(0))
  Task.await(inner)
end

fn main() -> Unit
  _n = concurrent scope
    parent = Task.spawn(scope, fn -> outer(scope))
    Task.await(parent)
  end
end
`
	p, err := vmhost.LoadSource("main", src)
	if err != nil {
		t.Fatalf("load: %v", err)
	}
	var out lockedBuffer
	err = p.Run(context.Background(), &out, nil, false)
	if err == nil || !strings.Contains(err.Error(), "found nothing") {
		t.Fatalf("run = %v, want the nested task's division by zero", err)
	}
}

// Canceling a task that is waiting on a task it spawned cancels it alone:
// its outcome is Canceled, and the task it spawned, which belongs to the
// block, is canceled and waited for when the block exits.
func TestNestedSpawn_CancelingTheParent(t *testing.T) {
	src := `
import std::tasks.{Scope, Task}
import std::duration.Duration
import std::io
import std::timer

fn slow() -> Int
  timer.sleep(Duration.minutes(5))
  io.print("slow finished")
  0
end

fn outer(scope: Scope) -> Int
  inner = Task.spawn(scope, fn -> slow())
  Task.await(inner)
end

fn main() -> Unit
  canceled = concurrent scope
    parent = Task.spawn(scope, fn -> outer(scope))
    timer.sleep(Duration.seconds(1))
    Task.cancel(parent)
    case Task.outcome(parent)
      .Canceled -> True
      _ -> False
    end
  end
  io.print("canceled ${canceled}")
end
`
	out, elapsed := runInBubble(t, src, "canceled True")
	if strings.Contains(out, "slow finished") {
		t.Fatalf("the nested task outlived its block: %q", out)
	}
	assertVirtualized(t, elapsed, "canceling a parent waiting on a nested task")
}
