package parser

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// tryShape renders n with every operation parenthesized and parentheses
// dropped, but those around a pipe stage, which change what the stage
// calls (`x |> (f())`), written `[...]`. A `try` stage is `?`.
func tryShape(n ast.Node) string {
	switch v := n.(type) {
	case *ast.GroupedExpr:
		return tryShape(v.Expr)
	case *ast.TryOp:
		if v.Expr == nil {
			return "?"
		}
		return "(try " + tryShape(v.Expr) + ")"
	case *ast.Unwrap:
		return "(must " + tryShape(v.Expr) + ")"
	case *ast.Unary:
		return "(" + v.Op + " " + tryShape(v.Right) + ")"
	case *ast.Binary:
		right := tryShape(v.Right)
		if v.Op == "|>" {
			right = stageShape(v.Right)
		}
		return "(" + tryShape(v.Left) + " " + v.Op + " " + right + ")"
	case *ast.Call:
		var args []string
		for _, a := range v.Args {
			args = append(args, tryShape(a))
		}
		return tryShape(v.Func) + "(" + strings.Join(args, ", ") + ")"
	case *ast.FieldAccess:
		return tryShape(v.Object) + "." + v.Field.Name
	case *ast.Capture:
		return "&" + tryShape(v.Body)
	case *ast.Placeholder:
		return fmt.Sprintf("&%d", v.N)
	case *ast.PlaceholderParam:
		return fmt.Sprintf("&%d", v.N)
	case *ast.Dbg:
		if v.Expr == nil {
			return "dbg"
		}
		return "(dbg " + tryShape(v.Expr) + ")"
	case *ast.Ident:
		return v.Name
	case *ast.TypeIdent:
		return v.Name
	case *ast.IntLit:
		return fmt.Sprint(v.Value)
	}
	return fmt.Sprintf("%T", n)
}

// stageShape is tryShape of a pipe stage, whose parentheses, under any
// `must`, it keeps.
func stageShape(n ast.Node) string {
	switch v := n.(type) {
	case *ast.GroupedExpr:
		return "[" + tryShape(v.Expr) + "]"
	case *ast.Unwrap:
		return "(must " + stageShape(v.Expr) + ")"
	}
	return tryShape(n)
}

// `try` and `must` are prefixes that bind as prefix `-` does: the operand
// is one postfix expression, with the calls and field reads after it, and
// every binary operator stays outside it.
func TestTryMust_BindLikePrefixMinus(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"try parse(text)", "(try parse(text))"},
		{"must Iter.first(xs)", "(must Iter.first(xs))"},
		{"try acc", "(try acc)"},
		{"try found?", "(try found?)"},
		{"try a() + b()", "((try a()) + b())"},
		{"a() + try b()", "(a() + (try b()))"},
		{"try load().name", "(try load().name)"},
		{"(try load()).name", "(try load()).name"},
		{"(try handler)(x)", "(try handler)(x)"},
		{"try x |> f()", "((try x) |> f())"},
		{"not try ok()", "(not (try ok()))"},
		{"-must n()", "(- (must n()))"},
		{"must try f()", "(must (try f()))"},
		{"try (a |> f())", "(try (a |> f()))"},
		{"must x == y", "((must x) == y)"},
		{"&try parse(&1)", "&(try parse(&1))"},
	} {
		if got := tryShape(parseExpr(t, c.src)); got != c.want {
			t.Errorf("%s parses as %s, want %s", c.src, got, c.want)
		}
	}
}

// In a pipe the keyword goes in front of the stage and acts on the stage's
// result: `|> try f()` is the stage `f()` and then a `try` stage, a TryOp
// with no operand, and `|> must f()` is the Unwrap over the stage. A `then`,
// `case` or `if` stage takes the keyword the same way. A stage in
// parentheses is the same stage with or without a keyword in front: the
// piped value goes to the parenthesized expression, which the checker
// rejects as it rejects any stage that is not a call.
func TestTryMust_InAPipeActOnTheStage(t *testing.T) {
	for _, c := range []struct{ src, want string }{
		{"text |> try parse() |> connect(timeout)", "(((text |> parse()) |> ?) |> connect(timeout))"},
		{"text |> must parse() |> connect(timeout)", "((text |> (must parse())) |> connect(timeout))"},
		{"text |> try Json.decode<User>()", "((text |> Json.decode()) |> ?)"},
		{"x |> (make())", "(x |> [make()])"},
		{"x |> try (make())", "((x |> [make()]) |> ?)"},
		{"x |> try ((make()))", "((x |> [make()]) |> ?)"},
		{"x |> must (make())", "(x |> (must [make()]))"},
		{"xs |> not must Iter.empty?()", "(xs |> (not (must Iter.empty?())))"},
		{"x |> try f() |> dbg", "(((x |> f()) |> ?) |> dbg)"},
		{"x |> try then fn v -> parse(v)", "((x |> *ast.Then) |> ?)"},
		{"x |> must then fn v -> parse(v) |> g()", "((x |> (must *ast.Then)) |> g())"},
		{"x |> try case\n    _ -> parse(x)\nend", "((x |> *ast.Case) |> ?)"},
		{"x |> must case f()\n    _ -> a\nend", "((x |> f()) |> (must *ast.Case))"},
		{"x |> must if then a else b", "(x |> (must *ast.If))"},
		{"x |> try if f() then a else b", "(((x |> f()) |> *ast.If) |> ?)"},
	} {
		if got := tryShape(parseExpr(t, c.src)); got != c.want {
			t.Errorf("%s parses as %s, want %s", c.src, got, c.want)
		}
	}
}

// A node read from a keyword is at the keyword, where a diagnostic about
// the operator points.
func TestTryMust_TheNodesAreAtTheKeywords(t *testing.T) {
	nodes := parse(t, "a = try parse(text)\nb = must first(xs)\nc = text |> try parse()\nd = text |> must parse()\n")
	value := func(i int) ast.Node { return nodes[i].(*ast.Binding).Value }
	if try := value(0).(*ast.TryOp); try.Line != 1 || try.Col != 5 {
		t.Errorf("try is at %d:%d, want 1:5", try.Line, try.Col)
	}
	if must := value(1).(*ast.Unwrap); must.Line != 2 || must.Col != 5 {
		t.Errorf("must is at %d:%d, want 2:5", must.Line, must.Col)
	}
	if try := value(2).(*ast.Binary).Right.(*ast.TryOp); try.Line != 3 || try.Col != 13 || try.Span.EndCol != 16 {
		t.Errorf("the try stage is at %d:%d to col %d, want 3:13 to col 16", try.Line, try.Col, try.Span.EndCol)
	}
	if must := value(3).(*ast.Binary).Right.(*ast.Unwrap); must.Line != 4 || must.Col != 13 {
		t.Errorf("the must stage is at %d:%d, want 4:13", must.Line, must.Col)
	}
}

// A `try` or `must` stage with no call after it is an error that says the
// keyword goes in front of the stage that can fail.
func TestTryMust_ABareStageIsAnError(t *testing.T) {
	for _, c := range []struct{ src, word string }{
		{"x |> try", "try"},
		{"x |> must", "must"},
		{"x |> try |> parse()", "try"},
		{"x |> must |> parse()", "must"},
		{"x |> try\n    |> parse()", "try"},
		{"x |> try 1", "try"},
		{"x |> try parse() + 1", "try"},
	} {
		err := parseError(t, c.src)
		want := fmt.Sprintf("`%s` goes in front of the stage that can fail, a call: `|> %s parse()`", c.word, c.word)
		if !strings.Contains(err.Error(), want) || !strings.HasPrefix(err.Error(), "line 1, col 6:") {
			t.Errorf("%q: got %v, want %q at line 1, col 6", c.src, err, want)
		}
	}
}

// A `try` or `must` with no operand after it is an error.
func TestTryMust_NeedAnOperand(t *testing.T) {
	for _, word := range []string{"try", "must"} {
		err := parseError(t, "x = "+word+"\n")
		want := fmt.Sprintf("`%s` needs an operand after it: `%s parse(text)`", word, word)
		if !strings.Contains(err.Error(), want) {
			t.Errorf("%s: got %v, want %q", word, err, want)
		}
	}
}

// `try` and `must` are reserved: neither names anything.
func TestTryMust_NameNothing(t *testing.T) {
	for _, word := range []string{"try", "must"} {
		err := parseError(t, "fn "+word+"(x: Int) -> Int\n    x\nend\n")
		if want := "`" + word + "` is a keyword"; !strings.Contains(err.Error(), want) {
			t.Errorf("fn %s: got %v, want %q", word, err, want)
		}
	}
}
