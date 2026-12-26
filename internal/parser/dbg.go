package parser

import (
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/token"
)

// `dbg expr` prints expr and has its value, and its operand runs as far
// right as an expression does: `dbg a + b` shows the sum. In a pipeline a
// `dbg` is a stage of its own, `|> dbg`, and nothing else. A `dbg` whose
// operand holds a pipe outside any parentheses (`dbg x |> f()`) is an
// error, since a reader cannot tell whether it shows the head or the
// pipeline (dbgOverPipeError), and so is a `dbg` in front of a stage,
// `|> dbg f()` (dbgPrefixStageError). Parentheses say which is meant:
// `(dbg x) |> f()` shows the head, `dbg (x |> f())` the pipeline.

// dbgOverPipeMessage and dbgOverPipeHint are the error a `dbg` gets whose
// operand holds a pipe outside any parentheses.
const (
	dbgOverPipeMessage = "a `dbg` in a pipeline is a stage of its own: write `|> dbg` after the stage whose value you want to see"
	dbgOverPipeHint    = "to see the head's value, put the `dbg` and the head in parentheses: `(dbg x) |> f()`"
)

// pipeOutsideParens is the pipe in operand that stands outside any
// parentheses, bracket or body: operand itself, or an operand of an
// operator it applies. It answers nil when there is none.
func pipeOutsideParens(operand ast.Node) *ast.Binary {
	switch v := operand.(type) {
	case *ast.Binary:
		if v.Op == "|>" {
			return v
		}
		if pipe := pipeOutsideParens(v.Left); pipe != nil {
			return pipe
		}
		return pipeOutsideParens(v.Right)
	case *ast.Unary:
		return pipeOutsideParens(v.Right)
	case *ast.Is:
		return pipeOutsideParens(v.Value)
	case *ast.Ascription:
		return pipeOutsideParens(v.Value)
	case *ast.RangeLit:
		if pipe := pipeOutsideParens(v.Start); pipe != nil {
			return pipe
		}
		return pipeOutsideParens(v.End)
	}
	return nil
}

// dbgOverPipeError is the error at dbg, a `dbg` whose operand, the tokens
// from first up to the cursor, holds pipe outside any parentheses. When
// the pipeline is the operand, perhaps ascribed (`dbg x |> f() as T`), the
// fix keeps what the `dbg` shows: it drops the `dbg` and writes `|> dbg`
// as the pipeline's last stage, on a line of its own when the last stage
// starts one, and puts the pipeline in parentheses when the `dbg` was an
// operator's operand (`1 + dbg x |> f()`) or an inline branch, which holds
// no pipeline bare (checkInlineIfPipe). Otherwise (`dbg a == b |> f()`)
// it puts the operand in parentheses.
func (p *Parser) dbgOverPipeError(dbg token.Token, first int, operand ast.Node, pipe *ast.Binary) error {
	e := ParseError{Line: dbg.Line, Col: dbg.Col, Message: dbgOverPipeMessage, Hints: []string{dbgOverPipeHint}}
	start := p.tokens[first]
	endLine, endCol := tokenEndPos(p.tokens[p.pos-1])
	end := Pos{endLine, endCol}
	if a, ok := operand.(*ast.Ascription); ok {
		operand = a.Value
	}
	if operand != pipe {
		e.Fix = &Fix{Title: "Put the `dbg`'s operand in parentheses", Edits: []Edit{
			{Start: Pos{start.Line, start.Col}, End: Pos{start.Line, start.Col}, Text: "("},
			{Start: end, End: end, Text: ")"},
		}}
		return e
	}
	open, stage := "", " |> dbg"
	if before := first - 2; before >= 0 && (isOperatorToken(p.tokens[before].Type) || p.tokens[before].Type == token.THEN || p.tokens[before].Type == token.ELSE) {
		open, stage = "(", " |> dbg)"
	} else {
		for i := p.pos - 1; i > first; i-- {
			if t := p.tokens[i]; t.Type == token.PIPE && t.Line == pipe.Line && t.Col == pipe.Col {
				if p.tokens[i-1].Line < t.Line {
					stage = "\n" + strings.Repeat(" ", t.Col-1) + "|> dbg"
				}
				break
			}
		}
	}
	e.Fix = &Fix{Title: "Write `|> dbg` as the pipeline's last stage", Edits: []Edit{
		{Start: Pos{dbg.Line, dbg.Col}, End: Pos{start.Line, start.Col}, Text: open},
		{Start: end, End: end, Text: stage},
	}}
	return e
}

// isOperatorToken reports whether tt is an operator an operand follows: an
// infix operator or a prefix `not`, `try`, `must` or `~~~`.
func isOperatorToken(tt token.TokenType) bool {
	switch tt {
	case token.LPAREN, token.DOT:
		return false
	case token.NOT, token.TRY, token.MUST, token.BIT_NOT:
		return true
	}
	return token.InfixPrecedence(tt) > 0
}

// dbgPrefixStageError is the error at dbg, a `dbg` written in front of a
// pipe stage (`|> dbg f()`): it is a stage of its own, after the stage
// whose value it shows.
func dbgPrefixStageError(dbg *ast.Dbg) error {
	return errorAt(dbg.Line, dbg.Col,
		"a `dbg` in a pipeline is a stage of its own: write it after the stage whose value you want to see, as in `|> f() |> dbg`")
}
