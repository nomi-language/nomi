package irbuild

import (
	"strings"
	"testing"
)

// The program's scope in retained bodies: the Tour program that spawns on
// the scope boot received and flushes it before reading the audit actor, and
// focused programs for a scope a function boot calls hands on, a bounded
// flush, a background task's await, calendar's defaulted Time.new, the
// prelude `with_default` pair and a field read through an app field
// (`App.settings.label`).
func TestIRTaskScope_CompletePrograms(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"concurrency.md:L452", `import
  std::actors.Actor
  std::tasks.Task
  std::duration.Duration
  std::timer
end

struct Config
  audit: ConcurrentScope
  // The sum of what the audit tasks wrote, so ` + "`main`" + ` can look.
  written: Actor<Int>
end

fn boot(startup: Startup) -> Result<Config, String>
  Ok(Config{
    audit: Startup.scope(startup),
    written: Actor.new(Startup.scope(startup), 0),
  })
end

fn record_audit(id: Int) -> Unit
  // Stands in for the slow part — a write, an API call.
  timer.sleep(Duration.milliseconds(50))
  case Actor.update(Config.written, fn total -> total + id)
    Ok(_) -> Unit
    Err(_) -> Unit
  end
end

fn handle_order(id: Int) -> String
  _ = Task.spawn(Config.audit, fn -> record_audit(id))
  "order ${Display.to_string(id)} accepted"
end

// Both ids are in the actor's sum by the time this runs, in whichever
// order the two tasks got there, so it reads the sum rather than each
// id and claiming an order.
fn audited_total() -> Int
  read = fn total: Int -> total
  sum = Actor.get(Config.written, read)
  Result.with_default(sum, 0)
end

fn main()
  dbg handle_order(1)
  dbg handle_order(2)

  // Only here, at the end, do we wait for the audit trail.
  ConcurrentScope.flush(Config.audit)
  dbg audited_total()
end
`, "dbg line 45: handle_order(1) = \"order 1 accepted\"\ndbg line 46: handle_order(2) = \"order 2 accepted\"\ndbg line 50: audited_total() = 3\n"},
		{"a scope a function boot calls hands on, a bounded flush and an await", `import
  std::duration.Duration
  std::tasks.Task
  std::timer
end

struct App
  work: ConcurrentScope
  label: String
end

fn labeled(scope: ConcurrentScope, label: String) -> App
  App{work: scope, label:}
end

fn boot(startup: Startup) -> Result<App, String>
  Ok(labeled(Startup.scope(startup), "app"))
end

fn nap() -> Unit
  timer.sleep(Duration.milliseconds(5))
end

fn main()
  t = Task.spawn(App.work, fn -> nap())
  Task.await(t)
  dbg "awaited"
  _ = Task.spawn(App.work, fn -> nap())
  flushed = Task.with_timeout(Duration.seconds(5), fn -> ConcurrentScope.flush(App.work))
  dbg flushed
  dbg App.label
  Unit
end
`, "dbg line 27: \"awaited\" = \"awaited\"\ndbg line 30: flushed = Ok(Unit)\ndbg line 31: App.label = \"app\"\n"},
		{"short calls to calendar's defaulted Time.new", `import std::calendar.{Error, Time}

fn noon() -> Result<Time, Error>
  Time.new(12, 0)
end

fn main()
  dbg noon()
  dbg Time.new(9, 30, 15)
  Unit
end
`, "dbg line 8: noon() = Ok(12:00:00)\ndbg line 9: Time.new(9, 30, 15) = Ok(09:30:15)\n"},
		{"the prelude with_default pair", `fn half(n: Int) -> Option<Int>
  if Int.remainder(n, 2) == 0 then Some(n / 2) else None
end

fn parse(n: Int) -> Result<Int, String>
  if n > 0 then Ok(n) else Err("negative")
end

fn main()
  dbg Option.with_default(half(8), 0)
  dbg Option.with_default(half(7), -1)
  dbg Result.with_default(parse(5), 0)
  dbg Result.with_default(parse(-5), 0)
  Unit
end
`, "dbg line 10: Option.with_default(half(8), 0) = 4\ndbg line 11: Option.with_default(half(7), -1) = -1\ndbg line 12: Result.with_default(parse(5), 0) = 5\ndbg line 13: Result.with_default(parse(-5), 0) = 0\n"},
		{"a field read through an app field", `struct Settings
  label: String
  n: Int
end

struct App
  settings: Settings
end

fn boot(_startup: Startup) -> Result<App, String>
  Ok(App{settings: Settings{label: "x", n: 2}})
end

fn main()
  dbg App.settings.label
  dbg App.settings.n + 1
  Unit
end
`, "dbg line 15: App.settings.label = \"x\"\ndbg line 16: App.settings.n + 1 = 3\n"},
		{"a task per element on the program's scope", strings.Replace(irScopeBatchHeader, "TASKS", "  std::tasks.Task\n", 1) + `
fn main()
  Iter.each([1, 2, 3], fn id ->
    _ = Task.spawn(App.audit, fn -> record(id))
  end)
  ConcurrentScope.flush(App.audit)
  dbg total(3)
  Unit
end
`, "dbg line 38: total(3) = 6\n"},
		{"awaiting each of a background batch", strings.Replace(irScopeBatchHeader, "TASKS", "  std::tasks.Task\n", 1) + `
fn main()
  batch = [1, 2] |> Iter.map(fn id -> Task.spawn(App.audit, fn -> record(id))) |> Iter.to_list()
  _ = batch |> Iter.map(Task.await) |> Iter.to_list()
  dbg total(2)
  Unit
end
`, "dbg line 36: total(2) = 3\n"},
		{"a background task's outcome", strings.Replace(irScopeBatchHeader, "TASKS", "  std::tasks.{Outcome, Task}\n", 1) + `
fn describe(o: Outcome<Unit>) -> String
  case o
    Outcome.Completed(_) -> "completed"
    Outcome.Canceled -> "canceled"
    Outcome.Failed(_) -> "failed"
  end
end

fn main()
  t = Task.spawn(App.audit, fn -> nap())
  dbg describe(Task.outcome(t))
  u = Task.spawn(App.audit, fn -> nap())
  Task.cancel(u)
  dbg describe(Task.outcome(u))
  canceled: Outcome<Unit> = .Canceled
  done: Outcome<Unit> = Outcome.Completed(Unit)
  dbg Task.outcome(u) != done
  dbg Task.outcome(u) == canceled
  Unit
end
`, "dbg line 43: describe(Task.outcome(t)) = \"completed\"\ndbg line 46: describe(Task.outcome(u)) = \"canceled\"\ndbg line 49: Task.outcome(u) != done = True\ndbg line 50: Task.outcome(u) == canceled = True\n"},
	} {
		t.Run(tc.name, func(t *testing.T) { verifyLambdaProgram(t, tc.src, tc.want) })
	}
}

// irScopeBatchHeader is the app for the batch and outcome programs; TASKS
// is replaced by the std/tasks import each program needs.
const irScopeBatchHeader = `import
  std::actors.Actor
TASKS  std::duration.Duration
  std::timer
end

struct App
  audit: ConcurrentScope
  seen: Actor<Int>
end

fn boot(startup: Startup) -> Result<App, String>
  Ok(App{audit: Startup.scope(startup), seen: Actor.new(Startup.scope(startup), 0)})
end

fn record(id: Int) -> Unit
  case Actor.update(App.seen, fn sum -> sum + id)
    Ok(_) -> Unit
    Err(_) -> Unit
  end
end

fn nap() -> Unit
  timer.sleep(Duration.milliseconds(5))
end

// The actor sums the ids in whichever order the tasks got there.
fn total(n: Int) -> Int
  if n == 0 then 0 else (Actor.get(App.seen, fn sum -> sum) |> Result.with_default(0))
end
`

// Every omitted default runs once per call. A named call that skips several
// defaulted parameters of a user function prints each default once, in slot
// order, after every written argument; and a std call that names its last
// default and skips the two before it fills each. Std's defaults are pure, so
// the std case checks the output and that the caller is retained rather than
// counting calls.
func TestIRDefaults_EachHoleRunsOnce(t *testing.T) {
	t.Run("user function", func(t *testing.T) {
		verifyLambdaProgram(t, `import std::io

fn noisy(label: String, n: Int) -> Int
  io.print(label)
  n
end

fn spread(a: Int, b: Int = noisy("b", a + 1), c: Int = noisy("c", b + 1), d: Int = noisy("d", c + 1), e: Int) -> Int
  a + b + c + d + e
end

fn main()
  io.print(spread(noisy("a", 1), e: noisy("e", 10)))
  io.print(spread(1, c: noisy("c!", 7), e: 10))
end
`, "a\ne\nb\nc\nd\n20\nc!\nb\nd\n28\n")
	})
	t.Run("std accessors", func(t *testing.T) {
		src := `import std::actors.Actor

fn one?() -> Bool
  concurrent scope
    a = Actor.new(scope, 1, on_start: fn _ -> Unit)
    Actor.get(a, fn n -> n) == Ok(1)
  end
end

fn main()
  dbg one?()
  Unit
end
`
		verifyLambdaProgram(t, src, "dbg line 11: one?() = True\n")
		p, err := AnalyzeSource("main.nomi", src)
		if err != nil {
			t.Fatalf("the front end now rejects this, so the count below is untested: %v", err)
		}
		res, _, err := GenerateIR(p)
		if err != nil {
			t.Fatal(err)
		}
		retained := false
		for _, mod := range res.IR {
			for _, f := range mod.Funcs() {
				retained = retained || f.Name() == "one?"
			}
		}
		if !retained {
			t.Fatal("one? is not retained, so the VM's fill plan is untested")
		}
	})
}

// Debug of a Unit, bare and as a background task's Completed payload, renders
// `Unit`.
func TestIRTaskScope_UnitPayloadDebug(t *testing.T) {
	verifyLambdaProgram(t, `import std::tasks.Task
struct App
  s: ConcurrentScope
end
fn boot(startup: Startup) -> Result<App, String>
  Ok(App{s: Startup.scope(startup)})
end
fn ok() -> Result<Unit, String>
    Ok(Unit)
end
fn show() -> Unit
  t = Task.spawn(App.s, fn -> Unit)
  dbg Task.outcome(t)
  dbg ok()
  dbg Unit
  Unit
end
fn main()
  show()
  ConcurrentScope.flush(App.s)
  Unit
end
`, "dbg line 13: Task.outcome(t) = Completed(Unit)\ndbg line 14: ok() = Ok(Unit)\ndbg line 15: Unit = Unit\n")
}
