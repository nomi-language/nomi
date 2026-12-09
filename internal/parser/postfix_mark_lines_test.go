package parser

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// A postfix `!!` or `??` is written on the line its expression ends on. A
// string of several lines ends on its last.
func TestParse_APostfixMarkFollowsAStringOfSeveralLines(t *testing.T) {
	for _, c := range []struct {
		src  string
		mark func(ast.Node) bool
	}{
		{"x = \"\"\"\n    a\n    \"\"\"!!\n", func(n ast.Node) bool { _, ok := n.(*ast.Unwrap); return ok }},
		{"x = \"\"\"\n    a\n    \"\"\"??\n", func(n ast.Node) bool { _, ok := n.(*ast.TryOp); return ok }},
		{"x = Date\"\"\"\n    2026\n    \"\"\"??\n", func(n ast.Node) bool { _, ok := n.(*ast.TryOp); return ok }},
	} {
		nodes, err := Parse(lexer.Lex(c.src))
		if err != nil {
			t.Errorf("%v\n%s", err, c.src)
			continue
		}
		b, ok := nodes[0].(*ast.Binding)
		if !ok || !c.mark(b.Value) {
			t.Errorf("want the binding's value under the mark, got %T:\n%s", nodes[0], c.src)
		}
	}
	// On the line after the string it is no postfix mark.
	_, err := Parse(lexer.Lex("x = \"\"\"\n    a\n    \"\"\"\n!b\n"))
	if err == nil {
		t.Fatal("a `!!` on the line after a string parses, and must be the prefix `!!` error")
	}
	if !strings.Contains(err.Error(), "Nomi spells logical not `not`") {
		t.Errorf("got %q, want the prefix `!!` error", err)
	}
}
