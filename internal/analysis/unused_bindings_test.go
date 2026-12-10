package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

func unusedBindingErrors(errs []analysis.TypeError) []analysis.TypeError {
	var out []analysis.TypeError
	for _, e := range errs {
		if e.Code == analysis.UnusedBindingCode {
			out = append(out, e)
		}
	}
	return out
}

func expectUnusedBindingContaining(t *testing.T, errs []analysis.TypeError, substr string) analysis.TypeError {
	t.Helper()
	for _, e := range unusedBindingErrors(errs) {
		if strings.Contains(diagText(e), substr) {
			return e
		}
	}
	msgs := make([]string, len(errs))
	for i, e := range errs {
		msgs[i] = e.Error()
	}
	t.Fatalf("expected unused-binding error containing %q, got %d errors:\n  %s",
		substr, len(errs), strings.Join(msgs, "\n  "))
	return analysis.TypeError{}
}

func expectNoUnusedBindings(t *testing.T, errs []analysis.TypeError) {
	t.Helper()
	for _, e := range unusedBindingErrors(errs) {
		t.Errorf("unexpected unused-binding error: %s", e.Error())
	}
}

func expectDiagnosticContaining(t *testing.T, errs []analysis.TypeError, substr string) analysis.TypeError {
	t.Helper()
	for _, e := range errs {
		if strings.Contains(diagText(e), substr) {
			return e
		}
	}
	msgs := make([]string, len(errs))
	for i, e := range errs {
		msgs[i] = e.Error()
	}
	t.Fatalf("expected diagnostic containing %q, got %d errors:\n  %s",
		substr, len(errs), strings.Join(msgs, "\n  "))
	return analysis.TypeError{}
}

func TestUnusedBinding_LocalBindingNeverRead(t *testing.T) {
	errs := buildErrsWithStdlib(t, `
fn main()
  total =
    5
    |> dbg
  Unit
end
`)
	e := expectUnusedBindingContaining(t, errs, "binding 'total' is never read")
	if e.Line != 3 {
		t.Errorf("error line: got %d, want 3", e.Line)
	}
	if e.Code != analysis.UnusedBindingCode {
		t.Errorf("code: got %q, want %q", e.Code, analysis.UnusedBindingCode)
	}
}

func TestUnusedBinding_ReadBindingIsAccepted(t *testing.T) {
	errs := buildErrsWithStdlib(t, `
fn demo() -> Int
  total = 5
  dbg total
end
`)
	expectNoUnusedBindings(t, errs)
}

func TestUnusedBinding_AssertPatternBindingNeverRead(t *testing.T) {
	errs := buildErrsWithStdlib(t, `
test "pattern binding is unused"
  assert Some(value) = Some(1)
end
`)
	expectUnusedBindingContaining(t, errs, "binding 'value' is never read")
}

func TestUnusedBinding_AssertPatternBindingReadIsAccepted(t *testing.T) {
	errs := buildErrsWithStdlib(t, `
test "pattern binding is used"
  assert Some(value) = Some(1)
  assert value == 1
end
`)
	expectNoUnusedBindings(t, errs)
}

func TestUnusedBinding_ShadowedBindingMustBeReadBeforeShadow(t *testing.T) {
	errs := buildErrsWithStdlib(t, `
fn demo() -> String
  name = "Jane"
  name = "John"
  dbg name
end
`)
	expectUnusedBindingContaining(t, errs, "binding 'name' is never read")
}

func TestUnusedBinding_SubtypeShadowingIsAccepted(t *testing.T) {
	errs := buildErrsWithStdlib(t, `
fn demo() -> String
  name = "  JANE  "
  name = String.trim(name)
  name = String.lowercase(name)
  dbg name
end
`)
	expectNoUnusedBindings(t, errs)
}

func TestUnusedBinding_WildcardPatternIsIgnored(t *testing.T) {
	errs := buildErrsWithStdlib(t, `
fn main()
  (_, value) = (1, 2)
  dbg value
end
`)
	expectNoUnusedBindings(t, errs)
}

func TestUnusedBinding_DiscardBindingDoesNotEnterScope(t *testing.T) {
	_, errs := checkSourceWithStdlib(`
fn demo() -> Int
  _total = 5
  _total
end
`)
	expectDiagnosticContaining(t, errs, "undefined variable '_total'")
}

func TestUnusedBinding_ShortDiscardBindingDoesNotEnterScope(t *testing.T) {
	errs := buildErrsWithStdlib(t, `
fn main()
  _ = 5
end
`)
	expectNoUnusedBindings(t, errs)
}

func TestUnusedBinding_DiscardParameterDoesNotEnterScope(t *testing.T) {
	_, errs := checkSourceWithStdlib(`
fn ignore(_value: Int) -> Int
  _value
end
`)
	expectDiagnosticContaining(t, errs, "undefined variable '_value'")
}

func TestUnusedBinding_DoubleUnderscoreBindingEntersScope(t *testing.T) {
	errs := buildErrsWithStdlib(t, `
fn demo() -> Int
  __internal = 5
  __internal
end
`)
	expectNoUnusedBindings(t, errs)
}

func TestUnusedBinding_MapPatternKeyReadsBinding(t *testing.T) {
	errs := buildErrsWithStdlib(t, `
fn demo() -> String
  base = 1
  numbers = {2 => "computed"}
  case numbers
    {base + 1 => value} -> value
    _ -> "?"
  end
end
`)
	expectNoUnusedBindings(t, errs)
}

// A name a destructured parameter binds is a parameter, reported with a
// parameter's message and hint, in a lambda, a fn and an interface method.
func TestUnusedBinding_DestructuredParameterNeverRead(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"lambda tuple", `
fn main()
  _ = Iter.map([("a", 1)], fn (word, count) -> count) |> Iter.to_list()
end
`, "parameter 'word' is never read"},
		{"lambda struct", `
struct P
  x: Int
  y: Int
end
fn main()
  _ = Iter.map([P{x: 1, y: 2}], fn {x:, y:} -> x) |> Iter.to_list()
end
`, "parameter 'y' is never read"},
		{"fn tuple", `
fn first((a, b): (Int, Int)) -> Int
  a
end
fn main()
  _ = first((1, 2))
end
`, "parameter 'b' is never read"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			e := expectUnusedBindingContaining(t, buildErrsWithStdlib(t, tc.src), tc.want)
			if !strings.Contains(diagText(e), "read it in the body, or prefix it with '_' if the function does not need it") {
				t.Errorf("hint: got %q, want the parameter hint", diagText(e))
			}
		})
	}
}

// A name a `case` arm, an `else` arm or an `if` condition binds is a local
// binding.
func TestUnusedBinding_ArmPatternBindingNeverRead(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"case arm", `
fn f(m: Option<Int>) -> Int
  case m
    Some(v) -> 1
    None -> 0
  end
end
`, "binding 'v' is never read"},
		{"case arm list rest", `
fn f(xs: List<Int>) -> Int
  case xs
    [x, ..rest] -> x
    [] -> 0
  end
end
`, "binding 'rest' is never read"},
		{"else arm", `
fn f(r: Result<Int, String>) -> Int
  Ok(n) = r else
    Err(e) -> 0
  end
  n
end
`, "binding 'e' is never read"},
		{"if condition", `
fn f(m: Option<Int>) -> Int
  if Some(v) = m then
    1
  else
    0
  end
end
`, "binding 'v' is never read"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			e := expectUnusedBindingContaining(t, buildErrsWithStdlib(t, tc.src), tc.want)
			if !strings.Contains(diagText(e), "prefix it with '_'") {
				t.Errorf("hint: got %q, want the binding hint", diagText(e))
			}
		})
	}
}

// The discard spellings, a guard that reads the name, and an arm left as a
// `todo` (as the editor's fill-arms action writes it) report nothing.
func TestUnusedBinding_PatternBindingAcceptedForms(t *testing.T) {
	errs := buildErrsWithStdlib(t, `
struct P
  x: Int
  y: Int
end
fn f(m: Option<Int>, xs: List<Int>, p: (Int, Int)) -> Int
  _ = Iter.map([("a", 1)], fn (_word, count) -> count) |> Iter.to_list()
  _ = Iter.map([P{x: 1, y: 2}], fn {x:} -> x) |> Iter.to_list()
  _ = case xs
    [_, .._rest] -> 1
    [] -> 0
  end
  _ = case p
    (a, b) when a > b -> 1
    _ -> 0
  end
  case m
    Some(v) -> todo
    None -> 0
  end
end
`)
	expectNoUnusedBindings(t, errs)
}

// An `if n = 1` written for `if n == 1` reports only the checker's error,
// whose help says to write `==`: neither the parameter it hides nor the name
// the pattern binds is reported as unread first.
func TestUnusedBindings_AComparisonWrittenAsAPatternReportsOnlyItsHelp(t *testing.T) {
	nodes, _ := parser.ParseWithRecovery(lexer.Lex("fn f?(n: Int) -> Bool\n    if n = 1 then True else False\nend\n"))
	nodes = ast.LowerTypeBodies(nodes)
	lib := loadStd()
	fa, _, _ := analysis.BuildProjectWithCache(nodes, lib.Primitives, lib.Modules, lib.Files, t.TempDir(), nil)
	errs := append(fa.TypeErrors, analysis.CheckTypes(fa, nodes)...)
	expectNoUnusedBindings(t, errs)
	var found bool
	for _, e := range errs {
		if strings.Contains(diagText(e), "write `if n == ...`") {
			found = true
		}
	}
	if !found {
		t.Fatalf("the checker no longer says to write `if n == ...`: %v", errs)
	}
}
