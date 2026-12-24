package vmhost_test

// Synctest compatibility of the VM and rt's concurrency.
//
// The concurrency design claims the runtime is compatible with
// `testing/synctest`: standard `context.WithCancel`, plain channels,
// goroutines spawned with `go` from the caller's goroutine, no worker pool, no
// global scheduler thread, no custom timer wheel. These tests are what turns
// that claim into a checked property.
//
// What makes them regression tests rather than demonstrations is the
// wall-clock bound. Each runs work that takes minutes of virtual time and
// asserts it finishes in a couple of seconds of real time. If a worker pool, a
// scheduler goroutine or a timer wheel is introduced, sleeps stop being
// virtualized and the wall clock balloons to the virtual duration, so the
// bound fails or the test times out. If a task blocks on something outside the
// bubble, synctest itself reports the deadlock. The margins are two orders of
// magnitude on either side of the bound.
//
// Loading (front end, IR, the process-wide stdlib lowering) happens outside
// the bubble; only the run is inside it and timed.

import (
	"bytes"
	"context"
	"strings"
	"sync"
	"testing"
	"testing/synctest"
	"time"

	"github.com/nomi-language/nomi/vmhost"
)

// syncTestBound is the real-time ceiling every test here asserts: far above
// what a virtualized run costs (tens of milliseconds) and far below the
// virtual durations involved (minutes).
const syncTestBound = 3 * time.Second

// lockedBuffer is an output writer safe for the tasks a program spawns.
type lockedBuffer struct {
	mu  sync.Mutex
	buf bytes.Buffer
}

func (b *lockedBuffer) Write(p []byte) (int, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.buf.Write(p)
}

func (b *lockedBuffer) String() string {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.buf.String()
}

// runInBubble loads src, runs it inside a synctest bubble, checks every want
// appears in its output, and returns the output and the real time the run took.
func runInBubble(t *testing.T, src string, wants ...string) (string, time.Duration) {
	t.Helper()
	var diag lockedBuffer
	p, err := vmhost.LoadSource("main", src, vmhost.WithErrorOutput(&diag))
	if err != nil {
		t.Fatalf("load: %v", err)
	}
	var out lockedBuffer
	start := time.Now()
	synctest.Test(t, func(t *testing.T) {
		if err := p.Run(context.Background(), &out, nil, false); err != nil {
			t.Fatalf("run: %v\noutput: %q", err, out.String())
		}
	})
	elapsed := time.Since(start)
	got := out.String()
	for _, want := range wants {
		if !strings.Contains(got, want) {
			t.Fatalf("expected %q in output, got %q", want, got)
		}
	}
	return got, elapsed
}

func assertVirtualized(t *testing.T, elapsed time.Duration, what string) {
	t.Helper()
	t.Logf("%s: %v of real time", what, elapsed)
	if elapsed > syncTestBound {
		t.Errorf("%s took %v of real time (bound %v) — time is no longer being "+
			"virtualized, which means something in the runtime stopped being "+
			"synctest-compatible: a worker pool, a global scheduler goroutine, "+
			"or a custom timer wheel are the usual causes",
			what, elapsed, syncTestBound)
	}
}

// Three ten-second sleeps in parallel inside a `concurrent` block.
func TestSynctestConcurrentBlockVirtualizesSleeps(t *testing.T) {
	src := `
import std::tasks.Task
import std::duration.Duration
import std::io
import std::timer

fn main() -> Unit
  concurrent scope
    a = Task.spawn(scope, fn -> timer.sleep(Duration.seconds(10)))
    b = Task.spawn(scope, fn -> timer.sleep(Duration.seconds(10)))
    c = Task.spawn(scope, fn -> timer.sleep(Duration.seconds(10)))
    Task.await(a)
    Task.await(b)
    Task.await(c)
  end
  io.print("slept")
end
`
	_, elapsed := runInBubble(t, src, "slept")
	assertVirtualized(t, elapsed, "3 parallel 10s sleeps")
}

// Five minutes of sleeps that must happen one after another, which no amount
// of parallelism could collapse.
func TestSynctestSequentialSleepsAdvanceVirtualTime(t *testing.T) {
	src := `
import std::duration.Duration
import std::io
import std::timer

fn main() -> Unit
  timer.sleep(Duration.minutes(1))
  timer.sleep(Duration.minutes(2))
  timer.sleep(Duration.minutes(2))
  io.print("five minutes later")
end
`
	_, elapsed := runInBubble(t, src, "five minutes later")
	assertVirtualized(t, elapsed, "5 minutes of sequential sleeps")
}

// A goroutine blocked on a stream's take has to count as durably blocked
// for the clock to advance: the producer sleeps before emitting, so the
// reader is parked on a take while virtual time moves.
func TestSynctestStreamsWorkInABubble(t *testing.T) {
	src := `
import std::streams.{Emitter, Stream}
import std::duration.Duration
import std::io
import std::timer

fn produce(emit: Emitter<Int>) -> Unit
  timer.sleep(Duration.seconds(30))
  Emitter.emit(emit, 10)
  Emitter.emit(emit, 20)
end

fn main() -> Unit
  total = concurrent scope
    values = Stream.new(scope, buffer: 1, produce)
    Iter.sum(values)
  end
  io.print(Display.to_string(total))
end
`
	_, elapsed := runInBubble(t, src, "30")
	assertVirtualized(t, elapsed, "stream round-trip behind a 30s sleep")
}

// A failing sibling cancels the others through the same ctx-aware sleeps.
func TestSynctestCancellationCascadeIsInstant(t *testing.T) {
	src := `
import std::tasks.Task
import std::duration.Duration
import std::io
import std::timer

fn slow_task() -> Result<Int, String>
  timer.sleep(Duration.minutes(5))
  Ok(0)
end

fn fast_fail() -> Result<Int, String>
  Err("boom")
end

fn all() -> Result<Int, String>
  concurrent scope
    fast = Task.spawn(scope, fn -> fast_fail())
    slow1 = Task.spawn(scope, fn -> slow_task())
    slow2 = Task.spawn(scope, fn -> slow_task())
    first = try Task.await(fast)
    rest = try Task.await(slow1) + try Task.await(slow2)
    Ok(first + rest)
  end
end

fn main() -> Unit
  case all()
    Ok(v) -> io.print("ok:" + Display.to_string(v))
    Err(e) -> io.print("err:" + e)
  end
end
`
	_, elapsed := runInBubble(t, src, "err:boom")
	assertVirtualized(t, elapsed, "cancellation cascade past 5m sleeps")
}

// scopeProgram is a program that keeps the program's scope in a field named
// notify.
func scopeProgram(rest string) string {
	return `
import
  std::duration.Duration
  std::io
  std::tasks.Task
  std::timer
end

struct Config
  notify: ConcurrentScope
end

fn boot(startup: Startup) -> Result<Config, String>
  Ok(Config{notify: Startup.scope(startup)})
end
` + rest
}

// A task that takes four of the five virtual seconds the drain waits. The
// drain waits for it, and the whole thing is free.
func TestSynctestGroupDrainVirtualizesItsBudget(t *testing.T) {
	src := scopeProgram(`
fn note() -> Unit
  timer.sleep(Duration.seconds(4))
  io.print("note sent")
end

fn main() -> Unit
  _ = Task.spawn(Config.notify, fn -> note())
  io.print("main returned")
end
`)
	_, elapsed := runInBubble(t, src, "note sent")
	assertVirtualized(t, elapsed, "4s of background work under the 5s wait")
}

// The drain waits five virtual seconds and the task sleeps an hour, so the
// drain cancels it. The canceled goroutine must not stall the bubble, and the
// wait must cost no real time.
func TestSynctestDrainExpiryAbandonsWithoutStallingTheBubble(t *testing.T) {
	src := scopeProgram(`
fn forever() -> Unit
  timer.sleep(Duration.hours(1))
  io.print("SHOULD NOT PRINT")
end

fn main() -> Unit
  _ = Task.spawn(Config.notify, fn -> forever())
  io.print("main returned")
end
`)
	out, elapsed := runInBubble(t, src, "main returned")
	if strings.Contains(out, "SHOULD NOT PRINT") {
		t.Fatalf("work past its budget was waited for: %q", out)
	}
	assertVirtualized(t, elapsed, "the 5s drain wait expiring on a 1h task")
}

// `ConcurrentScope.flush` is the call that makes background work testable, so it is
// the one most likely to run inside a bubble.
func TestSynctestGroupWaitIsInstant(t *testing.T) {
	src := scopeProgram(`
fn note(n: Int) -> Unit
  timer.sleep(Duration.minutes(1))
  io.print("note " + Display.to_string(n))
end

fn main() -> Unit
  _ = Task.spawn(Config.notify, fn -> note(1))
  _ = Task.spawn(Config.notify, fn -> note(2))
  ConcurrentScope.flush(Config.notify)
  io.print("flushed")
end
`)
	out, elapsed := runInBubble(t, src, "flushed")
	flushed := strings.Index(out, "flushed")
	for _, want := range []string{"note 1", "note 2"} {
		at := strings.Index(out, want)
		if at < 0 || at > flushed {
			t.Errorf("wait returned before %q: %q", want, out)
		}
	}
	assertVirtualized(t, elapsed, "waiting out two 1m tasks")
}
