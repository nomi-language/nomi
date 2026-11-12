package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// An `if` with no `else` whose branch is neither Unit nor a Maybe is an
// error at the branch's value, which names its type and says to write
// `Some(...)`, with a fix that wraps the value. Each case fails if the front
// end starts admitting its source.
func TestElselessIfValueIsRejected(t *testing.T) {
	const help = "`Some(...)` makes the branch's value the `if`'s, which is `None` when no branch runs"
	for _, tc := range []struct {
		name, src, message string
		line, col          int
	}{
		{
			"function result",
			"fn label(n: Int) -> Maybe<Int>\n    if n > 0 then 5\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is an `Int`. Write `Some(5)`, or add an `else`",
			2, 19,
		},
		{
			"forgotten else",
			"fn label(n: Int) -> String\n    if n > 0 then \"positive\"\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is a `String`. Write `Some(\"positive\")`, or add an `else`",
			2, 19,
		},
		{
			"an else-if chain",
			"fn label(n: Int) -> Maybe<String>\n    if n > 0 then \"a\" else if n < 0 then \"b\"\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is a `String`. Write `Some(\"a\")`, or add an `else`",
			2, 19,
		},
		{
			"statement",
			"fn label(n: Int) -> Int\n    if n > 0 then n + 1\n    n\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is an `Int`. Write `Some(n + 1)`, or add an `else`",
			2, 19,
		},
		{
			"binding",
			"fn label(n: Int) -> Maybe<Int>\n    x = if n > 0 then n\n    x\nend\n",
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is an `Int`. Write `Some(n)`, or add an `else`",
			2, 23,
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
					found = found || h == help
				}
				if !found {
					t.Fatalf("hints %q, want %q among them", e.Hints, help)
				}
				if e.Fix == nil || len(e.Fix.Edits) != 2 || e.Fix.Edits[0].Text != "Some(" || e.Fix.Edits[1].Text != ")" ||
					e.Fix.Edits[0].Start.Line != tc.line || e.Fix.Edits[0].Start.Col != tc.col {
					t.Fatalf("fix %+v, want `Some(` at %d:%d and `)` after the value", e.Fix, tc.line, tc.col)
				}
				if len(errs) != 1 {
					t.Fatalf("errors %v, want this one alone", errs)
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
