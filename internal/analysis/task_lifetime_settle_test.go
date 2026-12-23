package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// settleFixture binds a single handle `t` and a list of handles `hs` in one
// concurrent block, settles `t` unless USE does, and runs USE.
const settleFixture = `struct Box
  n: Int

  fn cancel<T>(task: Task<T>) -> Unit
    Task.cancel(task)
  end
end
fn job(n: Int) -> Result<Int, String>
  Ok(n)
end
fn wait_for(task: Task<Int>) -> Int
  Task.await(task)
end
test "settle"
  concurrent scope
    t = Task.spawn(scope, fn -> 42)
    hs = [1, 2] |> Iter.map(fn n -> Task.spawn(scope, fn -> job(n))) |> Iter.to_list()
    USE
  end
  assert True
end`

// notSettled answers the Rule 2 errors in errs, by the binding they name.
func notSettled(errs []analysis.TypeError) map[string]analysis.TypeError {
	out := map[string]analysis.TypeError{}
	for _, e := range errs {
		if e.Code == analysis.TaskNotSettledCode && len(e.Args) == 1 {
			out[e.Args[0]] = e
		}
	}
	return out
}

// Each settling position settles the handles it names. The control, the
// same block with a use that settles nothing, reports both, so the block
// is known to be checked.
func TestTaskLifetime_SettlingPositions_OK(t *testing.T) {
	for _, tc := range []struct{ name, use string }{
		{"await, and await mapped over the list", "_ = Task.await(t)\n    _ = hs |> Iter.map(Task.await) |> Iter.to_list()"},
		{"outcome, and outcome mapped over the list", "_ = Task.outcome(t)\n    _ = Iter.map(hs, Task.outcome) |> Iter.to_list()"},
		{"cancel, and a settling function as an argument", "Task.cancel(t)\n    Iter.each(hs, Task.cancel)"},
		{"a handle inside an argument", "_ = Iter.map([t], Task.await) |> Iter.to_list()\n    Iter.each(Iter.to_list(hs), Task.cancel)"},
		{"a lambda that settles its parameter", "Task.cancel(t)\n    Iter.each(hs, fn h -> Task.cancel(h))"},
		{"a lambda over a destructured parameter", "Task.cancel(t)\n    Iter.each(Iter.with_index(hs), fn (_, h) -> Task.cancel(h))"},
		{"a capture", "Task.cancel(t)\n    Iter.each(hs, Task.cancel)"},
		{"a pipe into a settling call", "_ = t |> Task.await()\n    Iter.each(hs, fn h -> _ = h |> Task.outcome())"},
		{"a pipe into a call with a settling argument", "Task.cancel(t)\n    hs |> Iter.each(Task.cancel)"},
		{"a pipe chain", "Task.cancel(t)\n    hs |> Iter.filter(fn _ -> True) |> Iter.each(Task.cancel)"},
		{"a nested concurrent block", "concurrent _inner\n      _ = Task.await(t)\n      Iter.each(hs, Task.cancel)\n    end"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			errs := analyzeConcurrent(strings.ReplaceAll(settleFixture, "USE", tc.use))
			if got := notSettled(errs); len(got) != 0 {
				t.Fatalf("settled handles reported: %v", got)
			}
			control := notSettled(analyzeConcurrent(strings.ReplaceAll(settleFixture, "USE", "_ = 0")))
			if _, ok := control["t"]; !ok {
				t.Fatalf("the control does not report t: %v", control)
			}
			if _, ok := control["hs"]; !ok {
				t.Fatalf("the control does not report hs: %v", control)
			}
		})
	}
}

// No other use settles a handle, and the error says what the block did
// with it.
func TestTaskLifetime_OtherUses_Errors(t *testing.T) {
	for _, tc := range []struct{ name, use, handle, says string }{
		{"Task.inspect", "_ = Task.inspect(t)\n    Iter.each(hs, Task.cancel)", "t",
			"Task bound to 't' is never awaited or canceled: line 20 passes it to `Task.inspect`"},
		{"a pipe into Task.inspect", "_ = t |> Task.inspect()\n    Iter.each(hs, Task.cancel)", "t",
			"line 20 passes it to `Task.inspect`"},
		{"counting a list", "Task.cancel(t)\n    _ = Iter.count(hs)", "hs",
			"Tasks bound to 'hs' are never awaited or canceled: line 21 passes them to `Iter.count`"},
		{"copying into a list", "_u = [t]\n    Iter.each(hs, Task.cancel)", "t",
			"line 20 copies it to `_u`"},
		{"copying to a name", "_x = t\n    Iter.each(hs, Task.cancel)", "t",
			"line 20 copies it to `_x`"},
		{"discarding", "_ = t\n    Iter.each(hs, Task.cancel)", "t",
			"line 20 discards it with `_ =`"},
		{"a function the program declares", "_ = wait_for(t)\n    Iter.each(hs, Task.cancel)", "t",
			"line 20 passes it to `wait_for`"},
		{"a program's own function named cancel", "Box.cancel(t)\n    Iter.each(hs, Task.cancel)", "t",
			"line 20 passes it to `Box.cancel`"},
		{"a lambda that settles something other than its parameter", "Task.cancel(t)\n    Iter.each(hs, fn _ -> Task.cancel(t))", "hs",
			"line 21 passes them to `Iter.each`"},
		{"never used", "Task.cancel(t)", "hs",
			"Tasks bound to 'hs' are never awaited or canceled; pass them to `Iter.map(Task.await)`, or each to `Task.await`, `Task.outcome` or `Task.cancel`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			errs := analyzeConcurrent(strings.ReplaceAll(settleFixture, "USE", tc.use))
			got := notSettled(errs)
			e, ok := got[tc.handle]
			if !ok {
				t.Fatalf("%s is not reported; errors: %v", tc.handle, errs)
			}
			if len(got) != 1 {
				t.Errorf("want only %s reported, got %v", tc.handle, got)
			}
			if !strings.Contains(e.Message, tc.says) {
				t.Errorf("message %q does not contain %q", e.Message, tc.says)
			}
			if !strings.Contains(e.Message, "`Task.await`, `Task.outcome` or `Task.cancel`") {
				t.Errorf("message %q does not name the settling functions", e.Message)
			}
		})
	}
}

// The checker knows a Unit task needs no handle only where its owner is
// read from an app field, which `boot` made. A handle is held to Rule 2 on
// an owner in a parameter or a name, which may be a block's, and on any
// owner when the task returns a value, which nobody would read.
func TestTaskSettle_AnOwnerThatIsNoAppFieldOrATaskOfAValueIsSettled(t *testing.T) {
	for _, c := range []struct{ name, owner, body string }{
		{"a parameter", "owner", "Unit"},
		{"a name bound to an app field", "kept", "Unit"},
		{"an actor's owner", "Actor.as_owner(App.count)", "Unit"},
		{"a value on an app field", "App.work", "Err(1)"},
	} {
		t.Run(c.name, func(t *testing.T) {
			src := ownedApp + `
fn start(owner: Owner) -> String
  kept = App.work
  _ = Task.spawn(kept, fn -> Unit)
  _ = Task.spawn(owner, fn -> Unit)
  s = Task.spawn(` + c.owner + `, fn -> ` + c.body + `)
  Task.inspect(s)
end`
			if _, ok := notSettled(checkOwnedApp(src))["s"]; !ok {
				t.Errorf("the unsettled handle is not reported")
			}
		})
	}
}

// ownedApp declares an app with an owner and an actor.
const ownedApp = `import
  std::actors.Actor
  std::tasks.{Owner, Task}
end

pub struct App
  work:  Owner
  count: Actor<Int>
end

fn boot() -> Result<App, String>
  work = Owner.new()
  Ok(App{work:, count: Actor.new(work, 0)})
end

fn main()
  Unit
end
`

// checkOwnedApp is the errors of src, a program with an app, with those of
// the task lifetime rules.
func checkOwnedApp(src string) []analysis.TypeError {
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(src))
	nodes = ast.LowerTypeBodies(nodes)
	lib := loadStd()
	fa := analysis.BuildProject(nodes, lib.Primitives, lib.Modules, lib.Files, "", nil)
	errs := analysis.CheckTypes(fa, nodes)
	return append(errs, analysis.CheckTaskLifetime(fa, nodes)...)
}

// A task of a Unit body on an app field's owner is not held to Rule 2,
// whether the owner is written as the first argument, by name or before a
// pipe: its handle needs no use.
func TestTaskLifetime_ATaskOnAnAppFieldsOwnerNeedsNoSettling_OK(t *testing.T) {
	src := ownedApp + `
fn start() -> Int
  concurrent scope
    s = Task.spawn(App.work, fn -> Unit)
    _ = Task.inspect(s)
    named = Task.spawn(body: fn -> Unit, owner: App.work)
    _ = Task.inspect(named)
    piped = App.work |> Task.spawn(fn -> Unit)
    _ = Task.inspect(piped)
    t = Task.spawn(scope, fn -> 42)
    0
  end
end`
	got := notSettled(checkOwnedApp(src))
	for _, name := range []string{"s", "named", "piped"} {
		if _, ok := got[name]; ok {
			t.Errorf("the task %s on the app's owner is reported: %v", name, got)
		}
	}
	if _, ok := got["t"]; !ok {
		t.Errorf("the block's own task is not reported: %v", got)
	}
}
