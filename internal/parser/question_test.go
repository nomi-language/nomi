package parser

import (
	"sort"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/token"
)

// A `?` binds as tightly as a call, a field access and a postfix `!`.
func TestQuestion_BindsAsAPostfix(t *testing.T) {
	// `load()?.name` reads the field of the payload.
	fa, ok := parseExpr(t, "load()?.name").(*ast.FieldAccess)
	if !ok {
		t.Fatalf("load()?.name is not a field access")
	}
	if try, ok := fa.Object.(*ast.TryOp); !ok || try.Expr == nil {
		t.Fatalf("the field's object is %T, want a `?`", fa.Object)
	}
	// `(user.address)?.city`.
	fa = parseExpr(t, "(user.address)?.city").(*ast.FieldAccess)
	if try, ok := fa.Object.(*ast.TryOp); !ok {
		t.Fatalf("object is %T", fa.Object)
	} else if inner, ok := ungrouped(try.Expr).(*ast.FieldAccess); !ok || inner.Field.Name != "address" {
		t.Fatalf("`?` operand is %#v", try.Expr)
	}
	// `a.b()?.c()?`: each `?` takes the call before it.
	outer, ok := parseExpr(t, "a.b()?.c()?").(*ast.TryOp)
	if !ok {
		t.Fatalf("a.b()?.c()? is not a `?`")
	}
	call, ok := outer.Expr.(*ast.Call)
	if !ok {
		t.Fatalf("operand is %T", outer.Expr)
	}
	callee := call.Func.(*ast.FieldAccess)
	if _, ok := callee.Object.(*ast.TryOp); !ok {
		t.Fatalf("callee's object is %T, want a `?`", callee.Object)
	}
	// `(f()!)?` and `(f()?)!`: two in a row stand in parentheses.
	if try, ok := parseExpr(t, "(f()!)?").(*ast.TryOp); !ok {
		t.Fatalf("(f()!)? is not a `?`")
	} else if _, ok := ungrouped(try.Expr).(*ast.Unwrap); !ok {
		t.Fatalf("(f()!)? operand is %T", try.Expr)
	}
	if u, ok := parseExpr(t, "(f()?)!").(*ast.Unwrap); !ok {
		t.Fatalf("(f()?)! is not a `!`")
	} else if _, ok := ungrouped(u.Expr).(*ast.TryOp); !ok {
		t.Fatalf("(f()?)! operand is %T", u.Expr)
	}
	// A prefix `not` negates the `?`'s value: `not ready()?`.
	un, ok := parseExpr(t, "not ready()?").(*ast.Unary)
	if !ok || un.Op != "not" {
		t.Fatalf("not ready()? is not a negation")
	}
	if _, ok := un.Right.(*ast.TryOp); !ok {
		t.Fatalf("negated %T, want a `?`", un.Right)
	}
	// `a()? + b()?`.
	bin := parseExpr(t, "a()? + b()?").(*ast.Binary)
	if _, ok := bin.Left.(*ast.TryOp); !ok {
		t.Fatalf("left is %T", bin.Left)
	}
	if _, ok := bin.Right.(*ast.TryOp); !ok {
		t.Fatalf("right is %T", bin.Right)
	}
}

// After anything that is not a bare lowercase name, `?` is the try
// operator: a call, a parenthesized expression, a type's call, a
// variant, a parenthesized field read.
func TestQuestion_AfterAnOperand(t *testing.T) {
	for _, src := range []string{"count()?", "(a + b)?", "Config.load()?", "Some(1)?", "(pair.first)?"} {
		if _, ok := parseExpr(t, src).(*ast.TryOp); !ok {
			t.Errorf("%s is %T, want a `?`", src, parseExpr(t, src))
		}
	}
	if fa, ok := parseExpr(t, "f()?.data").(*ast.FieldAccess); !ok {
		t.Errorf("f()?.data is not a field access")
	} else if _, ok := fa.Object.(*ast.TryOp); !ok {
		t.Errorf("f()?.data reads a field of %T, want a `?`", fa.Object)
	}
}

// In a pipe, a `?` after a stage is a `?` stage of its own: `text |>
// parse()? |> validate()?` is four stages.
func TestQuestion_PipeStages(t *testing.T) {
	_, stages := pipeStages(t, parseExpr(t, "text |> parse()? |> validate()?"))
	if len(stages) != 4 {
		t.Fatalf("got %d stages, want 4", len(stages))
	}
	for i, want := range []string{"Call", "TryOp", "Call", "TryOp"} {
		if got := stages[i].NodeType(); got != want {
			t.Errorf("stage %d is %s, want %s", i, got, want)
		}
	}
	if try := stages[1].(*ast.TryOp); try.Expr != nil {
		t.Errorf("a `?` stage has no operand")
	}
	// A `?` after a `case` stage.
	_, stages = pipeStages(t, parseExpr(t, "x |> case\n    _ -> f()\nend?"))
	if len(stages) != 2 || stages[1].NodeType() != "TryOp" {
		t.Fatalf("stages %v", stages)
	}
}

// `then` is a reserved word, so `|> then? fn v -> ...` is the `then` stage
// and then a `?` stage; `tap?` is an error.
func TestQuestion_ThenStage(t *testing.T) {
	_, stages := pipeStages(t, parseExpr(t, "x |> then? fn v -> parse(v) |> dbg"))
	if len(stages) != 3 {
		t.Fatalf("got %d stages, want 3", len(stages))
	}
	if _, ok := stages[0].(*ast.Then); !ok {
		t.Fatalf("stage 0 is %T", stages[0])
	}
	if try, ok := stages[1].(*ast.TryOp); !ok || try.Expr != nil {
		t.Fatalf("stage 1 is %T", stages[1])
	}
	err := parseError(t, "x = 5 |> tap? fn v -> io.print(v)")
	if !strings.Contains(err.Error(), "`tap` passes its input on unchanged") {
		t.Errorf("tap?: %v", err)
	}
}

// A name takes the `?` written against it, so `found?` is a name and a try
// on a name or a field is written in parentheses: `(found)?(x)` propagates
// `found` and calls its payload, and `found?(x)` calls `found?`.
func TestQuestion_AfterAName(t *testing.T) {
	if id, ok := parseExpr(t, "found?").(*ast.Ident); !ok || id.Name != "found?" {
		t.Fatalf("found? is %#v, want the name `found?`", parseExpr(t, "found?"))
	}
	if fa, ok := parseExpr(t, "resp.body?").(*ast.FieldAccess); !ok || fa.Field.Name != "body?" {
		t.Fatalf("resp.body? is not the field `body?`")
	}
	call, ok := parseExpr(t, "(handler)?(x)").(*ast.Call)
	if !ok {
		t.Fatalf("(handler)?(x) is not a call")
	}
	if q, ok := call.Func.(*ast.TryOp); !ok {
		t.Fatalf("callee is %T, want a `?`", call.Func)
	} else if id, ok := ungrouped(q.Expr).(*ast.Ident); !ok || id.Name != "handler" {
		t.Fatalf("`?` operand is %#v", q.Expr)
	}
	if call, ok := parseExpr(t, "found?(x)").(*ast.Call); !ok {
		t.Fatalf("found?(x) is not a call")
	} else if id, ok := call.Func.(*ast.Ident); !ok || id.Name != "found?" {
		t.Fatalf("found?(x) calls %#v, want the name `found?`", call.Func)
	}
	for _, src := range []string{"(found)?", "(resp.body)?"} {
		if _, ok := parseExpr(t, src).(*ast.TryOp); !ok {
			t.Errorf("%s is not a `?`", src)
		}
	}
}

// A `?` that starts a line is not written against the line above.
func TestQuestion_OnTheExpressionsLine(t *testing.T) {
	if _, err := Parse(lexer.Lex("fn f() -> Option<Int>\n    x = g()\n    ?\nend")); err == nil {
		t.Errorf("a `?` alone on a line parsed")
	}
}

// Two try operators in a row need parentheses: each spelling is an error at
// the second operator that quotes the two as written, and the
// parenthesized form parses.
func TestQuestion_TwoInARowNeedParentheses(t *testing.T) {
	for _, c := range []struct{ marks, first, second string }{
		{"?!", "?", "!"},
		{"!?", "!", "?"},
	} {
		src := "fn f() -> Option<Int>\n    value()" + c.marks + "\nend\n"
		_, err := Parse(lexer.Lex(src))
		if err == nil {
			t.Errorf("value()%s parsed", c.marks)
			continue
		}
		pe, ok := err.(ParseError)
		if !ok {
			t.Fatalf("value()%s: %T %v", c.marks, err, err)
		}
		want := "two try operators in a row need parentheses: write `(value" + c.first + ")" + c.second + "`"
		if pe.Message != want || pe.Line != 2 || pe.Col != 13 {
			t.Errorf("value()%s: %d:%d %q, want 2:13 %q", c.marks, pe.Line, pe.Col, pe.Message, want)
		}
	}
	try, ok := parseExpr(t, "(value()?)?").(*ast.TryOp)
	if !ok {
		t.Fatalf("(value()?)? is not a `?`")
	}
	if inner, ok := ungrouped(try.Expr).(*ast.TryOp); !ok || inner.Expr == nil {
		t.Fatalf("(value()?)? operand is %T", try.Expr)
	}
}

// `??` and `!!` are no operators: each is an error at itself, in one line,
// that says the operators are `?` and `!`, after a call or `then`, at the
// end of a statement or inside an argument list, and as a prefix.
func TestQuestion_DoubledOperatorsAreErrors(t *testing.T) {
	for _, src := range []string{
		"x = parse(s)??",
		"x = s |> then?? fn v -> parse(v)",
		"x = parse(s)!!",
		"x = (found)!!",
		"x = half(half(n)??)",
		"x = half(half(n)!!)",
		"x = !!ready",
	} {
		_, err := Parse(lexer.Lex("fn f() -> Option<Int>\n    " + src + "\nend\n"))
		if err == nil {
			t.Errorf("%s parsed", src)
			continue
		}
		pe, ok := err.(ParseError)
		if !ok {
			t.Fatalf("%s: %T %v", src, err, err)
		}
		col := 5 + strings.Index(src, "??")
		if !strings.Contains(src, "??") {
			col = 5 + strings.Index(src, "!!")
		}
		if pe.Message != token.DoubledTryProblem || pe.Line != 2 || pe.Col != col || strings.Contains(pe.Message, "\n") {
			t.Errorf("%s: %d:%d %q, want 2:%d %q", src, pe.Line, pe.Col, pe.Message, col, token.DoubledTryProblem)
		}
	}
	if !strings.Contains(token.DoubledTryProblem, "`?` and `!`") {
		t.Errorf("the doubled operators' error does not name `?` and `!`: %q", token.DoubledTryProblem)
	}
}

// A postfix `?` or `!` is written against its operand: after a space it is
// an error, so a space the formatter would close never decides what the
// source means. After a name or a field, whose name would take the `?`,
// the help and the fix write the try in parentheses; anywhere else the
// fix closes the space.
func TestQuestion_ASpaceBeforeAMarkIsAnError(t *testing.T) {
	for _, c := range []struct{ src, message, hint, fixed string }{
		{"x = found ?", "a postfix `?` is written against what it propagates, with no space before it",
			"to pass up `found`'s failure, write `(found)?`", "x = (found)?"},
		{"x = resp.body ?", "a postfix `?` is written against what it propagates, with no space before it",
			"to pass up `resp.body`'s failure, write `(resp.body)?`", "x = (resp.body)?"},
		{"x = xs |> found ?", "a postfix `?` is written against what it propagates, with no space before it",
			"to pass up `found`'s failure, write `(found)?`", "x = xs |> (found)?"},
		{"x = parse(s) ?", "a postfix `?` is written against what it propagates, with no space before it",
			"", "x = parse(s)?"},
		{"x = parse(s) !", "a postfix `!` is written against what it unwraps, with no space before it",
			"", "x = parse(s)!"},
		{"x = found !", "a postfix `!` is written against what it unwraps, with no space before it",
			"", "x = found!"},
		{"x = s |> then ? fn v -> parse(v)", "a postfix `?` is written against what it propagates, with no space before it",
			"", "x = s |> then? fn v -> parse(v)"},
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
		col := 5 + strings.LastIndexAny(c.src, "?!")
		if c.src == "x = s |> then ? fn v -> parse(v)" {
			col = 5 + strings.Index(c.src, "?")
		}
		if pe.Message != c.message || pe.Line != 2 || pe.Col != col {
			t.Errorf("%s: %d:%d %q, want 2:%d %q", c.src, pe.Line, pe.Col, pe.Message, col, c.message)
		}
		if got := strings.Join(pe.Hints, "; "); got != c.hint {
			t.Errorf("%s: hint %q, want %q", c.src, got, c.hint)
		}
		if pe.Fix == nil {
			t.Errorf("%s: no fix", c.src)
			continue
		}
		if got := applyFix(src, pe.Fix); got != "fn f() -> Option<Int>\n    "+c.fixed+"\nend\n" {
			t.Errorf("%s: the fix writes %q, want %q", c.src, got, c.fixed)
		}
		if _, err := Parse(lexer.Lex(applyFix(src, pe.Fix))); err != nil {
			t.Errorf("%s: the fixed source does not parse: %v", c.src, err)
		}
	}
}

// A trap before a comparison is written `x! == y`; `x!= y` is not-equal.
func TestQuestion_UnwrapBeforeAComparison(t *testing.T) {
	for _, c := range []struct{ src, op string }{{"x! == y", "=="}, {"x! != y", "!="}} {
		bin, ok := parseExpr(t, c.src).(*ast.Binary)
		if !ok || bin.Op != c.op {
			t.Fatalf("%s is not a %s comparison", c.src, c.op)
		}
		if _, ok := bin.Left.(*ast.Unwrap); !ok {
			t.Errorf("%s compares %T, want a `!`", c.src, bin.Left)
		}
	}
	if bin, ok := parseExpr(t, "x!= y").(*ast.Binary); !ok || bin.Op != "!=" {
		t.Errorf("x!= y is not a not-equal comparison")
	} else if _, ok := bin.Left.(*ast.Ident); !ok {
		t.Errorf("x!= y compares %T, want the name", bin.Left)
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
