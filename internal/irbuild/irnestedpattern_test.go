package irbuild

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// irRetainedFuncNames lowers src as main.nomi and answers the names of the
// functions its module retained.
func irRetainedFuncNames(t *testing.T, src string) map[string]bool {
	t.Helper()
	path := filepath.Join(t.TempDir(), "main.nomi")
	if err := os.WriteFile(path, []byte(src), 0600); err != nil {
		t.Fatal(err)
	}
	p, err := Analyze(path)
	if err != nil {
		t.Fatalf("the front end rejects the fixture, so nothing below is tested: %v", err)
	}
	res, _, err := GenerateIR(p)
	if err != nil {
		t.Fatal(err)
	}
	names := map[string]bool{}
	for _, m := range res.IR {
		if m.Name() != path {
			continue
		}
		for _, f := range m.Funcs() {
			names[f.Name()] = true
		}
	}
	return names
}

const irNestedPatternSource = `import std::io

enum Shape
  Circle Int
  Square Int
  Dot
  Named String
  Box {w: Int, h: Int}
end

fn classify(m: Option<Shape>) -> Int
  case m
    Some(Shape.Circle(r)) -> r * 3
    Some(Shape.Square(4)) -> 100
    Some(Shape.Square(s)) -> s * s
    Some(.Named("x")) -> 7
    Some(Shape.Box{w:, h:}) -> w * h
    Some(Shape.Dot) -> 0
    Some(_) -> 1
    None -> -1
  end
end

fn outcome(r: Result<Shape, String>) -> String
  case r
    Ok(Shape.Circle(_)) -> "circle"
    Ok(_other) -> "other"
    Err(e) -> e
  end
end

fn main()
  io.print(classify(Some(Shape.Circle(2))))
  io.print(classify(Some(Shape.Square(4))))
  io.print(classify(Some(Shape.Square(5))))
  io.print(classify(Some(Shape.Named("x"))))
  io.print(classify(Some(Shape.Named("y"))))
  io.print(classify(Some(Shape.Box{w: 2, h: 9})))
  io.print(classify(Some(Shape.Dot)))
  io.print(classify(None))
  io.print(outcome(Ok(Shape.Circle(1))))
  io.print(outcome(Ok(Shape.Dot)))
  io.print(outcome(Err("bad")))
end
`

// A variant pattern nested in a prelude constructor's payload tests the outer
// tag, projects the payload and tests the inner tag in the success arm. A
// failed inner test proceeds to the next arm.
func TestIRNestedPattern_VariantInsidePreludePayload(t *testing.T) {
	names := irRetainedFuncNames(t, irNestedPatternSource)
	for _, fn := range []string{"classify", "outcome", "main"} {
		if !names[fn] {
			t.Errorf("%s was not retained", fn)
		}
	}
	verifyLambdaProgram(t, irNestedPatternSource,
		"6\n100\n25\n7\n1\n18\n0\n-1\ncircle\nother\nbad\n")
}

const irActorFieldSource = `import
  std::actors.Actor
  std::actors.Turn.Ready
  std::io
end

enum Request
  Increment Int
  Report {to: Actor<Int>}
  Explode
end

struct Counter
  count: Actor<Int>
end

fn increment(counter: Counter, n: Int) -> Unit
  case Actor.send(counter.count, fn count -> handle(count, Request.Increment(n)))
    Ok(_) -> Unit
    Err(_) -> Unit
  end
end

fn ask(counter: Counter, seen: Actor<Int>) -> Int
  _ = Actor.update(counter.count, fn count -> Ready(handle(count, Request.Report{to: seen})))
  case Actor.get(seen, fn n -> Ready(n))
    Ok(v) -> v
    Err(_) -> -1
  end
end

fn handle(count: Int, request: Request) -> Int
  case Some(request)
    Some(Request.Increment(n)) -> count + n
    Some(Request.Report{to:}) ->
      _ = Actor.send(to, fn _ -> count)
      count
    Some(Request.Explode) -> count / must NonZeroInt.option_from(count - count)
    None -> -1
  end
end

fn main()
  got = concurrent scope
    counter = Counter{count: Actor.new(scope, 0)}
    increment(counter, 5)
    increment(counter, 7)
    ask(counter, Actor.new(scope, 0))
  end
  io.print(got)
end
`

// A struct field holding an actor, and an enum whose struct-shaped variant
// holds an actor of Int: construction, field reads through the struct, and
// the nested patterns over the request.
func TestIRNestedPattern_HandleFieldsInStructsAndVariants(t *testing.T) {
	names := irRetainedFuncNames(t, irActorFieldSource)
	for _, fn := range []string{"increment", "ask", "handle", "main"} {
		if !names[fn] {
			t.Errorf("%s was not retained", fn)
		}
	}
	verifyLambdaProgram(t, irActorFieldSource, "12\n")
}

const irSpawnCallSupervisorSource = `import
  std::duration.Duration
  std::supervisors.{Restart, Supervisor}
  std::tasks.{Outcome, Owner, Task}
  std::testing.Clock
end

pub struct App
  context: Context
  jobs: List<Task<Unit>>
end

fn group(timeout: Duration) -> Supervisor
  Supervisor.new(shutdown_timeout: timeout, max_running: 2, restart: Restart.Temporary)
end

fn start(seen: Int) -> List<Task<Unit>>
  a = Owner.spawn(group(Duration.seconds(1)), fn -> report(seen, 1))
  b = group(Duration.seconds(2)) |> Owner.spawn(fn -> report(seen, 2))
  [a, b]
end

fn report(seen: Int, n: Int) -> Unit
  _ = seen + n
  Unit
end

pub fn boot() -> Result<App, String>
  Ok(App{context: Context.root(), jobs: start(0)})
end

fn main() end

group "spawn over a called supervisor"
  clock Clock.Virtual

  boot boot()

  test "both tasks report"
    done = concurrent _scope
      Iter.map(App.jobs, fn job -> Task.outcome(job)) |> Iter.to_list()
    end
    assert done == [Outcome.Completed(Unit), Outcome.Completed(Unit)]
  end
end
`

// A supervisor argument that is a call, written directly or piped, is
// evaluated after the task body's func literal, as native writes it inline.
func TestIRNestedPattern_SpawnOverACalledSupervisor(t *testing.T) {
	run := irTestGroupVM(t, irSpawnCallSupervisorSource, 1)
	retained := map[string]bool{}
	for _, f := range run.module.Funcs() {
		retained[f.Name()] = true
	}
	if !retained["start"] {
		t.Error("start was not retained")
	}
}

// An enum whose task field carries the enum itself, directly or inside a
// composite, is in the value domain (irHandleOnWalk decides the handle's
// element co-inductively): a function taking a task of it is retained, and
// its nested patterns over the awaited value run.
func TestIRNestedPattern_SelfCarryingHandlesRun(t *testing.T) {
	for _, tc := range []struct{ name, elem, value string }{
		{"self-carrying task", "Request", "Request.Stop"},
		{"self-carrying task of a composite", "List<Request>", "[Request.Stop]"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := `import
  std::io
  std::tasks.Task
end

enum Request
  Ask {reply: Task<` + tc.elem + `>}
  Stop
end

fn pick(job: Task<Request>) -> Int
  case Some(Task.await(job))
    Some(Request.Stop) -> 1
    Some(_) -> 2
    None -> 0
  end
end

fn main()
  got = concurrent scope
    reply = Task.spawn(scope, fn -> ` + tc.value + `)
    ask = Task.spawn(scope, fn -> Request.Ask{reply:})
    stop = Task.spawn(scope, fn -> Request.Stop)
    _ = Task.await(reply)
    picked = (pick(ask), pick(stop))
    _ = Task.await(ask)
    _ = Task.await(stop)
    picked
  end
  io.print(got.first)
  io.print(got.second)
end
`
			// irRetainedNames fails the test if the front end rejects the
			// source, so a rejection cannot pass for a run.
			verifyDeferProgram(t, src, "2\n1\n", "pick", "main")
		})
	}
}

// A Float field sub-pattern inside a nested struct-shaped variant is a literal
// test on the projected field, as an Int one is: rt.Equal compares it.
func TestIRNestedPattern_FloatFieldSubPatternRuns(t *testing.T) {
	verifyDeferProgram(t, `import std::io

enum Shape
  Box {w: Float, h: Int}
  Dot
end

fn pick(m: Option<Shape>) -> Int
  case m
    Some(Shape.Box{w: 2.0, h:}) -> h
    Some(_) -> 0
    None -> -1
  end
end

fn main()
  io.print(pick(Some(Shape.Box{w: 2.0, h: 7})))
  io.print(pick(Some(Shape.Box{w: 2.5, h: 7})))
  io.print(pick(Some(Shape.Dot)))
  io.print(pick(None))
end
`, "7\n0\n0\n-1\n", "pick", "main")
}

// A nested variant pattern in `assert pattern = value` shares the case test:
// the outer tag, the payload, then the inner tag, each failure reaching the
// mismatch report.
func TestIRNestedPattern_PatternAssertion(t *testing.T) {
	out := irPatternAssertVM(t, `enum Shape
  Circle Int
  Dot
end

fn pick(n: Int) -> Option<Shape>
  if n > 0 then Some(Shape.Circle(n)) else Some(Shape.Dot)
end

test "a nested pattern binds the inner payload"
  assert Some(Shape.Circle(r)) = pick(3)
  assert r == 3
end

test "an inner tag mismatch fails the assertion"
  assert Some(Shape.Circle(r)) = pick(0)
  assert r == 0
end
`, 2)
	if !strings.Contains(out, "1 passed, 1 failed") {
		t.Errorf("the report lacks one pass and one failure:\n%s", out)
	}
}

// A supervisor operand that is a call to a function reading an app field retains, with
// native's Go: the call is spelled inline in the spawn, after the task body's
// func literal.
func TestIRNestedPattern_SpawnOverACalledAppSupervisor(t *testing.T) {
	src := `import
  std::io
  std::supervisors.{Supervisor}
  std::tasks.Owner
end
pub struct App
  context: Context
  s: Supervisor
end
fn boot() -> Result<App, String>
  Ok(App{context: Context.root(), s: Supervisor.new(max_running: 1)})
end
fn pick() -> Supervisor
  App.s
end
fn spawn_into() -> Unit
  _ = Owner.spawn(pick(), fn -> io.print("ran"))
  Unit
end
fn main()
  spawn_into()
  _ = Supervisor.flush(App.s)
  Unit
end
`
	if names := irRetainedFuncNames(t, src); !names["spawn_into"] {
		t.Fatal("spawn_into was not retained")
	}
	verifyLambdaProgram(t, src, "ran\n")
}

// A called supervisor operand spread over several lines keeps native's line
// map: the task body's func literal is written where the supervisor call's
// operands left the cursor, whether the call is piped or an argument. The
// tasks' own order is the scheduler's, so they print nothing.
func TestIRNestedPattern_SpawnOverAMultilineCalledSupervisor(t *testing.T) {
	src := `import
  std::duration.Duration
  std::io
  std::supervisors.{Backoff, Restart, Supervisor}
  std::tasks.Owner
end
pub struct App
  context: Context
  s: Supervisor
end
fn boot() -> Result<App, String>
  start()
  Ok(App{context: Context.root(), s: Supervisor.new(max_running: 1)})
end
fn group(timeout: Duration) -> Supervisor
  Supervisor.new(shutdown_timeout: timeout, max_running: 1)
end
fn start() -> Unit
  _ =
    Supervisor.new(
      shutdown_timeout: Duration.seconds(5),
      max_running: 1,
      restart: Restart.Temporary,
      backoff: Backoff.Exponential{
        max_restarts: 3,
        max_elapsed: Duration.minutes(5),
      },
    )
    |> Owner.spawn(fn -> idle(1))
  _ = Owner.spawn(
    group(Duration.seconds(1)),
    fn -> idle(2),
  )
  Unit
end
fn idle(n: Int) -> Unit
  _ = n
  Unit
end
fn main()
  _ = Supervisor.flush(App.s)
  io.print("done")
end
`
	if names := irRetainedFuncNames(t, src); !names["start"] {
		t.Fatal("start was not retained")
	}
	verifyLambdaProgram(t, src, "done\n")
}
