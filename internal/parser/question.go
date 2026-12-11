package parser

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/token"
)

// A postfix `?`, `parse(text)?`, is Nomi's error propagation: on an Ok or a
// Some it is the payload, and on an Err or a None the enclosing function,
// lambda or test returns that value. It is the companion of the postfix
// `!`, which traps instead, and is parsed in the same position.
//
// Each is written against what it marks, with no space before it. A name
// takes the `?` written right after it (lexer.NameEnd), so `found?` is a
// name and a try on the name is `(found)?`. A `?` after a space would be a
// try that `nomi fmt`, closing the space, turned into a name, so a space
// before either mark is an error. `??` and `!!` are ILLEGAL tokens, whose
// problem the parser reports wherever an expression stands.

// isPostfixMark reports whether t can be written against an operand as a
// postfix mark: `!` or `?`.
func isPostfixMark(t token.TokenType) bool {
	return t == token.BANG || t == token.QUESTION
}

// postfixMarkError is the error at op, a postfix mark written after prev,
// the last token of operand, or nil when op is written against it. Two try
// operators in a row need parentheses, so the second is an error, quoting
// the two as written.
func postfixMarkError(prev, op token.Token, operand ast.Node) error {
	if prev.Type == token.BANG || prev.Type == token.QUESTION {
		return errorAt(op.Line, op.Col, "two try operators in a row need parentheses: write `(value%s)%s`", prev.Lexeme, op.Lexeme)
	}
	if line, col := tokenEndPos(prev); line != op.Line || col != op.Col {
		return spacedMarkError(prev, op, operand)
	}
	return nil
}

// spacedMarkError is the error at op, a postfix mark with a space between it
// and prev, the last token of operand. Its fix closes the space, except
// where prev is a name that would take a `?` written against it: there the
// try is written `(found)?`, and the fix writes that (TryOnRead).
func spacedMarkError(prev, op token.Token, operand ast.Node) error {
	what := "unwraps"
	if op.Type == token.QUESTION {
		what = "propagates"
	}
	endLine, endCol := tokenEndPos(prev)
	e := ParseError{Line: op.Line, Col: op.Col,
		Message: fmt.Sprintf("a postfix `%s` is written against what it %s, with no space before it", op.Lexeme, what)}
	if op.Type != token.QUESTION || prev.Type != token.IDENT || !lexer.TakesQuestionMark(prev.Lexeme) {
		e.Fix = Replace("Remove the space", endLine, endCol, op.Line, op.Col, "")
		return e
	}
	if b, ok := operand.(*ast.Binary); ok && b.Op == "|>" {
		operand = b.Right
	}
	shown := receiverSpelling(operand)
	line, col := readStart(operand)
	if shown == "" || line == 0 {
		e.Hints = []string{"a name takes a `?` written against it, so a try on a name or a field is written in parentheses: `(found)?`"}
		return e
	}
	hint, fix := TryOnRead(shown, Pos{line, col}, Pos{endLine, endCol}, Pos{op.Line, op.Col + len(op.Lexeme)})
	e.Hints, e.Fix = []string{hint}, fix
	return e
}

// readStart is where a name or a field read, as receiverSpelling spells it,
// starts: at its first name. 0, 0 for anything else.
func readStart(n ast.Node) (line, col int) {
	switch v := n.(type) {
	case *ast.Ident:
		return v.Line, v.Col
	case *ast.PlaceholderParam:
		return v.Line, v.Col
	case *ast.FieldAccess:
		return readStart(v.Object)
	}
	return 0, 0
}

// TryOnRead is the help and the fix for a try meant on a name or a field
// read, shown as written (`found`, `resp.body`), that a `?` written against
// it would join instead: the try is written `(found)?`. The read starts at
// start and its last name ends at nameEnd; the fix writes `(` at start and
// replaces nameEnd up to end, the `?` and whatever stands before it, with
// `)?`. The parser gives it for `found ?` and the checker for an unknown
// `found?` where `found` is in scope.
func TryOnRead(shown string, start, nameEnd, end Pos) (string, *Fix) {
	written := "(" + shown + ")?"
	return fmt.Sprintf("to pass up `%s`'s failure, write `%s`", shown, written),
		&Fix{Title: "Write `" + written + "`", Edits: []Edit{
			{Start: start, End: start, Text: "("},
			{Start: nameEnd, End: end, Text: ")?"},
		}}
}

// isPipe reports whether n is a pipe, so a `?` after it is a stage.
func isPipe(n ast.Node) bool {
	b, ok := n.(*ast.Binary)
	return ok && b.Op == "|>"
}
