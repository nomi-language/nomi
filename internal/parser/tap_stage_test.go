package parser

import (
	"errors"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// A `tap` stage is its own node, and its lambda's bare body ends at the next
// `|>` of its pipeline, as a `then` lambda's does.
func TestTap_BodyEndsAtTheNextPipe(t *testing.T) {
	_, stages := pipeStages(t, parseExpr(t, "xs |> tap fn v -> io.print(v) |> f()"))
	if len(stages) != 2 {
		t.Fatalf("got %d stages, want 2", len(stages))
	}
	tap, ok := stages[0].(*ast.Tap)
	if !ok {
		t.Fatalf("stage 1 is %T, want *ast.Tap", stages[0])
	}
	if tap.Line != 1 || tap.Col != 7 || tap.Lambda.Col != 11 {
		t.Errorf("tap at %d:%d, lambda at col %d", tap.Line, tap.Col, tap.Lambda.Col)
	}
	if c, ok := lambdaBody(t, tap.Lambda).(*ast.Call); !ok || len(c.Args) != 1 {
		t.Errorf("tap body is %#v, want `io.print(v)`", lambdaBody(t, tap.Lambda))
	}
	if _, ok := stages[1].(*ast.Call); !ok {
		t.Errorf("stage 2 is %T, want *ast.Call", stages[1])
	}
}

// Braces keep a pipe inside a `tap` lambda.
func TestTap_BracedBodyHoldsAPipe(t *testing.T) {
	_, stages := pipeStages(t, parseExpr(t, "xs |> tap fn v ->\n    v |> io.print()\nend |> dbg"))
	if len(stages) != 2 {
		t.Fatalf("got %d stages, want 2", len(stages))
	}
	tap := stages[0].(*ast.Tap)
	if b, ok := lambdaBody(t, tap.Lambda).(*ast.Binary); !ok || b.Op != "|>" {
		t.Errorf("tap body is %#v, want a pipe", lambdaBody(t, tap.Lambda))
	}
}

func TestTap_Errors(t *testing.T) {
	for src, want := range map[string]string{
		"x = tap fn v -> v":            "`tap` is a pipe stage: write `value |> tap fn v -> ...`",
		"tap = 1":                      "`tap` is a keyword (a pipe stage run for its effect), so it can't name a binding",
		"x = 5 |> tap":                 "`tap` takes a function: write `tap f`, `tap fn v -> ...` or `tap &f(&1)`",
		"x = 5 |> tap 42":              "`tap` takes a function: write `tap f`, `tap fn v -> ...` or `tap &f(&1)`",
		"x = 5 |> try tap f":           "`tap` passes its input on unchanged, so there is no result for `try` to propagate",
		"x = 5 |> must tap fn v -> v":  "`tap` passes its input on unchanged, so there is no result for `must` to unwrap",
		"x = 5 |> dbg tap fn v -> v":   "a `dbg` in a pipeline is a stage of its own: write it after the stage whose value you want to see, as in `|> f() |> dbg`",
		"x = 5 |> if tap fn v -> v {}": "`tap` is a pipe stage",
	} {
		if err := parseError(t, src); !strings.Contains(err.Error(), want) {
			t.Errorf("%s: error %q, want it to contain %q", src, err, want)
		}
	}
}

// `tap f` names the function the stage runs: a plain name, a qualified one,
// or a type's function. The stages after it stay in the pipeline.
func TestTap_FunctionByName(t *testing.T) {
	for src, want := range map[string]string{
		"xs |> tap log_it |> f()":   "log_it",
		"xs |> tap io.print |> f()": "io.print",
		"xs |> tap Log.info |> f()": "Log.info",
		"xs |> tap a.b.c |> f()":    "a.b.c",
	} {
		_, stages := pipeStages(t, parseExpr(t, src))
		if len(stages) != 2 {
			t.Fatalf("%s: got %d stages, want 2", src, len(stages))
		}
		tap, ok := stages[0].(*ast.Tap)
		if !ok {
			t.Fatalf("%s: stage 1 is %T, want *ast.Tap", src, stages[0])
		}
		if tap.Lambda != nil || tap.Capture != nil {
			t.Errorf("%s: tap holds a lambda or a capture", src)
		}
		if got, _ := pipeStageFuncName(tap.Name); got != want || tap.Fn() != tap.Name {
			t.Errorf("%s: name %q, want %q", src, got, want)
		}
		if _, ok := stages[1].(*ast.Call); !ok {
			t.Errorf("%s: stage 2 is %T, want *ast.Call", src, stages[1])
		}
	}
}

// A function's name may stand in parentheses, as `nomi fmt` writes the name
// `concurrent`, which ending its line would open a concurrent block. The
// stage holds the name inside them, as `tap concurrent` does. Parentheses
// hold only a name: a lambda, a capture or a call in them is refused as
// anything else that is no name is.
func TestTap_FunctionNameInParentheses(t *testing.T) {
	for src, want := range map[string]string{
		"xs |> tap (concurrent) |> f()": "concurrent",
		"xs |> tap ((log_it)) |> f()":   "log_it",
		"xs |> tap (io.print) |> f()":   "io.print",
		"xs |> tap (concurrent).log":    "concurrent.log",
	} {
		_, stages := pipeStages(t, parseExpr(t, src))
		tap, ok := stages[0].(*ast.Tap)
		if !ok {
			t.Fatalf("%s: stage 1 is %T, want *ast.Tap", src, stages[0])
		}
		if _, grouped := tap.Name.(*ast.GroupedExpr); grouped || tap.Lambda != nil || tap.Capture != nil {
			t.Errorf("%s: tap holds %#v, want the name", src, tap.Fn())
		}
		if got, _ := pipeStageFuncName(tap.Name); got != want {
			t.Errorf("%s: name %q, want %q", src, got, want)
		}
	}
	// Before `;` the bare name is the name, as in parentheses. Ending its
	// line it opens a concurrent block, which `tap` does not take; the
	// parentheses are the spelling that holds on a line of its own.
	_, stages := pipeStages(t, parseExpr(t, "xs |> tap concurrent"))
	if id, ok := stages[0].(*ast.Tap).Name.(*ast.Ident); !ok || id.Name != "concurrent" {
		t.Errorf("`tap concurrent` holds %#v", stages[0].(*ast.Tap).Fn())
	}
	if _, errs := ParseAll(lexer.Lex("x = 5 |> tap concurrent; 1\ny = 5 |> tap (concurrent)\n")); len(errs) != 0 {
		t.Errorf("errors %v", errs)
	}
	if _, errs := ParseAll(lexer.Lex("x = 5 |> tap concurrent\n")); len(errs) == 0 || !strings.Contains(errs[0].Message, "`tap` takes a function") {
		t.Errorf("`tap concurrent` ending its line: errors %v", errs)
	}
	for _, src := range []string{
		"x = 5 |> tap (1)",
		"x = 5 |> tap (f)(1)",
		"x = 5 |> tap (fn v -> v)",
		"x = 5 |> tap (&f(&1))",
	} {
		if err := parseError(t, src); !strings.Contains(err.Error(), "`tap` takes a function") {
			t.Errorf("%s: error %q", src, err)
		}
	}
}

// A call after `tap` is no function name; the help names the stage that
// passes the value to it.
func TestTap_CallIsNoName(t *testing.T) {
	var pe ParseError
	err := parseError(t, "x = 5 |> tap io.print(1)")
	if !errors.As(err, &pe) {
		t.Fatalf("error %v is no ParseError", err)
	}
	if want := "`tap` takes a function: write `tap f`, `tap fn v -> ...` or `tap &f(&1)`"; pe.Message != want {
		t.Errorf("message %q, want %q", pe.Message, want)
	}
	if want := "write `tap io.print` to call it with the piped value, or a capture such as `tap &io.print(&1, ...)` to pass more arguments"; len(pe.Hints) != 1 || pe.Hints[0] != want {
		t.Errorf("hints %q, want %q", pe.Hints, want)
	}
}

// A bad `tap` or `then` operand is one error: recovery skips to the end of
// the brackets and bodies the statement opened and then the statement, so
// the `end` that closes the function is not reported as unexpected.
func TestTap_BadOperandDoesNotCascade(t *testing.T) {
	src := "fn main()\n  x = case 5\n    n -> n |> tap 1\n  end\n  y = [1] |> Iter.map(fn v ->\n    v |> then 2\n  end)\n  io.print(x)\nend\n"
	_, errs := ParseAll(lexer.Lex(src))
	if len(errs) != 2 {
		t.Fatalf("got %d errors, want 2: %v", len(errs), errs)
	}
	if errs[0].Line != 3 || !strings.Contains(errs[0].Message, "`tap` takes a function") {
		t.Errorf("first error %v", errs[0])
	}
	if errs[1].Line != 6 || !strings.Contains(errs[1].Message, "`then` takes a lambda or a capture") {
		t.Errorf("second error %v", errs[1])
	}
}
