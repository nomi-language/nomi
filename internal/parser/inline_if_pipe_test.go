package parser

import (
	"slices"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// A pipeline that ends an inline `if` with no parentheses is an error at
// its first `|>`, whose help writes both readings from the source. The
// tree still holds the pipeline as the branch.
func TestInlineIfPipe_IsAnError(t *testing.T) {
	const elseMessage = "a `|>` after an inline `else` pipes only the `else` branch"
	const thenMessage = "a `|>` after an inline `then` pipes only the `then` branch"
	for _, tc := range []struct {
		name, src     string
		line, col     int
		message, hint string
	}{
		{"the else", `x = if c then "a" else b |> f()`, 1, 26, elseMessage,
			"write `(if c then \"a\" else b) |> f()` to pipe the `if`, or `else (b |> f())` to pipe the branch"},
		{"several stages", `x = if c then a else b |> f() |> then fn v -> g(v)`, 1, 24, elseMessage,
			"write `(if c then a else b) |> f() |> then fn v -> g(v)` to pipe the `if`, or `else (b |> f() |> then fn v -> g(v))` to pipe the branch"},
		{"a tap stage", `x = if c then a else b |> tap g`, 1, 24, elseMessage,
			"write `(if c then a else b) |> tap g` to pipe the `if`, or `else (b |> tap g)` to pipe the branch"},
		{"an ascribed pipeline", `x = if c then a else b |> f() as Int`, 1, 24, elseMessage,
			"write `(if c then a else b) |> f() as Int` to pipe the `if`, or `else (b |> f() as Int)` to pipe the branch"},
		{"an operator under the pipe", `x = if c then a else b + 1 |> f()`, 1, 28, elseMessage,
			"write `(if c then a else b + 1) |> f()` to pipe the `if`, or `else (b + 1 |> f())` to pipe the branch"},
		{"the last else of a chain", `x = if c then a else if d then b else e |> f()`, 1, 41, elseMessage,
			"write `(if c then a else if d then b else e) |> f()` to pipe the `if`, or `else (e |> f())` to pipe the branch"},
		{"a then with no else", "fn g()\n    if c then a |> f()\nend", 2, 17, thenMessage,
			"write `then (a |> f())` to pipe the branch; an `if` with no `else` has no value to pipe"},
		{"a chain with no last else", "fn g()\n    if c then a else if d then b |> f()\nend", 2, 34, thenMessage,
			"write `then (b |> f())` to pipe the branch; an `if` with no `else` has no value to pipe"},
		{"a lambda's body", `g = fn x -> if x then a else b |> f()`, 1, 32, elseMessage,
			"write `(if x then a else b) |> f()` to pipe the `if`, or `else (b |> f())` to pipe the branch"},
		{"an argument", `x = g(if c then a else b |> f(), 1)`, 1, 26, elseMessage,
			"write `(if c then a else b) |> f()` to pipe the `if`, or `else (b |> f())` to pipe the branch"},
		{"an if inside a then branch", "x = if c then g(if d then a else b |> f()) else 1", 1, 36, elseMessage,
			"write `(if d then a else b) |> f()` to pipe the `if`, or `else (b |> f())` to pipe the branch"},
		{"a pipe stage", `x = a |> if g() then b else e |> f()`, 1, 31, elseMessage,
			"write `(... |> if g() then b else e) |> f()` to pipe the `if`, or `else (e |> f())` to pipe the branch"},
		{"a stage on the next line", "x = if c then a else b\n    |> f()", 2, 5, elseMessage,
			"write `(if c then a else b) |> f()` to pipe the `if`, or `else (b |> f())` to pipe the branch"},
		{"text the tokens do not keep", `x = "${if c then "a" else "b" |> f()}"`, 1, 31, elseMessage,
			"write `(if ... else ...) |> f()` to pipe the `if`, or `else (... |> f())` to pipe the branch"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if _, err := Parse(lexer.Lex(tc.src)); err == nil {
				t.Fatalf("Parse admits %q", tc.src)
			}
			nodes, errs, _ := ParseResilient(lexer.Lex(tc.src))
			if len(errs) != 1 {
				t.Fatalf("errors %v, want one", errs)
			}
			e := errs[0]
			if e.Code != InlineIfPipeCode || e.Message != tc.message || e.Line != tc.line || e.Col != tc.col {
				t.Errorf("error = %d:%d [%s] %q, want %d:%d [%s] %q", e.Line, e.Col, e.Code, e.Message, tc.line, tc.col, InlineIfPipeCode, tc.message)
			}
			if !slices.Equal(e.Hints, []string{tc.hint}) {
				t.Errorf("hints = %q\nwant    %q", e.Hints, tc.hint)
			}
			held := false
			for _, n := range nodes {
				ast.Inspect(n, func(n ast.Node) bool {
					if ifn, ok := n.(*ast.If); ok {
						if b := ifn.LastBranch(); b != nil && len(b.Stmts) == 1 && ast.BranchPipe(b.Stmts[0]) != nil {
							held = true
						}
					}
					return true
				})
			}
			if !held {
				t.Error("the tree does not hold the pipeline as the branch")
			}
		})
	}
}

// Parentheses around either reading, a `then` branch an `else` closes, any
// other operator, a lambda's pipeline and the block form all parse.
func TestInlineIfPipe_WhatParses(t *testing.T) {
	for _, src := range []string{
		"x = (if c then a else b) |> f()",
		"x = if c then a else (b |> f())",
		"x = if c then a else if d then b else (e |> f())",
		"x = if c then a |> f() else b",
		"x = if c then a else if d then b |> f() else e",
		"x = if c then 1 else 2 + 10",
		"x = if c then a else b as Int",
		"x = if c then a else g(b |> f())",
		"x = if c then a else fn v -> v |> f()",
		"g = fn x -> x |> f()",
		"x = if c then\n    a\nelse\n    b |> f()\nend",
		"x = if c then\n    a\nelse if d then\n    b\nelse\n    e |> f()\nend",
		"fn g()\n    if c then (a |> f())\nend",
		"fn g()\n    if c then return a |> f()\n    b\nend",
		"fn g()\n    if c then\n        a |> f()\n    end\nend",
	} {
		if _, err := Parse(lexer.Lex(src)); err != nil {
			t.Errorf("Parse(%q): %v", src, err)
		}
	}
}
