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

func TestConcurrentScope_BareSpawnIsNotPrelude_Errors(t *testing.T) {
	src := `fn demo() -> Int
  concurrent scope
    t = spawn(scope, fn -> 42)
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

func TestConcurrentScope_SpawnOnTheBlocksScope_OK(t *testing.T) {
	src := `fn main()
  _ =
    concurrent scope
      t = Task.spawn(scope, fn -> 42)
      Task.await(t)
    end
end`
	expectAccepted(t, analyzeConcurrent(src))
}

// A block names its scope: one written bare is an error with a fix that
// names it, and still checks its body.
func TestConcurrentScope_ABareBlockIsRejectedWithAFix(t *testing.T) {
	errs := analyzeConcurrent(`fn main()
  _ =
    concurrent
      42
    end
end`)
	var found *analysis.TypeError
	for i := range errs {
		if errs[i].Code == analysis.ConcurrentNeedsScopeCode {
			found = &errs[i]
		}
	}
	if found == nil {
		t.Fatalf("a bare concurrent block is admitted: %v", errs)
	}
	if found.Line != 5 || found.Col != 5 || found.Message != "a concurrent block names its scope: `concurrent scope`" {
		t.Fatalf("got %d:%d %q", found.Line, found.Col, found.Message)
	}
	fix := found.Fix
	if fix == nil || len(fix.Edits) != 1 || fix.Edits[0].Text != " scope" ||
		fix.Edits[0].Start != (parser.Pos{Line: 5, Col: 15}) || fix.Edits[0].End != (parser.Pos{Line: 5, Col: 15}) {
		t.Fatalf("the fix does not insert ` scope` after `concurrent`: %+v", fix)
	}
}

// Whether a call is std's `Task.spawn` is its declaration's identity:
// std's Task imported as `Job` starts a task whose handle is held to rule
// 2, and a program's own `Task` does not.
func TestConcurrentScope_SpawnIsStdsByDeclaration(t *testing.T) {
	errs := analyzeConcurrentRaw(`import std::tasks.Task as Job

fn start(scope: ConcurrentScope) -> Unit
  t = Job.spawn(scope, fn -> 42)
  _ = Job.inspect(t)
end`)
	expectConcurrentError(t, errs, "Task bound to 't' is never awaited or canceled")

	errs = analyzeConcurrentRaw(`struct Task
  n: Int

  fn spawn(f: () -> Int) -> Task
    Task{n: f()}
  end
end

fn main()
  t = Task.spawn(fn -> 42)
  _ = t.n
end`)
	expectAccepted(t, errs)
}

// A function that takes a block's scope starts tasks on it and settles the
// handles it binds before it returns; called in a block, or passed the
// scope, it is accepted.
func TestConcurrentScope_AHelperTakingTheScopeSpawns_OK(t *testing.T) {
	src := `import std::tasks.Task

fn both(scope: ConcurrentScope) -> Int
  a = Task.spawn(scope, fn -> 1)
  b = Task.spawn(scope, fn -> 2)
  Task.await(a) + Task.await(b)
end

fn later(scope: ConcurrentScope) -> Unit
  _ = Task.spawn(scope, fn -> Unit)
end

fn main()
  _ =
    concurrent scope
      later(scope)
      both(scope)
    end
end`
	expectAccepted(t, analyzeConcurrentRaw(src))
}

// handedOn is a program whose helpers return handles, plain, bound and in
// a tuple, and one that puts a handle in a struct; main binds their
// results and does USE.
const handedOn = `import std::tasks.Task

struct Held
  task: Task<Int>
end

fn start(scope: ConcurrentScope) -> Task<Int>
  Task.spawn(scope, fn -> 1)
end

fn handed(scope: ConcurrentScope, first: Bool) -> Task<Int>
  t = Task.spawn(scope, fn -> 2)
  if first then t else t
end

fn pair(scope: ConcurrentScope) -> (Task<Int>, List<Task<Int>>)
  a = Task.spawn(scope, fn -> 3)
  hs = [1, 2] |> Iter.map(fn n -> Task.spawn(scope, fn -> n)) |> Iter.to_list()
  (a, hs)
end

fn held(scope: ConcurrentScope) -> Held
  h = Task.spawn(scope, fn -> 4)
  Held{task: h}
end

fn main()
  concurrent scope
    t = start(scope)
    u = handed(scope, True)
    (a, hs) = pair(scope)
    kept = held(scope)
    USE
  end
end`

// A function's result hands the handles it is made of to the caller, and a
// name bound from a call whose result is a handle, or a tuple pattern's
// name bound to one, is the caller's to settle by rule 2. A handle held in
// a struct is not handed on.
func TestConcurrentScope_AHandleFromAHelperIsTheCallersToSettle(t *testing.T) {
	settled := "_ = Task.await(t)\n    _ = Task.await(u)\n    _ = Task.await(a)\n" +
		"    _ = hs |> Iter.map(Task.await) |> Iter.to_list()\n    _ = Task.await(kept.task)"
	got := notSettled(analyzeConcurrentRaw(strings.ReplaceAll(handedOn, "USE", settled)))
	if len(got) != 1 || got["h"].Line != 23 {
		t.Fatalf("want only the handle held in a struct reported, at line 23; got %v", got)
	}

	errs := analyzeConcurrentRaw(strings.ReplaceAll(handedOn, "USE", "_ = Task.inspect(t)"))
	got = notSettled(errs)
	want := map[string]string{
		"t":  "Task bound to 't' is never awaited or canceled: line 33 passes it to `Task.inspect`",
		"u":  "Task bound to 'u' is never awaited or canceled; pass it to",
		"a":  "Task bound to 'a' is never awaited or canceled; pass it to",
		"hs": "Tasks bound to 'hs' are never awaited or canceled; pass them to",
		"h":  "Task bound to 'h' is never awaited or canceled",
	}
	if len(got) != len(want) {
		t.Fatalf("want %d handles reported, got %v", len(want), got)
	}
	for name, says := range want {
		if e, ok := got[name]; !ok || !strings.Contains(e.Message, says) {
			t.Errorf("%s: want a message containing %q, got %v", name, says, got[name])
		}
	}
}

// A handle from a helper discarded with `_` is rule 2's error, which names
// the helper.
func TestConcurrentScope_ADiscardedHandleFromAHelperIsRejected(t *testing.T) {
	src := `import std::tasks.Task

fn start(scope: ConcurrentScope) -> Task<Int>
  Task.spawn(scope, fn -> 1)
end

fn both(scope: ConcurrentScope) -> (Task<Int>, Task<Int>)
  (start(scope), start(scope))
end

fn main()
  concurrent scope
    _ = start(scope)
    (a, _) = both(scope)
    Task.cancel(a)
  end
end`
	errs := analyzeConcurrentRaw(src)
	expectErrors(t, errs,
		"13:5 a task from `start` is awaited or canceled, and `_ =` discards its handle; "+
			"await it, or start a task nobody awaits with `_ = Task.spawn(scope, body)`, whose body returns `Unit`",
		"14:9 a task from `both` is awaited or canceled, and `_` discards its handle; "+
			"await it, or start a task nobody awaits with `_ = Task.spawn(scope, body)`, whose body returns `Unit`")
	for _, e := range errs {
		if e.Code != analysis.TaskNotSettledCode {
			t.Fatalf("code %q", e.Code)
		}
	}
}

// A handle discarded where it is spawned is rule 2's error when its body
// returns a value, whose message points to awaiting it or to a body that
// returns Unit. A body that returns Unit is a task the block waits for.
func TestConcurrentScope_ADiscardedSpawnOfAValueIsRefused(t *testing.T) {
	src := `import std::tasks.Task

fn start(scope: ConcurrentScope) -> Unit
  _ = Task.spawn(scope, fn -> 1)
end`
	errs := analyzeConcurrentRaw(src)
	expectErrors(t, errs, "4:3 `_ =` discards a task whose body returns a value nobody reads; "+
		"await the task, or have its body handle its result and return `Unit`")
	if errs[0].Code != analysis.TaskNotSettledCode {
		t.Fatalf("code %q", errs[0].Code)
	}
	expectAccepted(t, analyzeConcurrentRaw(`import std::tasks.Task

fn start(scope: ConcurrentScope) -> Unit
  _ = Task.spawn(scope, fn -> Unit)
end`))
}

// A Task held in a struct, a tuple or a list that leaves its block is
// rejected by its type, whatever expression makes it. A `ConcurrentScope`'s type does
// not say whose it is, so one a call answers inside a value is not.
func TestConcurrentScope_ATaskLeavingInsideAValueIsRejectedByType(t *testing.T) {
	src := `import std::tasks.Task

struct Held
  task: Task<Int>
end

fn hold(scope: ConcurrentScope) -> Held
  Held{task: Task.spawn(scope, fn -> 1)}
end

fn keep(scope: ConcurrentScope) -> List<ConcurrentScope>
  [scope]
end

fn main()
  held =
    concurrent scope
      hold(scope)
    end
  _ = Task.await(held.task)
  kept =
    concurrent scope
      keep(scope)
    end
  _ = kept
end`
	var got []string
	for _, e := range analyzeConcurrentRaw(src) {
		if e.Code == analysis.EscapesBlockCode {
			got = append(got, fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message))
		}
	}
	want := []string{
		"18:11 Task<T> cannot escape its enclosing concurrent block",
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("got %q, want %q", got, want)
	}
}
