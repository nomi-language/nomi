package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// A pipe stage is a call (pipe_stage_call.go). Each bare stage below passed
// the checker: `3 |> double` ran and `x |> Ok` was BLOCKED at run time with
// "the pipe operator". The error names the call to write and sits on the
// stage.

const pipeStageDecls = `enum Dir
  North
end

fn double(n: Int) -> Int
  n * 2
end

struct Box
  n: Int
end

impl Box
  fn make(n: Int) -> Box
    Box{n:}
  end
end

`

func TestPipeStage_BareNameIsRejected(t *testing.T) {
	for _, tc := range []struct {
		stmt string
		want string
		col  int
	}{
		{"x = 3 |> double", "a pipe stage is a call: write `double()`", 12},
		{"x = 3 |> double |> Int.to_string()", "a pipe stage is a call: write `double()`", 12},
		{"x = 3 |> Int.to_string", "a pipe stage is a call: write `Int.to_string()`", 12},
		{"x: Result<Int, String> = 3 |> Ok", "a pipe stage is a call: write `Ok()`", 33},
		{"x: Option<Int> = 3 |> Some", "a pipe stage is a call: write `Some()`", 25},
		{"x = 3 |> Box.make", "a pipe stage is a call: write `Box.make()`", 12},
		{"x = 3 |> (double)", "a pipe stage is a call: write `double()`", 12},
		{"x: Dir = 3 |> .North", "a pipe stage is a call: write the variant through its enum, as in `Enum.North()`", 17},
		{"x = 3 |> 4", "a pipe stage is a call, such as `f()`, or a keyword stage", 12},
	} {
		src := pipeStageDecls + "fn main()\n  " + tc.stmt + "\n  _ = x\nend\n"
		_, errs := checkSourceWithStdlib(src)
		found := false
		for _, e := range errs {
			if strings.HasPrefix(e.Message, tc.want) {
				found = true
				if e.Line != 20 || e.Col != tc.col {
					t.Errorf("%s: the error is at %d:%d, want 20:%d (the stage)", tc.stmt, e.Line, e.Col, tc.col)
				}
				if !strings.Contains(diagText(e), "a name without parentheses is a function reference") {
					t.Errorf("%s: the error has no hint: %s", tc.stmt, diagText(e))
				}
			}
		}
		if !found {
			expectStdlibError(t, errs, tc.want)
		}
	}
}

// The mirror: calls, `then` and keyword stages stay accepted, and a name
// passed as an argument is still a function reference.
func TestPipeStage_CallsLambdasAndKeywordsAreAccepted(t *testing.T) {
	for _, stmt := range []string{
		"x = 3 |> double()",
		"x = 3 |> double() |> Int.to_string()",
		"x: Result<Int, String> = 3 |> Ok()",
		"x = 3 |> Box.make()",
		"x = 3 |> then fn n -> n + 1",
		"x = 3 |> then fn n ->\n    n |> double()\nend",
		"x = (3, 4) |> then fn (a, b) -> a + b",
		"x = 3 |> dbg",
		"x = True |> if then 1 else 0",
		"x = 3 |> case\n    3 -> True\n    _ -> False\n  end",
		"x = Some(3) |> Option.map(fn v -> v)??",
		"x = [1, 2] |> Iter.map(double) |> Iter.to_list()",
	} {
		src := pipeStageDecls + "fn demo() -> Option<Unit>\n  " + stmt + "\n  _ = x\n  Some(Unit)\nend\n"
		_, errs := checkSourceWithStdlib(src)
		expectNoStdlibErrors(t, errs)
	}
}

// A lambda is not a stage: its body runs to the end of its expression, so
// `then` is what applies one to the piped value. The error names the `then`
// to write, sits on the lambda, and is the only error: the lambda is still
// typed against the piped value.
func TestPipeStage_LambdaIsRejected(t *testing.T) {
	for _, tc := range []struct {
		stmt string
		want string
	}{
		{"x = 3 |> fn n -> n + 1", "a lambda is not a pipe stage: write `then fn n -> ...`"},
		{"x = 3 |> (fn n -> n + 1)", "a lambda is not a pipe stage: write `then fn n -> ...`"},
		{"x = (3, 4) |> fn (a, b) -> a + b", "a lambda is not a pipe stage: write `then fn v -> ...`"},
		{"x = 3 |> fn n -> n + 1 |> double()", "a lambda is not a pipe stage: write `then fn n -> ...`"},
	} {
		src := pipeStageDecls + "fn main()\n  " + tc.stmt + "\n  _ = x\nend\n"
		_, errs := checkSourceWithStdlib(src)
		if len(errs) != 1 || errs[0].Message != tc.want {
			t.Fatalf("%s: errors = %v, want exactly %q", tc.stmt, errs, tc.want)
		}
		if !strings.Contains(diagText(errs[0]), "`then` applies a lambda to the piped value") {
			t.Errorf("%s: the error has no hint: %s", tc.stmt, diagText(errs[0]))
		}
	}
}

// A bare `if` stage's condition is the piped value, and a piped value that
// is not a Bool is reported where that value is, as an unpiped `if`'s
// condition is. `|>` binds tighter than `==`, so `0 == 1 |> if` pipes `1`.
// The error had no line or column.
func TestPipeStage_IfConditionIsReportedAtThePipedValue(t *testing.T) {
	for _, tc := range []struct {
		stmt string
		col  int
	}{
		{"x = 0 == 1 |> if then 1 else 0", 12},
		{"x = 0 == if 1 then 1 else 0", 15},
	} {
		src := pipeStageDecls + "fn main()\n  " + tc.stmt + "\n  _ = x\nend\n"
		_, errs := checkSourceWithStdlib(src)
		want := "if condition must be Bool, got Int"
		if len(errs) != 1 || errs[0].Message != want {
			t.Fatalf("%s: errors = %v, want exactly %q", tc.stmt, errs, want)
		}
		if errs[0].Line != 20 || errs[0].Col != tc.col {
			t.Errorf("%s: the error is at %d:%d, want 20:%d (the condition `1`)", tc.stmt, errs[0].Line, errs[0].Col, tc.col)
		}
	}
}

// A parenthesized `dbg expr` is the value of expr, not a stage: `5 |> (dbg 1)`
// would pipe 5 into 1. It passed the checker and stopped at run time with
// "the pipe operator". The error sits on the group and names `|> dbg`.
func TestPipeStage_GroupedDbgIsRejected(t *testing.T) {
	for _, stmt := range []string{
		"x = 5 |> (dbg 1)",
		"x = 5 |> ((dbg double))",
	} {
		src := pipeStageDecls + "fn main()\n  " + stmt + "\n  _ = x\nend\n"
		_, errs := checkSourceWithStdlib(src)
		want := "a parenthesized `dbg expr` is not a pipe stage"
		if len(errs) != 1 || !strings.HasPrefix(errs[0].Message, want) {
			t.Fatalf("%s: errors = %v, want exactly one starting %q", stmt, errs, want)
		}
		if errs[0].Line != 20 || errs[0].Col != 12 {
			t.Errorf("%s: the error is at %d:%d, want 20:12 (the group)", stmt, errs[0].Line, errs[0].Col)
		}
		if !strings.Contains(diagText(errs[0]), "write `|> dbg` to print the piped value") {
			t.Errorf("%s: the error has no hint: %s", stmt, diagText(errs[0]))
		}
	}
}

// A stage that calls an interface's method is the direct call at the
// piped value's type: `it |> Iter.to_list()` where a List<Int> is expected
// is a List<NonNegativeInt>, as `Iter.to_list(it)` is, and converts at the
// return. The stage was typed List<Int>, solved from the expected type,
// and the editor's pipe hint for it was lost.
func TestPipeStage_InterfaceMethodHasTheDirectCallsType(t *testing.T) {
	src := `fn piped(xs: List<String>) -> List<Int>
    xs |> Iter.map(String.length) |> Iter.to_list()
end

fn direct(xs: List<String>) -> List<Int>
    Iter.to_list(Iter.map(xs, String.length))
end
`
	fa, nodes, errs := checkSourceAsWrittenWithStdlib(src)
	if len(errs) != 0 {
		t.Fatalf("errors: %v", errs)
	}
	got := map[int]string{}
	for _, n := range nodes {
		ast.Inspect(n, func(x ast.Node) bool {
			switch v := x.(type) {
			case *ast.Binary:
				if v.Op == "|>" && v.Line == 2 && v.Col == 35 {
					got[2] = fa.ExprTypes[v].String()
				}
			case *ast.Call:
				if v.Line == 6 && v.Col == 17 {
					got[6] = fa.ExprTypes[v].String()
				}
			}
			return true
		})
	}
	for _, line := range []int{2, 6} {
		if got[line] != "List<NonNegativeInt>" {
			t.Errorf("line %d: the call is typed %q, want List<NonNegativeInt>", line, got[line])
		}
	}
}
