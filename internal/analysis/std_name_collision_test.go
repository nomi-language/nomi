package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// A user file may declare a type named after a stdlib type it does not
// import. Its identity is (declaring file, name), so std/tasks' rule that
// a spawned task is awaited and std/supervisors' boot rule, which are about the stdlib's
// `Task.spawn` and `Supervisor.new`, do not apply to its functions. Each case
// is paired with the stdlib type spelled the same way, which must still be
// rejected.

func analyzeBootScope(src string) []analysis.TypeError {
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(src))
	nodes = ast.LowerTypeBodies(nodes)
	lib := loadStd()
	fa := analysis.BuildFileWithStdlib(nodes, lib.Primitives, lib.Modules, "", nil)
	analysis.AttachStdlibProjectImpls(fa, lib.Files)
	var errs []analysis.TypeError
	errs = append(errs, analysis.BuildTypes(fa, nodes)...)
	errs = append(errs, analysis.CheckTypes(fa, nodes)...)
	errs = append(errs, analysis.CheckBootScope(fa, nodes)...)
	return errs
}

func TestConcurrentScope_UserTaskTypeSpawnIsNotTaskSpawn_OK(t *testing.T) {
	src := `struct Task
  n: Int

  fn spawn(n: Int) -> Task
    Task{n:}
  end

  fn spawn_all(t: Task) -> Int
    t.n
  end
end

fn demo() -> Int
  Task.spawn(4) |> Task.spawn_all()
end`
	errs := analyzeConcurrentRaw(src)
	if len(errs) != 0 {
		t.Fatalf("a user Task's functions are rejected: %v", errs)
	}
}

func TestConcurrentScope_StdTaskSpawnBesideNoUserTask_Errors(t *testing.T) {
	src := `import std::tasks.{Scope, Task}

fn start(scope: Scope) -> Unit
  t = Task.spawn(scope, fn -> 42)
  _ = Task.inspect(t)
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src), "Task bound to 't' is never awaited or canceled")
}

func TestBootScope_UserSupervisorNewIsNotSupervisorNew_OK(t *testing.T) {
	src := `struct Supervisor
  name: String

  fn new(name: String) -> Supervisor
    Supervisor{name:}
  end
end

fn make() -> Supervisor
  Supervisor.new("root")
end

fn demo() -> String
  make().name
end`
	if errs := analyzeBootScope(src); len(errs) != 0 {
		t.Fatalf("a user Supervisor's `new` is held to the boot rule: %v", errs)
	}
}

func TestBootScope_StdSupervisorNewOutsideBoot_Errors(t *testing.T) {
	src := `import
  std::duration.Duration
  std::supervisors.Supervisor
end

fn make_group() -> Supervisor
  Supervisor.new(shutdown_timeout: Duration.seconds(5), max_running: 4)
end

fn main()
  Unit
end`
	expectConcurrentError(t, analyzeBootScope(src), "the bound would be per call rather than per downstream")
}

// An attached test's body is a test body for the boot-only check too: its
// call of a function that creates a supervisor is the error, at the call.
func TestBootScope_AnAttachedTestCallingABootOnlyFunction_Errors(t *testing.T) {
	src := `import
  std::duration.Duration
  std::supervisors.Supervisor
end

//! _ = make_group()
//! assert 1 + 1 == 2
pub fn make_group() -> Supervisor
  Supervisor.new(shutdown_timeout: Duration.seconds(5), max_running: 4)
end`
	expectErrors(t, analyzeBootScope(src), "6:19 `make_group` creates a supervisor (`Supervisor.new` at .:9), "+
		"so it can only be called while `boot` builds the app value, in boot or in something boot calls: "+
		"a supervisor made here would be a new one every time this runs, so the bound would be per call rather than per downstream")
}
