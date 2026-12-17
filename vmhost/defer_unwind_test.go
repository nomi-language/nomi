package vmhost_test

import (
	"context"
	"strings"
	"testing"
	"testing/synctest"

	"github.com/nomi-language/nomi/rt"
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
    std::actors.Actor
    std::actors.Turn.{self, Wait}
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

// waits_forever calls an actor whose value never suits the call.
fn waits_forever()
    io.print("cleanup waits")
    _ = concurrent scope
        silent = Actor.new(scope, Unit)
        Actor.get(silent, fn _ -> Wait as Turn<Int>)
    end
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

// actorCleanupProgram cancels a task whose two deferred calls write to an
// actor, one by a sent change and one by a call that waits for the actor's
// answer, registered in the order first and then second, and prints what
// the actor holds afterward.
func actorCleanupProgram(first, second string) string {
	return `import
    std::actors.Actor
    std::actors.Turn.Ready
    std::duration.Duration
    std::tasks.Task
    std::timer
end

fn sent(log: Actor<List<String>>)
    _ = Actor.send(log, fn seen -> [..seen, "sent in defer"])
end

fn called(log: Actor<List<String>>)
    _ = Actor.update(log, fn seen -> Ready([..seen, "call in defer"]))
end

fn work(log: Actor<List<String>>)
    defer ` + first + `(log)
    defer ` + second + `(log)
    timer.sleep(Duration.seconds(5))
end

fn main()
    concurrent scope
        log = Actor.new(scope, [])
        t = Task.spawn(scope, fn -> work(log))
        timer.sleep(Duration.milliseconds(50))
        Task.cancel(t)
        timer.sleep(Duration.milliseconds(50))
        dbg Actor.get(log, fn seen -> Ready(seen))
        Unit
    end
end
`
}

// A canceled task's deferred calls are shielded from the cancellation: a
// call to an actor, which waits for the actor's answer, is not withdrawn by
// it, in either order with a sent change.
func TestDefer_ACanceledTasksCleanupCallsAnActor(t *testing.T) {
	for _, c := range []struct{ first, second, want string }{
		{"sent", "called", `Ok(["call in defer", "sent in defer"])`},
		{"called", "sent", `Ok(["sent in defer", "call in defer"])`},
	} {
		t.Run(c.second+" first", func(t *testing.T) {
			out, err := runDeferProgram(t, actorCleanupProgram(c.first, c.second))
			if err != nil {
				t.Fatalf("the run failed: %v\noutput:\n%s", err, out)
			}
			if want := "Actor.get(log, fn seen -> Ready(seen)) = " + c.want; !strings.Contains(out, want) {
				t.Errorf("want %q in:\n%s", want, out)
			}
		})
	}
}

// A canceled task's deferred call sleeps and then writes to an actor, and
// both finish: the sleep does not wake for the cancellation.
func TestDefer_ACanceledTasksCleanupSleepsAndThenWrites(t *testing.T) {
	out, err := runDeferProgram(t, `import
    std::actors.Actor
    std::actors.Turn.Ready
    std::duration.Duration
    std::tasks.Task
    std::timer
end

fn later(log: Actor<List<String>>)
    timer.sleep(Duration.seconds(1))
    _ = Actor.update(log, fn seen -> Ready([..seen, "after the sleep"]))
end

fn work(log: Actor<List<String>>)
    defer later(log)
    timer.sleep(Duration.hours(1))
end

fn main()
    concurrent scope
        log = Actor.new(scope, [])
        t = Task.spawn(scope, fn -> work(log))
        timer.sleep(Duration.milliseconds(50))
        Task.cancel(t)
        timer.sleep(Duration.seconds(2))
        dbg Actor.get(log, fn seen -> Ready(seen))
        Unit
    end
end
`)
	if err != nil {
		t.Fatalf("the run failed: %v\noutput:\n%s", err, out)
	}
	if want := `Actor.get(log, fn seen -> Ready(seen)) = Ok(["after the sleep"])`; !strings.Contains(out, want) {
		t.Errorf("want %q in:\n%s", want, out)
	}
}

// A supervised task stopped at its supervisor's drain runs its cleanup
// shielded from that stop: a cleanup's short sleep finishes within the
// drain's unwind budget, and one that waits for good is ended when the
// drain ends, so the drain returns and the task's goroutine exits (the
// bubble would fail on one left blocked).
func TestDefer_ASupervisedTasksCleanupWaitsUntilTheDrainEnds(t *testing.T) {
	out, err := runDeferProgram(t, `import
    std::actors.Actor
    std::actors.Turn.{self, Wait}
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

// waits_forever calls an actor whose value never suits the call.
fn waits_forever()
    _ = concurrent scope
        silent = Actor.new(scope, Unit)
        Actor.get(silent, fn _ -> Wait as Turn<Int>)
    end
    io.print("SHOULD NOT PRINT")
end

fn sleeps_briefly()
    timer.sleep(Duration.milliseconds(500))
    io.print("slept in cleanup")
end

fn work()
    defer waits_forever()
    defer sleeps_briefly()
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
	for _, want := range []string{"main returned", "slept in cleanup"} {
		if !strings.Contains(out, want) {
			t.Errorf("the output lacks %q:\n%s", want, out)
		}
	}
	if strings.Contains(out, "SHOULD NOT PRINT") {
		t.Errorf("the cleanup's wait that nothing ends answered:\n%s", out)
	}
}

// A canceled task's cleanup that waits for an answer nothing will send,
// with its block waiting for the task, is a deadlock, reported as any is.
// The host's context, the cleanup's final stop, ends it after the run, so
// the bubble's goroutines all exit.
func TestDefer_ACleanupWaitNothingCanEndIsADeadlock(t *testing.T) {
	p, err := vmhost.LoadSource("main", `import
    std::actors.Actor
    std::actors.Turn.{self, Wait}
    std::duration.Duration
    std::tasks.Task
    std::timer
end

fn waits(never: Actor<Unit>)
    _ = Actor.get(never, fn _ -> Wait as Turn<Int>)
end

fn work(never: Actor<Unit>)
    defer waits(never)
    timer.sleep(Duration.hours(1))
end

// The actor's block outlives the task's, so the actor is still taking
// messages when the cleanup calls it.
fn main()
    concurrent outer
        never = Actor.new(outer, Unit)

        concurrent scope
            t = Task.spawn(scope, fn -> work(never))
            timer.sleep(Duration.seconds(1))
            Task.cancel(t)
            Unit
        end
    end
end
`)
	if err != nil {
		t.Fatalf("load: %v", err)
	}
	var out lockedBuffer
	var runErr error
	synctest.Test(t, func(t *testing.T) {
		ctx, cancel := context.WithCancel(context.Background())
		defer cancel()
		runErr = p.Run(ctx, &out, nil, false)
	})
	if runErr == nil {
		t.Fatalf("the run ended with no error:\n%s", out.String())
	}
	for _, want := range []string{rt.DeadlockText, "waits for an actor to answer a call"} {
		if !strings.Contains(runErr.Error(), want) {
			t.Errorf("the run answered %q, want it to hold %q", runErr, want)
		}
	}
}

// A call's change stopped because its caller withdrew the call
// (Task.with_timeout gave up) runs its deferred calls shielded from that stop: a
// cleanup that sleeps and then writes to an actor finishes.
func TestDefer_AWithdrawnCallsChangeCleanupFinishes(t *testing.T) {
	out, err := runDeferProgram(t, `import
    std::actors.Actor
    std::actors.Turn.Ready
    std::duration.Duration
    std::tasks.Task
    std::timer
end

fn note(log: Actor<List<String>>)
    timer.sleep(Duration.seconds(1))
    _ = Actor.update(log, fn seen -> Ready([..seen, "change cleanup"]))
end

fn slow_change(log: Actor<List<String>>, n: Int) -> Int
    defer note(log)
    timer.sleep(Duration.hours(1))
    n
end

fn main()
    concurrent scope
        log = Actor.new(scope, [])
        slow = Actor.new(scope, 0)
        dbg Task.with_timeout(Duration.seconds(1), fn -> Actor.update(slow, fn n -> Ready(slow_change(log, n))))
        timer.sleep(Duration.seconds(5))
        dbg Actor.get(log, fn seen -> Ready(seen))
        Unit
    end
end
`)
	if err != nil {
		t.Fatalf("the run failed: %v\noutput:\n%s", err, out)
	}
	for _, want := range []string{
		"= Err(TimedOut)",
		`Actor.get(log, fn seen -> Ready(seen)) = Ok(["change cleanup"])`,
	} {
		if !strings.Contains(out, want) {
			t.Errorf("want %q in:\n%s", want, out)
		}
	}
}
