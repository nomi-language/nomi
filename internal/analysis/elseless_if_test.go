package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// An `if` with no `else` whose branch is neither Unit nor a Maybe is an
// error at the branch's value, which names its type. Where the `if`'s value
// is used, it says to write `Some(...)` and its fix wraps the value; where a
// statement drops the value, it says to write `_ = ...` and its fix does,
// in block form when the `if` is one line. In a chain that mixes a Maybe
// with a bare value, the bare branch is the error. Each case fails if the
// front end starts admitting its source, and its fixed source checks.
func TestElselessIfValueIsRejected(t *testing.T) {
	const someHelp = "`Some(...)` makes the branch's value the `if`'s, which is `None` when no branch runs"
	const dropHelp = "`_ = ...` runs the branch for its effect and drops its value"
	for _, tc := range []struct {
		name, src, message, help, fixed string
		line, col                       int
	}{
		{
			"function result",
			"fn label(n: Int) -> Maybe<Int>\n    if n > 0 then 5\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is an `Int`. Write `Some(5)`, or add an `else`",
			someHelp,
			"fn label(n: Int) -> Maybe<Int>\n    if n > 0 then Some(5)\nend\n",
			2, 19,
		},
		{
			"an else-if chain",
			"fn label(n: Int) -> Maybe<String>\n    if n > 0 then \"a\" else if n < 0 then \"b\"\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is a `String`. Write `Some(\"a\")`, or add an `else`",
			someHelp,
			"",
			2, 19,
		},
		{
			"a chain whose last branch is bare",
			"fn label(n: Int) -> Maybe<String>\n    if n > 0 then Some(\"a\") else if n < 0 then \"b\"\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is a `String`. Write `Some(\"b\")`, or add an `else`",
			someHelp,
			"fn label(n: Int) -> Maybe<String>\n    if n > 0 then Some(\"a\") else if n < 0 then Some(\"b\")\nend\n",
			2, 48,
		},
		{
			"a chain whose first branch is bare",
			"fn label(n: Int) -> Maybe<String>\n    if n > 0 then\n        \"a\"\n    else if n < 0 then\n        Some(\"b\")\n    end\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is a `String`. Write `Some(\"a\")`, or add an `else`",
			someHelp,
			"fn label(n: Int) -> Maybe<String>\n    if n > 0 then\n        Some(\"a\")\n    else if n < 0 then\n        Some(\"b\")\n    end\nend\n",
			3, 9,
		},
		{
			"binding",
			"fn label(n: Int) -> Maybe<Int>\n    x = if n > 0 then n\n    x\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is an `Int`. Write `Some(n)`, or add an `else`",
			someHelp,
			"fn label(n: Int) -> Maybe<Int>\n    x = if n > 0 then Some(n)\n    x\nend\n",
			2, 23,
		},
		{
			"statement",
			"fn label(n: Int) -> Int\n    if n > 0 then n + 1\n    n\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is an `Int`, which this statement drops. Write `_ = n + 1` in the branch, or add an `else`",
			dropHelp,
			"fn label(n: Int) -> Int\n    if n > 0 then\n        _ = n + 1\n    end\n    n\nend\n",
			2, 19,
		},
		{
			"statement in block form",
			"fn label(n: Int) -> Int\n    if n > 0 then\n        n + 1\n    end\n    n\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is an `Int`, which this statement drops. Write `_ = n + 1` in the branch, or add an `else`",
			dropHelp,
			"fn label(n: Int) -> Int\n    if n > 0 then\n        _ = n + 1\n    end\n    n\nend\n",
			3, 9,
		},
		{
			"a Unit function's end",
			"fn label(n: Int)\n    if n > 0 then n + 1\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is an `Int`, which this statement drops. Write `_ = n + 1` in the branch, or add an `else`",
			dropHelp,
			"fn label(n: Int)\n    if n > 0 then\n        _ = n + 1\n    end\nend\n",
			2, 19,
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			errs := checkWithStdlib(tc.src)
			for _, e := range errs {
				if e.Message != tc.message {
					continue
				}
				if e.Line != tc.line || e.Col != tc.col {
					t.Fatalf("at %d:%d, want %d:%d", e.Line, e.Col, tc.line, tc.col)
				}
				found := false
				for _, h := range e.Hints {
					found = found || h == tc.help
				}
				if !found {
					t.Fatalf("hints %q, want %q among them", e.Hints, tc.help)
				}
				if len(errs) != 1 {
					t.Fatalf("errors %v, want this one alone", errs)
				}
				if tc.fixed == "" {
					return
				}
				if e.Fix == nil {
					t.Fatalf("no fix, want one writing\n%s", tc.fixed)
				}
				if got := applyFix(t, tc.src, e.Fix); got != tc.fixed {
					t.Fatalf("the fix writes\n%s\nwant\n%s", got, tc.fixed)
				}
				if errs := checkWithStdlib(tc.fixed); len(errs) > 0 {
					t.Fatalf("the fixed source has errors: %v", errs)
				}
				return
			}
			t.Fatalf("the front end accepts this, or reports something else: no %q error; got %v", tc.message, errs)
		})
	}
}

// The forms an `if` with no `else` takes are accepted, with the type the
// `if` keyword's hover shows: the branches' Maybe itself, never wrapped,
// and Unit when a branch is Unit or leaves. The expected type reaches the
// branch, so a dot-variant there resolves.
func TestElselessIfTypes(t *testing.T) {
	for _, tc := range []struct {
		name, src, want string
	}{
		{"value", "fn f(c: Bool) -> Maybe<Int>\n    if c then Some(5)\nend\n", "Maybe<Int>"},
		{"else-if chain", "fn f(n: Int) -> Maybe<String>\n    if n > 0 then Some(\"a\") else if n < 0 then None\nend\n", "Maybe<String>"},
		{"chain whose first branch returns", "fn f(n: Int) -> Maybe<String>\n    if n > 0 then\n        return None\n    else if n < 0 then\n        Some(\"b\")\n    end\nend\n", "Maybe<String>"},
		{"nested", "fn f(a: Bool, b: Bool) -> Maybe<Int>\n    if a then\n        if b then Some(1)\n    end\nend\n", "Maybe<Int>"},
		{"a Maybe branch is not wrapped", "fn f(c: Bool, m: Map<String, Int>) -> Maybe<Int>\n    if c then Map.get(m, \"k\")\nend\n", "Maybe<Int>"},
		{"expected type", "fn f(c: Bool) -> Maybe<Ordering>\n    if c then Some(.Less)\nend\n", "Maybe<Ordering>"},
		{"unannotated binding", "fn f(c: Bool) -> Maybe<Int>\n    x = if c then Some(5)\n    x\nend\n", "Maybe<Int>"},
		{"pattern if", "fn f(m: Maybe<Int>) -> Maybe<Int>\n    if Some(n) = m then Some(n + 1)\nend\n", "Maybe<Int>"},
		{"returning branch", "fn f(n: Int) -> Result<Int, String>\n    if n < 0 then return Err(\"neg\")\n    Ok(n)\nend\n", "Unit"},
		{"a branch that ends in assert", "import std::assertions.AssertionFailure\n\nfn f(n: Int) -> Result<Int, AssertionFailure>\n    if n > 0 then assert n < 10\n    Ok(n)\nend\n", "Unit"},
		{"a branch that ends in dbg", "fn f(n: Int)\n    if n > 0 then dbg n\nend\n", "Unit"},
		{"Unit branch", "fn g() end\n\nfn f(c: Bool)\n    if c then g()\nend\n", "Unit"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSourceWithStdlib(tc.src)
			if len(errs) > 0 {
				t.Fatalf("the front end rejects this: %v", errs)
			}
			line := 0
			for i, l := range strings.Split(tc.src, "\n") {
				if strings.HasPrefix(strings.TrimSpace(l), "if ") || strings.Contains(l, "= if ") {
					line = i + 1
					break
				}
			}
			var got analysis.Type
			for pos, sym := range fa.References {
				if pos.Line == line && sym.ControlFlow != nil && sym.ControlFlow.Keyword == "if" {
					got = sym.ControlFlow.OutputTy
					break
				}
			}
			if got == nil || got.String() != tc.want {
				t.Fatalf("the `if` on line %d is %v, want %s", line, got, tc.want)
			}
		})
	}
}
