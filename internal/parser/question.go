package parser

import (
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/token"
)

// A postfix `??`, `parse(text)??`, is Nomi's error propagation: on an Ok or
// a Some it is the payload, and on an Err or a None the enclosing function,
// lambda or test returns that value. It is the companion of the postfix
// `!!`, which traps instead, and is parsed in the same position. A lone `?`
// is no operator (the lexer's ILLEGAL token says so), and a lone `!` where
// an unwrap could be written is diagnosed here.

// isPostfixMark reports whether t can be written against an operand as a
// postfix mark: `!!`, `??`, or the lone `!` postfixMarkError rejects.
func isPostfixMark(t token.TokenType) bool {
	return t == token.BANGBANG || t == token.QUESTION || t == token.BANG
}

// postfixMarkError is the error at op, a postfix mark written right after
// prev, or nil when op is a `!!` or a `??` written against an operand. Two
// try operators in a row need parentheses, so the second is an error,
// quoting the two as written.
func postfixMarkError(prev, op token.Token) error {
	if op.Type == token.BANG {
		return errorAt(op.Line, op.Col, "`!` is not an operator: to unwrap, write `!!`")
	}
	if prev.Type == token.BANGBANG || prev.Type == token.QUESTION {
		return errorAt(op.Line, op.Col, "two try operators in a row need parentheses: write `(value%s)%s`", prev.Lexeme, op.Lexeme)
	}
	return nil
}

// isPipe reports whether n is a pipe, so a `??` after it is a stage.
func isPipe(n ast.Node) bool {
	b, ok := n.(*ast.Binary)
	return ok && b.Op == "|>"
}
