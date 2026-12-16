package irbuild

import (
	"strings"
	"testing"
)

// Grouped cases take the routes a named function's body takes: comparisons
// beyond scalars, prelude constructors, std and task calls inside an
// assertion subject, annotated bindings, `Iter.any_match?`/`Iter.all_match?`, concurrent
// blocks and `Instant.now`. Each fixture runs on the VM through
// irTestGroupVM against its golden record.

const irGroupGapsOptionSource = `import std::duration.Duration

pub struct App
    context: Context
end

pub fn boot() -> Result<App, String>
    Ok(App{context: Context.root()})
end

fn main() end

group "option equality"
    boot boot()

    test "a parsed value equals Some"
        assert String.to_int("1") == Some(1)
    end

    test "a failing parse shows the call's row and both operands"
        assert String.to_int("2") == Some(1)
    end

    test "a piped parse records no call row"
        assert "3" |> String.to_int() == Some(1)
    end

    test "a piped qualified call records no call row"
        s = "abc"
        assert s |> String.length() == 4
    end

    test "std equality shows its operands"
        d = Duration.seconds(2)
        assert d == Duration.seconds(1)
    end

    test "text that is no number answers None"
        none: Option<Int> = None
        assert String.to_int("x") == none
    end
end
`

// deadline_floor_test.nomi's grouped case, plus failing variants whose reports
// carry the rows a std call, a pipe and a std equality record.
func TestIRGroupGaps_CallAndOptionEqualityInASubject(t *testing.T) {
	run := irTestGroupVM(t, irGroupGapsOptionSource, 6)
	for _, want := range []string{"Some(2)", "Duration.seconds(1)", "2 passed"} {
		if !strings.Contains(run.vm.stdout, want) {
			t.Errorf("the report lacks %q:\n%s", want, run.vm.stdout)
		}
	}
}

const irGroupGapsTaskSource = `import
    std::actors.Actor
    std::actors.Turn.Ready
    std::duration.Duration
    std::supervisors.Supervisor
    std::tasks.{Outcome, Owner, Task}
    std::testing.Clock
    std::timer
end

pub struct App
    context: Context
    work:    Supervisor
    alerts:  Actor<List<String>>
end

fn report(message: String) -> Unit
    case Actor.update(App.alerts, fn seen -> Ready(seen + [message]))
        Ok(_)  -> Unit
        Err(_) -> Unit
    end
end

fn slow() -> Unit
    timer.sleep(Duration.seconds(30))
    report("SHOULD NOT ARRIVE")
end

// The oldest alert not yet taken.
fn take() -> Option<String>
    App.alerts
    |> Actor.get_and_update(fn seen ->
        case seen
            [first, ..rest] -> Ready((Some(first), rest))
            []              -> Ready((None, []))
        end
    end)
    |> Result.with_default(None)
end

fn drain() -> List<String>
    Iter.loop([], fn seen ->
        case take()
            Some(message) -> [message, ..seen]
            None          -> break seen
        end
    end)
end

pub fn boot() -> Result<App, String>
    Ok(App{
        context: Context.root(),
        work:    Supervisor.new(max_running: 2),
        alerts:  Actor.new(Supervisor.new(max_running: 1), []),
    })
end

fn main() end

group "tasks"
    clock Clock.Virtual

    boot boot()

    test "a canceled task reports Canceled"
        doomed = Owner.spawn(App.work, fn -> slow())
        Task.cancel(doomed)
        canceled: Outcome<Unit> = .Canceled
        assert Task.outcome(doomed) == canceled
    end

    test "a failing outcome comparison shows its rows"
        done = Owner.spawn(App.work, fn -> report("quick"))
        _ = Supervisor.flush(App.work)
        canceled: Outcome<Unit> = .Canceled
        assert Task.outcome(done) == canceled
    end

    test "any and all over a drained list"
        _ = Owner.spawn(App.work, fn -> report("audited 7"))
        _ = Supervisor.flush(App.work)
        seen = drain()
        assert Iter.any_match?(seen, fn m -> m == "audited 7")
        assert Iter.all_match?(seen, fn m -> String.contains?(m, "audited"))
        refute Iter.any_match?(seen, fn m -> m == "missing")
    end

    test "a failing any shows its operand"
        _ = Owner.spawn(App.work, fn -> report("x"))
        _ = Supervisor.flush(App.work)
        assert drain() |> Iter.all_match?(fn m -> m == "y")
    end
end
`

// supervisors_test.nomi's shapes: an annotated binding, Outcome equality over
// `Task.outcome` in a subject, `Iter.any_match?`/`Iter.all_match?`, and the empty-seeded
// branching loop in `drain`.
func TestIRGroupGaps_OutcomeAnyAllAndAnEmptySeededLoop(t *testing.T) {
	run := irTestGroupVM(t, irGroupGapsTaskSource, 4)
	drain := false
	for _, f := range run.module.Funcs() {
		drain = drain || f.Name() == "drain"
	}
	if !drain {
		t.Error("drain's empty-seeded loop was not retained")
	}
	for _, want := range []string{"Completed(Unit)", "Canceled", "2 passed"} {
		if !strings.Contains(run.vm.stdout, want) {
			t.Errorf("the report lacks %q:\n%s", want, run.vm.stdout)
		}
	}
}

const irGroupGapsClockSource = `import
  std::instant.Instant
  std::duration.Duration
  std::tasks.Task
  std::testing.Clock
  std::timer
end

fn long_sleep() -> Unit
  timer.sleep(Duration.seconds(5))
end

fn short_fail() -> Result<Int, String>
  Err("boom")
end

group "virtual clock"
  clock Clock.Virtual

  test "a short-circuit cancels its siblings"
    before = Instant.now()

    outcome = concurrent scope
      short = Task.spawn(scope, fn -> short_fail())
      long = Task.spawn(scope, fn -> long_sleep())
      first = try Task.await(short)
      Task.await(long)
      Ok(first)
    end

    elapsed = Instant.to_seconds(Instant.now()) - Instant.to_seconds(before)
    failed: Result<Int, String> = Err("boom")

    assert outcome == failed
    assert elapsed == 0
  end

  test "time passes in the bubble"
    before = Instant.now()
    timer.sleep(Duration.seconds(7))
    assert Instant.to_seconds(Instant.now()) - Instant.to_seconds(before) == 7
  end
end
`

// concurrent_runtime_test.nomi's virtual-clock group, less its pattern
// assertion: Instant.now reads the bubble's clock and a concurrent block runs
// in the case.
func TestIRGroupGaps_InstantNowAndConcurrentBlocks(t *testing.T) {
	run := irTestGroupVM(t, irGroupGapsClockSource, 2)
	if run.vm.exit != 0 {
		t.Errorf("want both cases to pass:\n%s", run.vm.stdout)
	}
}

const irGroupGapsLoopProgram = `import std::io

fn collect(n: Int) -> List<Int>
  Iter.loop([], fn seen ->
    case Iter.count(seen) >= n
      True -> break seen
      False -> [Iter.count(seen), ..seen]
    end
  end
  )
end

fn has_big?(xs: List<Int>) -> Bool
  Iter.any_match?(xs, fn n -> n > 2)
end

fn all_small?(xs: List<Int>) -> Bool
  Iter.all_match?(xs, fn n -> n < 3)
end

fn main()
  io.inspect(collect(3))
  io.print(has_big?(collect(3)))
  io.print(all_small?([1, 2]))
  io.print(all_small?([1, 5]))
end
`

// An empty seed takes the checker's parameter type in a named function, and
// `Iter.any_match?`/`Iter.all_match?` read back as native writes them.
func TestIRGroupGaps_EmptySeededLoopAndAnyAllAgree(t *testing.T) {
	verifyLambdaProgram(t, irGroupGapsLoopProgram, "[2, 1, 0]\nFalse\nTrue\nFalse\n")
}
