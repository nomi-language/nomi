package parser

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// commentTexts is the text of each comment in trivia, joined by ", ".
func commentTexts(trivia []ast.Trivia) string {
	var out []string
	for _, t := range trivia {
		if t.Kind == ast.TriviaComment {
			out = append(out, t.Text)
		}
	}
	return strings.Join(out, ", ")
}

func leadingOf(n ast.Node) string  { return commentTexts(n.(ast.HasTrivia).GetLeading()) }
func trailingOf(n ast.Node) string { return commentTexts(n.(ast.HasTrivia).GetTrailing()) }

// exprOf parses src, one expression statement, as the formatter does
// (ParseFile), and answers its expression.
func exprOf(t *testing.T, src string) ast.Node {
	t.Helper()
	nodes, _, err := ParseFile(lexer.Lex(src))
	if err != nil {
		t.Fatalf("%v\n%s", err, src)
	}
	if len(nodes) != 1 {
		t.Fatalf("want 1 statement, got %d:\n%s", len(nodes), src)
	}
	stmt, ok := nodes[0].(*ast.ExprStmt)
	if !ok {
		t.Fatalf("want an expression statement, got %T", nodes[0])
	}
	return stmt.Expr
}

// pipelineOf is the source and the stages of the pipeline n.
func pipelineOf(t *testing.T, n ast.Node) (ast.Node, []ast.Node) {
	t.Helper()
	var stages []ast.Node
	for {
		b, ok := n.(*ast.Binary)
		if !ok || b.Op != "|>" {
			if len(stages) == 0 {
				t.Fatalf("want a pipeline, got %T", n)
			}
			return n, stages
		}
		stages = append([]ast.Node{b.Right}, stages...)
		n = b.Left
	}
}

// A comment after an operand, before the operator that starts the next
// line, is the trailing comment of that operand, the operator's whole left
// side. Only before a stage of a pipeline is it the trailing comment of the
// stage before it.
func TestParse_ACommentBeforeAnOperatorFollowsItsLeftOperand(t *testing.T) {
	and := exprOf(t, "xs |> f() // c\n    and b\n").(*ast.Binary)
	pipe, ok := and.Left.(*ast.Binary)
	if and.Op != "and" || !ok || pipe.Op != "|>" {
		t.Fatalf("want `and` over a pipeline, got %s over %T", and.Op, and.Left)
	}
	if got := trailingOf(pipe); got != "// c" {
		t.Errorf("the pipeline's trailing: got %q, want %q", got, "// c")
	}
	if got := trailingOf(pipe.Right); got != "" {
		t.Errorf("the pipeline's last stage holds %q; the comment is the pipeline's", got)
	}

	eq := exprOf(t, "a + b // c\n    == d\n").(*ast.Binary)
	if got := trailingOf(eq.Left); eq.Op != "==" || got != "// c" {
		t.Errorf("the left operand of %s: got trailing %q, want %q", eq.Op, got, "// c")
	}

	is := exprOf(t, "o // c\n    is Some(_)\n").(*ast.Is)
	if got := trailingOf(is.Value); got != "// c" {
		t.Errorf("the value of `is`: got trailing %q, want %q", got, "// c")
	}

	// The pipeline's source is `a &&& b`, which the comment follows.
	source, stages := pipelineOf(t, exprOf(t, "a &&& b // c\n|> f() // d\n|> g()\n"))
	if got := trailingOf(source); got != "// c" {
		t.Errorf("the source's trailing: got %q, want %q", got, "// c")
	}
	if got := trailingOf(stages[0]); got != "// d" {
		t.Errorf("the first stage's trailing: got %q, want %q", got, "// d")
	}
}

// The `<` of a call's type arguments is no operator. A comment before it
// has no slot between the callee and them, so no operand claims it and it
// is the dangling comment of the node nearest it.
func TestParse_ACommentBeforeTypeArgumentsIsDangling(t *testing.T) {
	call, ok := exprOf(t, "f // c\n    <Int>(1)\n").(*ast.Call)
	if !ok || len(call.TypeArgs) != 1 {
		t.Fatalf("want a call with one type argument, got %T", call)
	}
	if got := trailingOf(call.Func); got != "" {
		t.Errorf("the callee holds %q as a comment before an operator", got)
	}
	if got := commentTexts(call.Func.(ast.HasDangling).GetDanglingAfter()); got != "// c" {
		t.Errorf("the callee's dangling comments: got %q, want %q", got, "// c")
	}
	// A comparison keeps the comment on its left operand.
	lt, ok := exprOf(t, "f // c\n    < g\n").(*ast.Binary)
	if !ok || lt.Op != "<" {
		t.Fatalf("want a comparison, got %T", lt)
	}
	if got := trailingOf(lt.Left); got != "// c" {
		t.Errorf("the left operand of `<`: got trailing %q, want %q", got, "// c")
	}
}
