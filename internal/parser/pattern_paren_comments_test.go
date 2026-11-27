package parser

import (
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// parenRecords lists every record of comments written inside parentheses
// around a pattern (ast.ItemComments.Parens) under nodes, each as the type
// that holds it and its comments, `IdentPattern: // c, // d`, in the
// tree's order.
func parenRecords(nodes []ast.Node) []string {
	var out []string
	record := func(holder string, c ast.ItemComments) {
		if len(c.Parens) == 0 {
			return
		}
		texts := make([]string, len(c.Parens))
		for i, t := range c.Parens {
			texts[i] = t.Text
		}
		out = append(out, holder+": "+strings.Join(texts, ", "))
	}
	itemComments := reflect.TypeFor[ast.ItemComments]()
	carrier := reflect.TypeFor[ast.TriviaCarrier]()
	seen := map[uintptr]bool{}
	var walk func(v reflect.Value, holder string)
	walk = func(v reflect.Value, holder string) {
		switch v.Kind() {
		case reflect.Interface:
			if !v.IsNil() {
				walk(v.Elem(), holder)
			}
		case reflect.Pointer:
			if v.IsNil() || seen[v.Pointer()] {
				return
			}
			seen[v.Pointer()] = true
			walk(v.Elem(), holder)
		case reflect.Struct:
			if v.Type() == itemComments {
				record(holder, v.Interface().(ast.ItemComments))
				return
			}
			if v.Type() != carrier {
				holder = v.Type().Name()
			}
			for i := range v.NumField() {
				if v.Type().Field(i).IsExported() {
					walk(v.Field(i), holder)
				}
			}
		case reflect.Slice, reflect.Array:
			for i := range v.Len() {
				walk(v.Index(i), holder)
			}
		}
	}
	for _, n := range nodes {
		walk(reflect.ValueOf(n), "")
	}
	return out
}

// parsePatternSource parses src and requires every comment in it to be
// held by the tree exactly once.
func parsePatternSource(t *testing.T, src string) []ast.Node {
	t.Helper()
	tokens := lexer.Lex(src)
	nodes, end, err := ParseFile(tokens)
	if err != nil {
		t.Fatalf("parse: %v\n%s", err, src)
	}
	if got, want := len(claimedComments(nodes, end)), strings.Count(src, "//"); got != want {
		t.Fatalf("the tree holds %d comments of %d\n%s", got, want, src)
	}
	return nodes
}

// A comment written inside parentheses that only group a pattern is
// recorded as those parentheses' (ast.ItemComments.Parens), on the pattern
// they group, at every place the grammar takes a pattern. A name with no
// node of its own has the record on what holds the name: a parameter, a
// struct destructuring's field.
func TestPatternParenComments_AreRecordedAtEveryPatternSite(t *testing.T) {
	inFn := func(body string) string { return "fn f()\n" + body + "end\n" }
	cases := []struct {
		name, src string
		want      []string
	}{
		{"a case arm", inFn("    case o\n        (Some(n) // c\n        ) -> n\n        ( // d\n        None) -> 0\n    end\n"),
			[]string{"EnumPattern: // c", "EnumPattern: // d"}},
		{"a pipe stage's case arm", inFn("    o |> case\n        (Some(n) // c\n        ) -> n\n        _ -> 0\n    end\n"),
			[]string{"EnumPattern: // c"}},
		{"a pattern if", inFn("    if ( // c\n        Some(n)) = o then n else 0\n"),
			[]string{"EnumPattern: // c"}},
		{"an else if", inFn("    if b then\n        1\n    else if (Some(n) // c\n    ) = o then\n        n\n    else\n        0\n    end\n"),
			[]string{"EnumPattern: // c"}},
		{"a binding with else", inFn("    (Some(n) // c\n    ) = o else 0\n"),
			[]string{"EnumPattern: // c"}},
		{"a binding's else arm", inFn("    Ok(v) = load() else\n        (Err(e) // c\n        ) -> 0\n    end\n"),
			[]string{"EnumPattern: // c"}},
		{"a binding with no else", inFn("    (Pair(a, b) // c\n    ) = p\n"),
			[]string{"EnumPattern: // c"}},
		{"a name alone bound by a statement", inFn("    (a // c\n    ) = p\n"),
			[]string{"IdentPattern: // c"}},
		{"a name a tuple destructuring binds", inFn("    ((a // c\n    ), ( // d\n    b)) = p\n"),
			[]string{"IdentPattern: // c", "IdentPattern: // d"}},
		{"a _ of a tuple destructuring", inFn("    ((_ // c\n    ), b) = p\n"),
			[]string{"WildcardPattern: // c"}},
		{"a name a struct destructuring binds", inFn("    {x: (m // c\n    ), y:} = p\n"),
			[]string{"StructPatternField: // c"}},
		{"a tuple destructuring with else", inFn("    ((a // c\n    ), 2) = p else 0\n"),
			[]string{"IdentPattern: // c"}},
		{"an assert", inFn("    assert (Some(1) // c\n    ) = o\n"),
			[]string{"EnumPattern: // c"}},
		{"an is test", inFn("    b = o is (None // c\n    )\n"),
			[]string{"EnumPattern: // c"}},
		{"a test's context pattern", "test \"t\", (ctx // c\n)\n    assert ctx\nend\n",
			[]string{"IdentPattern: // c"}},
		{"a subtests pattern", "test \"t\"\n    subtests rows, ((a // c\n    ), b)\n        assert a == b\n    end\nend\n",
			[]string{"IdentPattern: // c"}},
		{"a piped subtests pattern", "test \"t\"\n    rows |> subtests ((a // c\n    ), b)\n        assert a == b\n    end\nend\n",
			[]string{"IdentPattern: // c"}},
		{"a group's subtests pattern", "group \"g\"\n    subtests [(1, 2)], ((a // c\n    ), b), a\n        setup b\n\n        test \"t\", v\n            assert v == b\n        end\n    end\nend\n",
			[]string{"IdentPattern: // c"}},
		{"a parameter that is a name", "fn g((x // c\n), y: Int) -> Int\n    x + y\nend\n",
			[]string{"Param: // c"}},
		{"a parameter that is _", "fn g(( // c\n_), y: Int) -> Int\n    y\nend\n",
			[]string{"Param: // c"}},
		{"a parameter that is a type alone", "fn g((Request // c\n), y: Int) -> Int\n    y\nend\n",
			[]string{"Param: // c"}},
		{"a parameter that is a pattern", "fn g(((a, b) // c\n), (Meters(m) // d\n)) -> Int\n    a\nend\n",
			[]string{"TuplePattern: // c", "EnumPattern: // d"}},
		{"an interface fn's parameter", "interface Shape\n    fn area((k // c\n    ): Int) -> Int\nend\n",
			[]string{"Param: // c"}},
		{"a keyword declaration's parameter", "pub phrase cart_items((count // c\n): Int) `{$count :integer} items`\n",
			[]string{"Param: // c"}},
		{"a lambda's parameters", inFn("    g(fn (x // c\n    ), ((a, b) // d\n    ) -> x)\n"),
			[]string{"Param: // c", "TuplePattern: // d"}},
		{"a variant's payload", inFn("    case o\n        Some((n // c\n        )) -> n\n        _ -> 0\n    end\n"),
			[]string{"IdentPattern: // c"}},
		{"a tuple's element", inFn("    case p\n        (a, (b // c\n        )) -> a\n    end\n"),
			[]string{"IdentPattern: // c"}},
		{"a list's element and its rest", inFn("    case xs\n        [(first // c\n        ), ..(rest // d\n        )] -> first\n        _ -> 0\n    end\n"),
			[]string{"IdentPattern: // c", "IdentPattern: // d"}},
		{"an as pattern's inner pattern", inFn("    case o\n        (Some(n) // c\n        ) as x -> n\n        _ -> 0\n    end\n"),
			[]string{"EnumPattern: // c"}},
		{"a struct pattern's field pattern", inFn("    case p\n        Point{x: (a // c\n        ), y: b} -> a\n    end\n"),
			[]string{"IdentPattern: // c"}},
		{"a map entry's pattern", inFn("    case m\n        {\"k\" => (v // c\n        )} -> v\n        _ -> 0\n    end\n"),
			[]string{"IdentPattern: // c"}},
		{"an alternative and a literal", inFn("    case n\n        (1 // c\n        ) or (\"s\" // d\n        ) -> 1\n        _ -> 0\n    end\n"),
			[]string{"IntLit: // c", "StringLit: // d"}},
		{"an or pattern that is an alternative, on the pattern it joins", inFn("    case n\n        (1 or 2 // c\n        ) or ( // d\n        3 or 4) -> 1\n        _ -> 0\n    end\n"),
			[]string{"OrPattern: // c, // d"}},
		{"parentheses the grammar needs", inFn("    b = o is ( // c\n        Some(_) or None)\n"),
			[]string{"OrPattern: // c"}},
		{"parentheses in parentheses, in source order", inFn("    case o\n        ( // a\n        (Some(n) // b\n        ) // c\n        ) -> n\n        _ -> 0\n    end\n"),
			[]string{"EnumPattern: // a, // b, // c"}},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			if got := parenRecords(parsePatternSource(t, c.src)); !slices.Equal(got, c.want) {
				t.Errorf("recorded %q, want %q\n%s", got, c.want, c.src)
			}
		})
	}
}

// Nothing is recorded for a pattern in parentheses that hold no comment,
// nor for a comment that is not inside parentheses that only group a
// pattern: one in a pattern's own brackets or its list's, one after an
// `or`, one after a bare `..`, and one in parentheses around an expression.
// Each stays where the tree keeps such a comment.
func TestPatternParenComments_AreRecordedForNothingElse(t *testing.T) {
	inFn := func(body string) string { return "fn f()\n" + body + "end\n" }
	cases := []struct{ name, src string }{
		{"parentheses with no comment", inFn("    case o\n        (Some((n))) -> n\n        ((_)) -> 0\n    end\n    ((a), (b)) = p\n    {x: (m)} = q\n    g(fn (x), ((c, d)) -> x)\n")},
		{"a comment above an arm", inFn("    case o\n        // c\n        (Some(n)) -> n\n        _ -> 0\n    end\n")},
		{"a variant's own parentheses", inFn("    case o\n        Some( // c\n            n) -> n\n        _ -> 0\n    end\n")},
		{"a tuple pattern's own parentheses", inFn("    case p\n        (x, // c\n            y) -> x\n    end\n")},
		{"a tuple destructuring's own parentheses", inFn("    ( // c\n    a, b // d\n    ) = p\n")},
		{"a struct destructuring's braces", inFn("    {x: m, // c\n    y:} = p\n")},
		{"a parameter list", "fn g( // c\n    x: Int, // d\n    y: Int) -> Int\n    x\nend\n"},
		{"a lambda's parameter list", inFn("    g(fn x, // c\n        y -> x)\n")},
		{"after an or", inFn("    case n\n        1 or // c\n            2 -> 1\n        _ -> 0\n    end\n")},
		{"after a bare ..", inFn("    case xs\n        [first, .. // c\n        ] -> first\n        _ -> 0\n    end\n")},
		{"parentheses around an expression", inFn("    if ( // c\n        ready) then 1 else 0\n")},
		{"parentheses around a case subject", inFn("    case (o // c\n    )\n        Some(n) -> n\n        _ -> 0\n    end\n")},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			if got := parenRecords(parsePatternSource(t, c.src)); len(got) != 0 {
				t.Errorf("recorded %q for a comment outside pattern parentheses\n%s", got, c.src)
			}
		})
	}
}

// A comment after an `or` is the next alternative's leading comment, and
// the first alternative's of a parenthesized `or` pattern that follows it,
// whose alternatives join the pattern around it.
func TestPatternOr_CommentAfterOrLeadsTheNextAlternative(t *testing.T) {
	for _, src := range []string{
		"fn f()\n    case n\n        1 or // c\n            2 or 3 -> 1\n        _ -> 0\n    end\nend\n",
		"fn f()\n    case n\n        1 or // c\n            (2 or 3) -> 1\n        _ -> 0\n    end\nend\n",
	} {
		nodes := parsePatternSource(t, src)
		arm := nodes[0].(*ast.FuncDef).Body.Stmts[0].(*ast.ExprStmt).Expr.(*ast.Case).Branches[0]
		or, ok := arm.Pattern.(*ast.OrPattern)
		if !ok || len(or.Alternatives) != 3 {
			t.Fatalf("the arm's pattern is %T, want an or pattern of three alternatives\n%s", arm.Pattern, src)
		}
		two := or.Alternatives[1].(*ast.IntLit)
		if got := two.GetLeading(); len(got) != 1 || got[0].Text != "// c" {
			t.Errorf("2's leading comments are %+v, want the comment after `or`\n%s", got, src)
		}
	}
}
