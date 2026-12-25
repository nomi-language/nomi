package vmhost_test

// Safe points: a canceled task, or one a time limit cancels, stops while it
// computes, not only when it waits. Every call, backward branch and element
// an iteration driven in Go passes along reads the frame's stop flag
// (rt.SafePoint), and stopping there unwinds as a wait does: deferred calls
// run and the task settles Canceled.
//
// Each busy body runs a bound it can reach (tens of millions of steps), so a
// regression fails by its outcome (`Completed(...)`, the `finished` line)
// rather than by hanging the test binary. Nothing here times the run.

import (
	"context"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// safePointTask is a program whose task, a stream's producer, signals
// that it is running by emitting, then computes body, with a deferred call
// that runs a function of its own. Main stops the stream once its task is
// running, which cancels the task, and prints "stopped" once the block has
// waited for the task to unwind.
func safePointTask(decls, body string) string {
	return `import
    std::io
    std::streams.{Emitter, Stream}
end

fn note(text: String)
    io.print(text)
end

` + decls + `

fn main()
    concurrent scope
        started = Stream.new(scope, fn emit ->
            defer note("cleanup ran")
            Emitter.emit(emit, 1)
            n = ` + body + `
            io.print("finished ${n}")
        end)
        _ = Stream.next(started)
        Stream.stop(started)
    end
    io.print("stopped")
end
`
}

// runSafePoint loads and runs src and answers its output and run error.
func runSafePoint(t *testing.T, src string) (string, error) {
	t.Helper()
	var diag lockedBuffer
	p, err := vmhost.LoadSource("main.nomi", src, vmhost.WithErrorOutput(&diag))
	if err != nil {
		t.Fatalf("load: %v\n%s", err, diag.String())
	}
	var out lockedBuffer
	err = p.Run(context.Background(), &out, nil, false)
	return out.String(), err
}

func assertCanceledMidWork(t *testing.T, src string) {
	t.Helper()
	out, err := runSafePoint(t, src)
	if err != nil {
		t.Fatalf("run: %v\noutput: %q", err, out)
	}
	if strings.Contains(out, "finished") || !strings.Contains(out, "stopped") {
		t.Fatalf("the canceled task ran its work to the end instead of stopping at a safe point; output: %q", out)
	}
	if !strings.Contains(out, "cleanup ran\nstopped") {
		t.Fatalf("the task stopped without running its deferred call; output: %q", out)
	}
}

func TestSafePoint_ACanceledLoopStops(t *testing.T) {
	assertCanceledMidWork(t, safePointTask(`fn spin(limit: Int) -> Int
    Iter.loop(
        0,
        fn i ->
            if i >= limit then
                break i
            end
            i + 1
        end,
    )
end`, "spin(30_000_000)"))
}

func TestSafePoint_ACanceledRecursionStops(t *testing.T) {
	// A tail call into itself and a plain call per step: the transfer and the
	// call are both safe points.
	assertCanceledMidWork(t, safePointTask(`fn step(acc: Int) -> Int
    acc + 1
end

fn spin(n: Int, acc: Int) -> Int
    if n == 0 then
        return acc
    end
    spin(n - 1, step(acc))
end`, "spin(30_000_000, 0)"))
}

func TestSafePoint_ACanceledReduceOverARangeStops(t *testing.T) {
	assertCanceledMidWork(t, safePointTask("", "Iter.reduce(0..30_000_000, 0, fn acc, x -> acc + Int.remainder(x, 7))"))
}

func TestSafePoint_ACanceledIterationDrivenInGoStops(t *testing.T) {
	// No Nomi callback per element: only the element safe point the
	// machine wraps around the source can stop it.
	assertCanceledMidWork(t, safePointTask("", "Iter.from(0) |> Iter.take(30_000_000) |> Iter.last() |> Option.with_default(0)"))
}

// A time limit over a loop that never waits: Task.with_timeout cancels the
// body, which stops at a safe point, runs its deferred call and leaves
// with_timeout to answer Err(TimedOut), as a body canceled in a wait does.
func TestSafePoint_ATimeLimitStopsABusyLoop(t *testing.T) {
	out, err := runSafePoint(t, `import
    std::duration.Duration
    std::io
    std::tasks.Task
end

fn note(text: String)
    io.print(text)
end

fn busy() -> Int
    defer note("cleanup ran")
    n = Iter.loop(
        0,
        fn i ->
            if i >= 30_000_000 then
                break i
            end
            i + 1
        end,
    )
    io.print("finished")
    n
end

fn main()
    outcome = Task.with_timeout(Duration.milliseconds(5), fn -> busy())
    dbg outcome
end
`)
	if err != nil {
		t.Fatalf("run: %v\noutput: %q", err, out)
	}
	if strings.Contains(out, "finished") || !strings.Contains(out, "outcome = Err(TimedOut)") {
		t.Fatalf("the body ran its loop to the end past its time limit; output: %q", out)
	}
	if !strings.Contains(out, "cleanup ran") {
		t.Fatalf("the body stopped without running its deferred call; output: %q", out)
	}
}
