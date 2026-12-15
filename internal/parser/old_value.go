package parser

import (
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/token"
)

// DotDotOperandCode is the diagnostic code of the error for a `..` written
// where an operand goes, `visits: .. + 1` or `rename(..)`. A `..` is a
// spread, a rest pattern or a range's operator, never a value: the value
// already at a field or key of an update is written `old` (spec §4
// *Struct Updates*).
const DotDotOperandCode = "dotdot-operand"

// updateValue parses the value of a field or key of a literal. In an
// update literal (update set: one with a named or bare spread), the
// contextual word `old` anywhere in the value, a lambda's body included,
// is the value already at the field or key, an *ast.CurrentValue
// (oldValue); the checker decides which field or key it belongs to.
func (p *Parser) updateValue(update bool) (ast.Node, error) {
	if update {
		p.updateValues++
		defer func() { p.updateValues-- }()
	}
	return p.parseExpr(1)
}

// oldValue answers the `old` at the cursor, an IDENT, as the value already
// at the field or key of an update whose value holds it, when the cursor is
// in such a value. Anywhere else `old` is an ordinary name.
func (p *Parser) oldValue() (*ast.CurrentValue, bool) {
	tok := p.peek()
	if p.updateValues == 0 || tok.Type != token.IDENT || tok.Lexeme != "old" {
		return nil, false
	}
	p.advance()
	return &ast.CurrentValue{Operand: true, Line: tok.Line, Col: tok.Col}, true
}

// dotDotOperandError is the error for the `..` at the cursor written where
// an operand goes.
func (p *Parser) dotDotOperandError() error {
	tok := p.peek()
	return ParseError{Line: tok.Line, Col: tok.Col, Code: DotDotOperandCode,
		Message: "`..` is not a value: write `old` for the value this field holds",
		Hints:   []string{"inside an update, `old` is the value already at the field or key it is written in: `{..user, visits: old + 1}`"},
		Fix:     Replace("Write `old`", tok.Line, tok.Col, tok.Line, tok.Col+2, "old")}
}
