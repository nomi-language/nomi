package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// Rule 1 of structured concurrency (spec §16 *Static guarantees*) is a fact
// of the boot-only check's program graph (analysis.CheckBootScope): a
// function that calls a spawner, or such a function, outside its own blocks
// and task bodies starts a task in its caller's block, and a body no
// caller's block can cover (main, a test, a `once`'s value) is reported
// where it calls one outside every block.

// analyzeConcurrent builds + type-checks + runs the concurrency checks
// (CheckBootScope, CheckTaskLifetime) over a source string, returning the
// combined diagnostics. The helper prepends the std::tasks import so
// fixtures can focus on the rule under test.
func analyzeConcurrent(src string) []analysis.TypeError {
	src = "import std::tasks.Task\n\n" + src
	return analyzeConcurrentRaw(src)
}

func analyzeConcurrentRaw(src string) []analysis.TypeError {
	tokens := lexer.Lex(src)
	nodes, _ := parser.ParseWithRecovery(tokens)
	nodes = ast.LowerTypeBodies(nodes)
	lib := loadStd()
	fa := analysis.BuildFileWithStdlib(nodes, lib.Primitives, lib.Modules, "", nil)
	analysis.AttachStdlibProjectImpls(fa, lib.Files)
	var errs []analysis.TypeError
	errs = append(errs, analysis.BuildTypes(fa, nodes)...)
	errs = append(errs, analysis.CheckTypes(fa, nodes)...)
	errs = append(errs, analysis.CheckBootScope(fa, nodes)...)
	errs = append(errs, analysis.CheckTaskLifetime(fa, nodes)...)
	return errs
}

func expectConcurrentError(t *testing.T, errs []analysis.TypeError, substr string) {
	t.Helper()
	for _, e := range errs {
		if strings.Contains(diagText(e), substr) {
			return
		}
	}
	msgs := make([]string, len(errs))
	for i, e := range errs {
		msgs[i] = e.Error()
	}
	t.Fatalf("expected error containing %q, got %d errors:\n  %s", substr, len(errs), strings.Join(msgs, "\n  "))
}

func expectNoConcurrentError(t *testing.T, errs []analysis.TypeError, substr string) {
	t.Helper()
	for _, e := range errs {
		if strings.Contains(diagText(e), substr) {
			msgs := make([]string, len(errs))
			for i, e := range errs {
				msgs[i] = e.Error()
			}
			t.Fatalf("expected no error containing %q, got:\n  %s", substr, strings.Join(msgs, "\n  "))
		}
	}
}

// expectErrors requires errs to be exactly want, each "line:col message".
func expectErrors(t *testing.T, errs []analysis.TypeError, want ...string) {
	t.Helper()
	got := make([]string, len(errs))
	for i, e := range errs {
		got[i] = fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message)
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("got:\n  %s\nwant:\n  %s", strings.Join(got, "\n  "), strings.Join(want, "\n  "))
	}
}

// expectAccepted requires src to check with no error at all.
func expectAccepted(t *testing.T, errs []analysis.TypeError) {
	t.Helper()
	expectErrors(t, errs)
}

func startsTaskCall(name string) string {
	return "`" + name + "` starts a task in its caller's block, so call it inside a `concurrent` block"
}

func startsTaskValue(name string) string {
	return "`" + name + "` starts a task in its caller's block, so it cannot be used as a value; call it in a lambda inside the block"
}

func TestConcurrentScope_BareSpawnIsNotPrelude_Errors(t *testing.T) {
	src := `fn demo() -> Int
  concurrent
    t = spawn(fn -> 42)
    t
  end
end`
	errs := analyzeConcurrentRaw(src)
	expectConcurrentError(t, errs, "undefined variable 'spawn'")
}

func TestConcurrentScope_LocalSpawnFunctionIsNotTaskSpawn_OK(t *testing.T) {
	src := `fn spawn(n: Int) -> Int
  n
end

fn main()
  _ = spawn(42)
end`
	expectAccepted(t, analyzeConcurrentRaw(src))
}

// Rule 1 (positive case): `spawn` directly inside a `concurrent` block.
func TestConcurrentScope_SpawnInsideConcurrentBlock_OK(t *testing.T) {
	src := `fn main()
  _ =
    concurrent
      t = Task.spawn(fn -> 42)
      Task.await(t)
    end
end`
	expectAccepted(t, analyzeConcurrent(src))
}

// Rule 1 (negative case): a spawn in main outside every block.
func TestConcurrentScope_SpawnOutsideConcurrent_Errors(t *testing.T) {
	src := `fn main()
  t = Task.spawn(fn -> 42)
  _ = Task.await(t)
end`
	expectErrors(t, analyzeConcurrent(src), "4:17 spawn outside concurrent block")
}

// Whether a call is std's `Task.spawn` is its declaration's identity:
// std's Task imported as `Job` spawns, and a program's own `Task` does not.
func TestConcurrentScope_SpawnIsStdsByDeclaration(t *testing.T) {
	errs := analyzeConcurrentRaw(`import std::tasks.{Task as Job}

fn main()
  t = Job.spawn(fn -> 42)
  _ = Job.await(t)
end`)
	expectErrors(t, errs, "4:16 spawn outside concurrent block")

	errs = analyzeConcurrentRaw(`struct Task
  n: Int

  fn spawn(f: () -> Int) -> Task
    Task{n: f()}
  end
end

fn main()
  _ = Task.spawn(fn -> 42).n
end`)
	expectAccepted(t, errs)
}

// Rule 1 (transitive case): `spawn` inside a helper that is only called
// from inside a `concurrent` block. The chain bottoms out inside a
// `concurrent` ancestor, so the call is legal.
func TestConcurrentScope_SpawnInHelperReachableFromConcurrent_OK(t *testing.T) {
	src := `fn helper() -> Task<Int>
  Task.spawn(fn -> 99)
end
fn main()
  _ =
    concurrent
      t = helper()
      Task.await(t)
    end
end`
	expectAccepted(t, analyzeConcurrent(src))
}

// Rule 1 (transitive negative): main calls a helper that spawns, outside
// every block. The error is at main's call, which names the helper; the
// helper's own spawn is legal, since a caller's block can cover it.
func TestConcurrentScope_SpawnInHelperWithBadCallSite_Errors(t *testing.T) {
	src := `fn helper() -> Int
  t = Task.spawn(fn -> 99)
  Task.await(t)
end
fn main()
  _ = helper()
end`
	expectErrors(t, analyzeConcurrent(src), "8:13 "+startsTaskCall("helper"))
}

// A function that starts a task in its caller's block is legal to declare
// at any visibility, and one nothing calls is no error: a library's
// public function that spawns is its callers' to call inside a block.
func TestConcurrentScope_AnUncalledFunctionThatSpawnsIsNoError(t *testing.T) {
	src := `pub fn start() -> Task<Int>
  Task.spawn(fn -> 1)
end

private fn start_private() -> Task<Int>
  Task.spawn(fn -> 2)
end

fn main()
end`
	expectAccepted(t, analyzeConcurrent(src))
}

// std's Agent.new starts its actor's task in its caller's block: a call in
// main outside every block is an error at the call, and the same call in a
// block is accepted.
func TestConcurrentScope_AgentNewOutsideABlockIsRejectedAtTheCall(t *testing.T) {
	errs := analyzeConcurrentRaw(`import
    std::actors.Agent
end

fn main()
    counter = Agent.new(0)
    _ = Agent.cast(counter, fn n -> n + 1)
end`)
	expectErrors(t, errs, "6:24 "+startsTaskCall("Agent.new"))

	errs = analyzeConcurrentRaw(`import
    std::actors.Agent
end

fn main()
    _ =
        concurrent
            counter = Agent.new(0)
            Agent.cast(counter, fn n -> n + 1)
        end
end`)
	expectAccepted(t, errs)
}

// A function that starts a task in its caller's block named as a value is
// an error there: a function value may be called anywhere.
func TestConcurrentScope_AFunctionThatSpawnsAsAValueIsRejected(t *testing.T) {
	errs := analyzeConcurrent(`fn helper() -> Int
    Task.await(Task.spawn(fn -> 1))
end

fn main()
    a =
        concurrent
            helper()
        end
    f = helper
    _ = a + f()
end`)
	expectErrors(t, errs, "12:9 "+startsTaskValue("helper"))
}

// A spawner named as a value is rejected the same way.
func TestConcurrentScope_TaskSpawnAsAValueIsRejected(t *testing.T) {
	errs := analyzeConcurrent(`fn main()
    start: (() -> Int) -> Task<Int> = Task.spawn
    _ = start
end`)
	expectErrors(t, errs, "4:44 "+startsTaskValue("Task.spawn"))
}

// A function passed to a spawner as its task body runs in the task, inside
// the block the spawn joins: it is no value a caller could call elsewhere.
func TestConcurrentScope_AFunctionPassedToSpawnIsATaskBody(t *testing.T) {
	errs := analyzeConcurrent(`fn helper() -> Int
    Task.await(Task.spawn(fn -> 1))
end

fn main()
    _ =
        concurrent
            t = Task.spawn(helper)
            Task.await(t)
        end
end`)
	expectAccepted(t, errs)
}

// A test body has no caller's block: a spawn in it outside every block is
// an error, and so is one in an assertion; inside a block it is accepted.
func TestConcurrentScope_ATestBodyIsChecked(t *testing.T) {
	errs := analyzeConcurrent(`test "outside"
    t = Task.spawn(fn -> 1)
    assert Task.await(t) == 1
    assert Task.await(Task.spawn(fn -> 2)) == 2
end`)
	expectErrors(t, errs, "4:19 spawn outside concurrent block", "6:33 spawn outside concurrent block")

	errs = analyzeConcurrent(`test "inside"
    n =
        concurrent
            t = Task.spawn(fn -> 1)
            Task.await(t)
        end
    assert n == 1
end`)
	expectAccepted(t, errs)
}

// An attached test's body is a test body: a spawn in it outside every
// block is an error there, and so is a call of a function that starts a
// task in its caller's block; inside a block both are accepted.
func TestConcurrentScope_AnAttachedTestIsChecked(t *testing.T) {
	errs := analyzeConcurrent(`//! t = Task.spawn(fn -> 1)
//! assert Task.await(t) == 1
//! assert one() == 1
fn one() -> Int
    Task.await(Task.spawn(fn -> 1))
end`)
	expectErrors(t, errs, "3:19 spawn outside concurrent block", "5:15 "+startsTaskCall("one"))

	errs = analyzeConcurrent(`//! n =
//!     concurrent
//!         t = Task.spawn(fn -> 1)
//!         Task.await(t) + one()
//!     end
//! assert n == 2
fn one() -> Int
    Task.await(Task.spawn(fn -> 1))
end`)
	expectAccepted(t, errs)
}

// Every expression position is read: a named argument and a range.
func TestConcurrentScope_EveryExpressionPositionIsRead(t *testing.T) {
	errs := analyzeConcurrent(`fn id(x: Int) -> Int
    x
end

fn main()
    _ = id(x: Task.await(Task.spawn(fn -> 1)))
    _ = Task.await(Task.spawn(fn -> 1))..3
end`)
	expectErrors(t, errs, "8:36 spawn outside concurrent block", "9:30 spawn outside concurrent block")
}

// A function declared in a body is a function of its own: main's call of
// it outside every block is the error.
func TestConcurrentScope_ALocalFunctionIsAFunction(t *testing.T) {
	errs := analyzeConcurrent(`fn main()
    fn go() -> Int
        Task.await(Task.spawn(fn -> 1))
    end
    _ = go()
end`)
	expectErrors(t, errs, "7:11 "+startsTaskCall("go"))
}

// A `once`'s value has no caller's block.
func TestConcurrentScope_AOnceValueIsChecked(t *testing.T) {
	errs := analyzeConcurrent(`once n = Task.await(Task.spawn(fn -> 1))

fn main()
    _ = n
end`)
	expectErrors(t, errs, "3:31 spawn outside concurrent block")
}

// A lambda's body counts where the lambda is written. Written outside every
// block, its calls are charged to the body that holds it, even when the
// lambda is called only inside a block: a known limitation, the error a
// lambda could not escape a block to answer.
func TestConcurrentScope_ALambdaWrittenOutsideABlockIsChargedThere(t *testing.T) {
	errs := analyzeConcurrent(`fn helper() -> Int
    Task.await(Task.spawn(fn -> 1))
end

fn main()
    f = fn -> helper()
    a =
        concurrent
            f()
        end
    _ = a
end`)
	expectErrors(t, errs, "8:21 "+startsTaskCall("helper"))
}

// A lambda written inside a block that starts a task there may not be the
// block's value: called after the block ends, its spawn would have no block
// to join. The error is at the lambda, or at the name that is the value.
func escapeError(at string) string {
	return at + " this function starts a task in the `concurrent` block it is written in, " +
		"so it cannot leave the block; call it before the block ends"
}

func TestConcurrentScope_ALambdaThatIsTheBlocksValueIsRejected(t *testing.T) {
	errs := analyzeConcurrent(`fn main()
    f =
        concurrent
            fn -> Task.await(Task.spawn(fn -> 1))
        end
    _ = f()
end`)
	expectErrors(t, errs, escapeError("6:13"))
}

func TestConcurrentScope_ANameBoundToALambdaThatIsTheBlocksValueIsRejected(t *testing.T) {
	errs := analyzeConcurrent(`fn main()
    f =
        concurrent
            start = fn -> Task.await(Task.spawn(fn -> 1))
            start
        end
    _ = f()
end`)
	expectErrors(t, errs, escapeError("7:13"))
}

// The lambda may also be an item of a literal that is the block's value:
// a tuple, a list, a struct or an enum variant, at any depth of literals.
// The second lambda starts its task through a function that does.
func TestConcurrentScope_ALambdaInALiteralThatIsTheBlocksValueIsRejected(t *testing.T) {
	errs := analyzeConcurrent(`struct Starters
    first: () -> Int
end

fn start() -> Int
    Task.await(Task.spawn(fn -> 1))
end

fn main()
    (n, fs, s, m) =
        concurrent
            go = fn -> start()
            (1, [go, fn -> 2], Starters{first: fn -> start()}, Some((fn -> start(), 3)))
        end
    _ = n
    _ = fs
    _ = s
    _ = m
end`)
	expectErrors(t, errs, escapeError("15:18"), escapeError("15:48"), escapeError("15:70"))
}

// The same lambda called before the block ends is accepted, and a lambda
// that starts no task may be the block's value.
func TestConcurrentScope_ALambdaCalledInItsBlockOrStartingNoTaskIsAccepted(t *testing.T) {
	errs := analyzeConcurrent(`fn main()
    n =
        concurrent
            start = fn -> Task.await(Task.spawn(fn -> 1))
            start()
        end
    f =
        concurrent
            k = Task.await(Task.spawn(fn -> 1))
            fn -> k + 1
        end
    g =
        concurrent
            fn ->
                concurrent
                    Task.await(Task.spawn(fn -> 2))
                end
        end
    _ = n + f() + g()
end`)
	expectAccepted(t, errs)
}

// A lambda that leaves its block any other way is not followed: passed
// through a function, or bound again under another name. Called after the
// block, it traps at run time (rt.TaskSpawn). A known gap.
func TestConcurrentScope_ALambdaEscapingItsBlockOtherwiseIsAKnownGap(t *testing.T) {
	errs := analyzeConcurrent(`fn keep(f: () -> Int) -> () -> Int
    f
end

fn main()
    f =
        concurrent
            keep(fn -> Task.await(Task.spawn(fn -> 1)))
        end
    g =
        concurrent
            start = fn -> Task.await(Task.spawn(fn -> 1))
            again = start
            again
        end
    _ = f() + g()
end`)
	expectAccepted(t, errs)
}

// A lazy iterator built in a block whose function spawns, read after the
// block, traps at run time (rt.TaskSpawn). A known gap: catching it needs
// effects on function types, which would say the iterator's function
// starts a task.
func TestConcurrentScope_ALazyIteratorThatSpawnsReadAfterItsBlockIsAKnownGap(t *testing.T) {
	errs := analyzeConcurrent(`fn main()
    pages = [1, 2]
    tasks =
        concurrent
            pages |> Iter.map(fn page -> Task.spawn(fn -> page))
        end
    _ = tasks |> Iter.to_list()
end`)
	expectAccepted(t, errs)
}

// An interface impl function that starts a task in its caller's block is an
// error at the function: a call through the interface cannot carry the
// need to its callers.
func TestConcurrentScope_AnImplThatSpawnsForItsCallerIsRejected(t *testing.T) {
	errs := analyzeConcurrent(`interface Starter
    fn start(value: self) -> Int
end

struct Job
    n: Int
end

impl Starter for Job
    fn start(job: Job) -> Int
        Task.await(Task.spawn(fn -> job.n))
    end
end

fn main()
    a =
        concurrent
            Starter.start(Job{n: 1})
        end
    _ = a
end`)
	expectErrors(t, errs, "12:8 `Job`'s `start` starts a task in its caller's block, which a call through `Starter` cannot promise; open a `concurrent` block in it or take a supervisor")

	errs = analyzeConcurrent(`interface Starter
    fn start(value: self) -> Int
end

struct Job
    n: Int
end

impl Starter for Job
    fn start(job: Job) -> Int
        concurrent
            Task.await(Task.spawn(fn -> job.n))
        end
    end
end

fn main()
    _ = Starter.start(Job{n: 1})
end`)
	expectAccepted(t, errs)
}
