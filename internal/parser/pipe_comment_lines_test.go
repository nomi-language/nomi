package parser

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// Comment lines between an expression and the `|>` stage that continues it
// are the stage's leading comments, however many there are and whether or
// not the line above them ends in a comment of its own, which stays the
// trailing comment of what it follows.
func TestParse_CommentLinesBeforeAPipeStage(t *testing.T) {
	source, stages := pipelineOf(t, exprOf(t, "x // a\n// b\n// c\n|> f() // d\n// e\n|> g()\n"))
	if len(stages) != 2 {
		t.Fatalf("want 2 stages, got %d", len(stages))
	}
	for _, c := range []struct{ what, got, want string }{
		{"the source's trailing", trailingOf(source), "// a"},
		{"the first stage's leading", leadingOf(stages[0]), "// b, // c"},
		{"the first stage's trailing", trailingOf(stages[0]), "// d"},
		{"the second stage's leading", leadingOf(stages[1]), "// e"},
		{"the second stage's trailing", trailingOf(stages[1]), ""},
	} {
		if c.got != c.want {
			t.Errorf("%s: got %q, want %q", c.what, c.got, c.want)
		}
	}
}

// A piped `subtests` stage reads its comment lines the same way.
func TestParse_CommentLinesBeforeASubtestsStage(t *testing.T) {
	src := "test \"t\"\n    rows // a\n    // b\n    // c\n    |> subtests n\n        assert n > 0\n    end\nend\n"
	nodes, err := Parse(lexer.Lex(src))
	if err != nil {
		t.Fatal(err)
	}
	st, ok := nodes[0].(*ast.TestDecl).Body.Stmts[0].(*ast.Subtests)
	if !ok || !st.Piped {
		t.Fatalf("want a piped subtests, got %T", nodes[0].(*ast.TestDecl).Body.Stmts[0])
	}
	if got := commentTexts(st.StageLeading); got != "// b, // c" {
		t.Errorf("the stage's leading: got %q, want %q", got, "// b, // c")
	}
	if got := trailingOf(st.Rows); got != "// a" {
		t.Errorf("the rows' trailing: got %q, want %q", got, "// a")
	}
}

// Comment lines continue an expression only into a `|>` stage, and only
// with no blank line above them: anything else on the next line of code is
// a statement of its own.
func TestParse_CommentLinesContinueOnlyIntoAStage(t *testing.T) {
	nodes, err := Parse(lexer.Lex("x // a\n// b\n(y)\n"))
	if err != nil {
		t.Fatal(err)
	}
	if len(nodes) != 2 {
		t.Errorf("`x`, a comment line and `(y)`: got %d statements, want 2", len(nodes))
	}
	for _, src := range []string{
		"x // a\n\n// b\n|> f()\n",
		"x\n\n// a\n// b\n|> f()\n",
	} {
		_, err := Parse(lexer.Lex(src))
		if err == nil {
			t.Errorf("a blank line above the comment lines parses, and must end the expression:\n%s", src)
			continue
		}
		if !strings.Contains(err.Error(), "unexpected `|>`") {
			t.Errorf("got %q, want the error at the `|>`:\n%s", err, src)
		}
	}
}

// The body of a `then` or `tap` lambda ends at the next `|>`, so a comment
// before that `|>` is the stage's, not the body's.
func TestParse_ACommentAfterALambdaStageIsTheStages(t *testing.T) {
	_, stages := pipelineOf(t, exprOf(t, "xs\n|> then fn v -> f(v) // c\n// d\n|> tap fn v -> g(v) // e\n|> h()\n"))
	then, ok := stages[0].(*ast.Then)
	if !ok {
		t.Fatalf("want a then stage, got %T", stages[0])
	}
	tap, ok := stages[1].(*ast.Tap)
	if !ok {
		t.Fatalf("want a tap stage, got %T", stages[1])
	}
	for _, c := range []struct{ what, got, want string }{
		{"the then stage's trailing", trailingOf(then), "// c"},
		{"the then lambda's body", trailingOf(then.Lambda.Body), ""},
		{"the tap stage's leading", leadingOf(tap), "// d"},
		{"the tap stage's trailing", trailingOf(tap), "// e"},
		{"the tap lambda's body", trailingOf(tap.Lambda.Body), ""},
	} {
		if c.got != c.want {
			t.Errorf("%s: got %q, want %q", c.what, c.got, c.want)
		}
	}
}
