package parser

import (
	"sort"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/token"
)

// A `?` or `!` written after an expression is another language's postfix
// operator. It is an error at the mark that says which keyword to write in
// front, and its fix writes it there: in parentheses when a call, a field
// read or an index follows the mark, and with the space before the mark
// removed. The fixed source parses.
func TestMark_AfterAnExpressionIsAnErrorWithAFix(t *testing.T) {
	const tryMsg = "a `?` after an expression is not an operator: write `try` in front of it, as in `try parse(text)`"
	const mustMsg = "a `!` after an expression is not an operator: write `must` in front of it, as in `must parse(text)`"
	for _, c := range []struct{ src, message, fixed string }{
		{"x = parse(s)?", tryMsg, "x = try parse(s)"},
		{"x = parse(s)!", mustMsg, "x = must parse(s)"},
		{"x = parse(s) ?", tryMsg, "x = try parse(s)"},
		{"x = found ?", tryMsg, "x = try found"},
		{"x = (found)?", tryMsg, "x = try (found)"},
		{"x = resp.body !", mustMsg, "x = must resp.body"},
		{"x = load()?.name", tryMsg, "x = (try load()).name"},
		{"x = (handler)?(1)", tryMsg, "x = (try (handler))(1)"},
		{"x = a()? + b()", tryMsg, "x = try a() + b()"},
		{"x = y! == z", mustMsg, "x = must y == z"},
		{"x = not ready()?", tryMsg, "x = not try ready()"},
		{"x = s |> parse()?", tryMsg, "x = s |> try parse()"},
		{"x = s |> parse()! |> g()", mustMsg, "x = s |> must parse() |> g()"},
		{"x = s |> then? fn v -> parse(v)", tryMsg, "x = s |> try then fn v -> parse(v)"},
		{"x = s |> then ? fn v -> parse(v)", tryMsg, "x = s |> try then fn v -> parse(v)"},
		{"x = Some(1)?", tryMsg, "x = try Some(1)"},
		{"x = \"\"\"\n        a\n        \"\"\"!", mustMsg, "x = must \"\"\"\n        a\n        \"\"\""},
		{"x = case s\n        _ -> parse(s)\n    end?", tryMsg, "x = try case s\n        _ -> parse(s)\n    end"},
	} {
		src := "fn f() -> Option<Int>\n    " + c.src + "\nend\n"
		_, err := Parse(lexer.Lex(src))
		if err == nil {
			t.Errorf("%s parsed", c.src)
			continue
		}
		pe, ok := err.(ParseError)
		if !ok {
			t.Fatalf("%s: %T %v", c.src, err, err)
		}
		lines := strings.Split(c.src, "\n")
		last := lines[len(lines)-1]
		mark := strings.IndexAny(last, "?!")
		line, col := 1+len(lines), 1+mark
		if len(lines) == 1 {
			col += 4
		}
		if pe.Message != c.message || pe.Line != line || pe.Col != col {
			t.Errorf("%s: %d:%d %q, want %d:%d %q", c.src, pe.Line, pe.Col, pe.Message, line, col, c.message)
		}
		if pe.Fix == nil {
			t.Errorf("%s: no fix", c.src)
			continue
		}
		fixed := applyFix(src, pe.Fix)
		if want := "fn f() -> Option<Int>\n    " + c.fixed + "\nend\n"; fixed != want {
			t.Errorf("%s: the fix writes %q, want %q", c.src, fixed, want)
		}
		if _, err := Parse(lexer.Lex(fixed)); err != nil {
			t.Errorf("%s: the fixed source does not parse: %v", c.src, err)
		}
	}
}

// A `?` or `!` that follows no expression is an error at itself: on a line
// of its own, doubled, or as a prefix, where `!` names `not`.
func TestMark_ElsewhereIsAnError(t *testing.T) {
	for _, c := range []struct{ src, message string }{
		{"x = g()\n    ?", token.QuestionProblem},
		{"x = ?", token.QuestionProblem},
		{"x = !ready", "Nomi spells logical not `not`: write `not x`, not `!x`"},
		{"x = !!ready", "Nomi spells logical not `not`: write `not x`, not `!x`"},
		{"x = f(!)", "Nomi spells logical not `not`: write `not x`, not `!x`"},
	} {
		_, err := Parse(lexer.Lex("fn f() -> Option<Int>\n    " + c.src + "\nend\n"))
		if err == nil {
			t.Errorf("%q parsed", c.src)
			continue
		}
		if pe, ok := err.(ParseError); !ok || pe.Message != c.message {
			t.Errorf("%q: %v, want %q", c.src, err, c.message)
		}
	}
	for _, problem := range []string{token.QuestionProblem, token.BangProblem} {
		if strings.Contains(problem, "\n") || !strings.Contains(problem, "in front of the expression") {
			t.Errorf("problem %q", problem)
		}
	}
}

// A name takes the `?` written against it, so `found?` is a name, and
// `found?(x)` calls it.
func TestQuestion_AfterAName(t *testing.T) {
	if id, ok := parseExpr(t, "found?").(*ast.Ident); !ok || id.Name != "found?" {
		t.Fatalf("found? is %#v, want the name `found?`", parseExpr(t, "found?"))
	}
	if fa, ok := parseExpr(t, "resp.body?").(*ast.FieldAccess); !ok || fa.Field.Name != "body?" {
		t.Fatalf("resp.body? is not the field `body?`")
	}
	if call, ok := parseExpr(t, "found?(x)").(*ast.Call); !ok {
		t.Fatalf("found?(x) is not a call")
	} else if id, ok := call.Func.(*ast.Ident); !ok || id.Name != "found?" {
		t.Fatalf("found?(x) calls %#v, want the name `found?`", call.Func)
	}
	if bin, ok := parseExpr(t, "found? != y").(*ast.Binary); !ok || bin.Op != "!=" {
		t.Errorf("found? != y is not a not-equal comparison")
	}
	if bin, ok := parseExpr(t, "x!= y").(*ast.Binary); !ok || bin.Op != "!=" {
		t.Errorf("x!= y is not a not-equal comparison")
	}
}

// applyFix is src with fix's edits applied.
func applyFix(src string, fix *Fix) string {
	starts := []int{0}
	for i, c := range src {
		if c == '\n' {
			starts = append(starts, i+1)
		}
	}
	at := func(p Pos) int { return starts[p.Line-1] + p.Col - 1 }
	edits := append([]Edit(nil), fix.Edits...)
	sort.Slice(edits, func(i, j int) bool { return at(edits[i].Start) > at(edits[j].Start) })
	for _, e := range edits {
		src = src[:at(e.Start)] + e.Text + src[at(e.End):]
	}
	return src
}

// ungrouped is n without the parentheses around it.
func ungrouped(n ast.Node) ast.Node {
	for {
		g, ok := n.(*ast.GroupedExpr)
		if !ok {
			return n
		}
		n = g.Expr
	}
}
