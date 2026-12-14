package vmhost_test

import (
	"context"
	"strings"
	"testing"
	"testing/synctest"

	"github.com/nomi-language/nomi/vmhost"
)

// runDeferProgram loads src and runs it inside a synctest bubble, so its
// sleeps take no real time and a goroutine it leaves blocked fails the
// test, and answers its output and the run's error.
func runDeferProgram(t *testing.T, src string) (string, error) {
	t.Helper()
	var diag lockedBuffer
	p, err := vmhost.LoadSource("main", src, vmhost.WithErrorOutput(&diag))
	if err != nil {
		t.Fatalf("load: %v\n%s", err, diag.String())
	}
	var out lockedBuffer
	var runErr error
	synctest.Test(t, func(t *testing.T) {
		runErr = p.Run(context.Background(), &out, nil, false)
	})
	return out.String(), runErr
}

// A deferred call that traps while its canceled task unwinds leaves the
// deferred calls registered before it running, and the task still ends
// as the cancellation it was unwinding by, not as the cleanup's trap.
func TestDefer_ATrapInACanceledTasksCleanupLeavesEarlierOnesRunning(t *testing.T) {
	out, err := runDeferProgram(t, `import
    std::duration.Duration
    std::io
    std::tasks.Task
    std::timer
end

fn earlier()
    io.print("earlier ran")
end

fn trap(n: Int)
    dbg 10 / must NonZeroInt.option_from(n)
end

fn work()
    defer earlier()
    defer trap(0)
    timer.sleep(Duration.hours(1))
end

fn main()
    concurrent scope
        t = Task.spawn(scope, fn -> work())
        timer.sleep(Duration.seconds(1))
        Task.cancel(t)
        dbg Task.outcome(t)
        Unit
    end
end
`)
	if err != nil {
		t.Fatalf("the run failed: %v\noutput:\n%s", err, out)
	}
	if !strings.Contains(out, "earlier ran") {
		t.Errorf("the deferred call registered before the trapping one did not run:\n%s", out)
	}
	if want := "Task.outcome(t) = Canceled"; !strings.Contains(out, want) {
		t.Errorf("the task's outcome is not its cancellation; want %q in:\n%s", want, out)
	}
}

// A deferred call whose wait a bound cuts short unwinds by that
// cancellation, and the deferred calls registered before it still run. The
// bound is a supervisor's drain: once its shutdown_timeout has run out it
// stops the task, and the cleanup's wait, which nothing in the program
// ends, ends by the drain too.
func TestDefer_ACleanupCutShortByABoundLeavesEarlierOnesRunning(t *testing.T) {
	out, err := runDeferProgram(t, `import
    std::channels.{Channel, Receiver}
    std::duration.Duration
    std::io
    std::supervisors.Supervisor
    std::tasks.Owner
    std::timer
end

struct Config
    context: Context
    workers: Supervisor
end

fn boot() -> Result<Config, String>
    workers = Supervisor.new(shutdown_timeout: Duration.minutes(2), max_running: 4)
    Ok(Config{context: Context.root(), workers:})
end

fn earlier()
    io.print("earlier ran")
end

fn waits_forever()
    io.print("cleanup waits")
    never = Channel.unbuffered<Unit>()
    _ = Receiver.receive(never.receiver)
    io.print("SHOULD NOT PRINT")
end

fn work()
    defer earlier()
    defer waits_forever()
    timer.sleep(Duration.hours(1))
end

fn main()
    _ = Owner.spawn(Config.workers, fn -> work())
    io.print("main returned")
end
`)
	if err != nil {
		t.Fatalf("the run failed: %v\noutput:\n%s", err, out)
	}
	for _, want := range []string{"main returned", "cleanup waits", "earlier ran"} {
		if !strings.Contains(out, want) {
			t.Errorf("the output lacks %q:\n%s", want, out)
		}
	}
	if strings.Contains(out, "SHOULD NOT PRINT") {
		t.Errorf("the cleanup's wait that nothing ends answered:\n%s", out)
	}
}
