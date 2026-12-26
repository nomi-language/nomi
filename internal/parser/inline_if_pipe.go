package parser

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/token"
)

// InlineIfPipeCode is the diagnostic code of the error for a `|>` after an
// inline `if`'s last branch, `if c then a else b |> f()`. The pipeline is
// the branch's, and reads as if it were the `if`'s, so parentheses say
// which is meant (spec §8 *`if`/`else`*).
const InlineIfPipeCode = "inline-if-pipe"

// checkInlineIfPipe records the error at the first `|>` of the pipeline
// that ends n, an inline `if` whose tokens run from start up to the
// cursor, when no parentheses hold it. The parse goes on with the pipeline
// as the branch, so the rest of the file is still checked.
func (p *Parser) checkInlineIfPipe(n *ast.If, start int) {
	if !n.Inline {
		return
	}
	branch := n.LastBranch()
	if branch == nil || len(branch.Stmts) != 1 {
		return
	}
	pipe := ast.BranchPipe(branch.Stmts[0])
	if pipe == nil {
		return
	}
	at := p.tokenIndex(start, branch.Line, branch.Col)
	pipeAt := p.tokenIndex(at, pipe.Line, pipe.Col)
	word := p.tokens[at].Lexeme
	stages := p.tokensText(pipeAt, p.pos, "|> ...")
	grouped := fmt.Sprintf("`%s (%s %s)`", word, p.tokensText(at+1, pipeAt, "..."), stages)
	e := ParseError{Line: pipe.Line, Col: pipe.Col, Code: InlineIfPipeCode,
		Message: fmt.Sprintf("a `|>` after an inline `%s` pipes only the `%s` branch", word, word)}
	if p.tokens[at].Type == token.THEN {
		e.Hints = []string{fmt.Sprintf("write %s to pipe the branch; an `if` with no `else` has no value to pipe", grouped)}
	} else {
		whole := p.tokensText(start, pipeAt, "if ... else ...")
		if n.Cond == nil {
			// A pipe stage takes its value from the stages before it, so
			// they go in the parentheses too.
			whole = "... |> " + whole
		}
		e.Hints = []string{fmt.Sprintf("write `(%s) %s` to pipe the `if`, or %s to pipe the branch", whole, stages, grouped)}
	}
	p.softError(e)
}

// tokenIndex is the index of the token at line and col, at or after from.
func (p *Parser) tokenIndex(from, line, col int) int {
	for i := from; i < p.pos; i++ {
		if t := p.tokens[i]; t.Line == line && t.Col == col {
			return i
		}
	}
	return from
}
