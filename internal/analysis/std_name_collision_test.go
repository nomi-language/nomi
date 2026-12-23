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
// a spawned task is awaited and its boot rule, which are about the stdlib's
// `Task.spawn` and `Owner.new`, do not apply to its functions. Each case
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
	src := `import std::tasks.{Owner, Task}

fn start(scope: Owner) -> Unit
  t = Task.spawn(scope, fn -> 42)
  _ = Task.inspect(t)
end`
	expectConcurrentError(t, analyzeConcurrentRaw(src), "Task bound to 't' is never awaited or canceled")
}

func TestBootScope_UserOwnerNewIsNotOwnerNew_OK(t *testing.T) {
	src := `struct Owner
  name: String

  fn new(name: String) -> Owner
    Owner{name:}
  end
end

fn make() -> Owner
  Owner.new("root")
end

fn demo() -> String
  make().name
end`
	if errs := analyzeBootScope(src); len(errs) != 0 {
		t.Fatalf("a user Owner's `new` is held to the boot rule: %v", errs)
	}
}

func TestBootScope_StdOwnerNewOutsideBoot_Errors(t *testing.T) {
	src := `import
  std::duration.Duration
  std::tasks.Owner
end

fn make_owner() -> Owner
  Owner.new(shutdown_timeout: Duration.seconds(5))
end

fn main()
  Unit
end`
	expectConcurrentError(t, analyzeBootScope(src), "an owner here would be a new one every time this runs, and each is kept for the life of the program")
}

// An attached test's body is a test body for the boot-only check too: its
// call of a function that creates an owner is the error, at the call.
func TestBootScope_AnAttachedTestCallingABootOnlyFunction_Errors(t *testing.T) {
	src := `import
  std::duration.Duration
  std::tasks.Owner
end

//! _ = make_owner()
//! assert 1 + 1 == 2
pub fn make_owner() -> Owner
  Owner.new(shutdown_timeout: Duration.seconds(5))
end`
	expectErrors(t, analyzeBootScope(src), "6:19 `make_owner` creates an owner (`Owner.new` at .:9), "+
		"so it can only be called while `boot` builds the app value, in boot or in something boot calls: "+
		"an owner made here would be a new one every time this runs")
}
