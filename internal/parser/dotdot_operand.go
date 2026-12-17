package parser

// DotDotOperandCode is the diagnostic code of the error for a `..` written
// where an operand goes, `visits: .. + 1` or `rename(..)`. A `..` is a
// spread, a rest pattern or a range's operator, never a value: the value
// already at a field or key of an update is written `old` (spec §4
// *Struct Updates*).
const DotDotOperandCode = "dotdot-operand"

// dotDotOperandError is the error for the `..` at the cursor written where
// an operand goes.
func (p *Parser) dotDotOperandError() error {
	tok := p.peek()
	return ParseError{Line: tok.Line, Col: tok.Col, Code: DotDotOperandCode,
		Message: "`..` is not a value: write `old` for the value this field holds",
		Hints:   []string{"inside an update, `old` is the value already at the field or key it is written in: `{..user, visits: old + 1}`"},
		Fix:     Replace("Write `old`", tok.Line, tok.Col, tok.Line, tok.Col+2, "old")}
}
