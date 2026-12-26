package parser

import (
	"errors"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// A `dbg` whose operand holds a pipe outside any parentheses is an error at
// the `dbg`: in a pipeline `dbg` is a stage of its own. The fix keeps what
// the `dbg` showed. For a pipeline it writes `|> dbg` as the last stage,
// on a line of its own when the last stage starts one; for a pipe under
// another operator it puts the operand in parentheses.
func TestDbg_OverAPipeIsAnError(t *testing.T) {
	for _, tc := range []struct{ name, src, fixed string }{
		{"a statement",
			"fn main()\n    dbg xs |> Iter.count()\nend\n",
			"fn main()\n    xs |> Iter.count() |> dbg\nend\n"},
		{"a binding's value, with a comment after it",
			"fn main()\n    n = dbg xs |> f() |> g() // 3\nend\n",
			"fn main()\n    n = xs |> f() |> g() |> dbg // 3\nend\n"},
		{"a stacked pipeline",
			"fn main()\n    dbg [1, 2]\n    |> Iter.map(fn n -> n * 2)\n    |> Iter.to_list()\nend\n",
			"fn main()\n    [1, 2]\n    |> Iter.map(fn n -> n * 2)\n    |> Iter.to_list()\n    |> dbg\nend\n"},
		{"an ascribed pipeline",
			"fn main()\n    dbg xs |> Iter.to_list() as List<Int>\nend\n",
			"fn main()\n    xs |> Iter.to_list() as List<Int> |> dbg\nend\n"},
		{"a pipe under another operator",
			"fn main()\n    dbg not xs |> List.first() is None\nend\n",
			"fn main()\n    dbg (not xs |> List.first() is None)\nend\n"},
		{"an operand of an operator",
			"fn main()\n    n = 1 + dbg x |> f()\nend\n",
			"fn main()\n    n = 1 + (x |> f() |> dbg)\nend\n"},
		{"the branch that ends an inline if",
			"fn main()\n    n = if c then 1 else dbg x |> f()\nend\n",
			"fn main()\n    n = if c then 1 else (x |> f() |> dbg)\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, err := Parse(lexer.Lex(tc.src))
			var pe ParseError
			if err == nil || !errors.As(err, &pe) {
				t.Fatalf("Parse: %v, want a ParseError", err)
			}
			if pe.Message != dbgOverPipeMessage || len(pe.Hints) != 1 || pe.Hints[0] != dbgOverPipeHint {
				t.Fatalf("error = %q, hints %q", pe.Message, pe.Hints)
			}
			if !strings.HasPrefix(strings.Split(tc.src, "\n")[pe.Line-1][pe.Col-1:], "dbg ") {
				t.Fatalf("error at %d:%d, not at the `dbg`", pe.Line, pe.Col)
			}
			if pe.Fix == nil || pe.Fix.Title == "" {
				t.Fatalf("error carries no titled fix")
			}
			got := ApplyEdits(tc.src, pe.Fix.Edits)
			if got != tc.fixed {
				t.Fatalf("fixed source:\n%s\nwant:\n%s", got, tc.fixed)
			}
			if _, err := Parse(lexer.Lex(got)); err != nil {
				t.Fatalf("the fixed source does not parse: %v", err)
			}
		})
	}
}

// The fix of a `dbg` in front of a pipeline's head shows what the `dbg`
// showed: the pipeline it covered becomes the left operand of a `dbg`
// stage, the node whose text a `dbg` stage prints.
func TestDbg_TheFixKeepsWhatItShows(t *testing.T) {
	src := "fn main()\n    dbg xs |> f() |> g()\nend\n"
	_, err := Parse(lexer.Lex(src))
	var pe ParseError
	if !errors.As(err, &pe) || pe.Fix == nil {
		t.Fatalf("Parse: %v, want a ParseError with a fix", err)
	}
	fixed := parseExpr(t, strings.TrimSpace(strings.Split(ApplyEdits(src, pe.Fix.Edits), "\n")[1]))
	stage, ok := fixed.(*ast.Binary)
	if !ok || stage.Op != "|>" {
		t.Fatalf("the fix parses as %T, want a pipe", fixed)
	}
	if d, ok := stage.Right.(*ast.Dbg); !ok || d.Expr != nil {
		t.Fatalf("the last stage is %T, want a bare `dbg`", stage.Right)
	}
	if got := tryShape(stage.Left); got != "((xs |> f()) |> g())" {
		t.Fatalf("the `dbg` stage shows %s, want the pipeline", got)
	}
}

// A `dbg` in front of a stage is an error at the `dbg`, whatever the stage.
func TestDbg_InFrontOfAStageIsAnError(t *testing.T) {
	const want = "a `dbg` in a pipeline is a stage of its own: write it after the stage whose value you want to see, as in `|> f() |> dbg`"
	for _, src := range []string{
		"x |> dbg f()",
		"x |> dbg try f()",
		"x |> dbg f() |> g()",
		"x |> dbg then fn v -> v",
		"x |> dbg tap fn v -> v",
		"x |> assert dbg f()",
	} {
		_, err := Parse(lexer.Lex(src))
		var pe ParseError
		if err == nil || !errors.As(err, &pe) {
			t.Errorf("%s: Parse: %v, want a ParseError", src, err)
			continue
		}
		if pe.Message != want || pe.Col != strings.Index(src, "dbg")+1 {
			t.Errorf("%s: error at col %d %q, want at the `dbg`: %q", src, pe.Col, pe.Message, want)
		}
	}
}

// Parentheses say which a `dbg` shows, and a `dbg` with no pipe to reach
// across, or a `dbg` stage, parses as it did.
func TestDbg_FormsThatParse(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"(dbg x) |> f()", "((dbg x) |> f())"},
		{"dbg (x |> f())", "(dbg (x |> f()))"},
		{"x |> f() |> dbg", "((x |> f()) |> dbg)"},
		{"x |> dbg |> f()", "((x |> dbg) |> f())"},
		{"dbg a + b", "(dbg (a + b))"},
		{"dbg total", "(dbg total)"},
		{"dbg f(x |> g())", "(dbg f((x |> g())))"},
	} {
		if got := tryShape(parseExpr(t, c.src)); got != c.want {
			t.Errorf("%s parses as %s, want %s", c.src, got, c.want)
		}
	}
}
