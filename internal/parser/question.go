package parser

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/token"
)

// A failure is passed up with the keyword `try` and stops the program with
// `must`, each written in front of the expression it acts on: `try
// parse(text)`, `must Map.get(m, k)`, and in a pipe in front of the stage,
// `|> try parse()`. A `?` is part of a name (lexer.NameEnd), so `found?` is
// a name; a `?` no name took, and a `!` that starts no `!=`, are ILLEGAL
// tokens (token.QuestionProblem, token.BangProblem). Written after an
// expression, either is another language's postfix operator, and the
// error says which keyword to write in front instead, with a fix that
// writes it (misplacedMarkError).

// isMark reports whether t is a `?` or a `!` the lexer read as no token of
// Nomi's.
func isMark(t token.Token) bool {
	return t.Type == token.ILLEGAL && (t.Lexeme == "?" || t.Lexeme == "!")
}

// markKeyword is the keyword that does what mark, a `?` or a `!`, does in
// another language: `try` passes a failure up and `must` stops on it.
func markKeyword(mark token.Token) string {
	if mark.Lexeme == "!" {
		return "must"
	}
	return "try"
}

// misplacedMarkError is the error at mark, a `?` or `!` written after
// prev, the last token of what it was meant to act on, which starts at
// front: the keyword goes in front of it. The fix writes the keyword at
// front and removes the mark with any space before it, and puts the two in
// parentheses when a call, a field read or an index follows the mark, next
// (`load()?.name` is `(try load()).name`). With no front (a zero Pos) there
// is no fix.
func misplacedMarkError(prev, mark, next token.Token, front Pos) error {
	keyword := markKeyword(mark)
	e := ParseError{Line: mark.Line, Col: mark.Col,
		Message: fmt.Sprintf("a `%s` after an expression is not an operator: write `%s` in front of it, as in `%s parse(text)`", mark.Lexeme, keyword, keyword)}
	if front.Line == 0 {
		return e
	}
	open, close := keyword+" ", ""
	switch next.Type {
	case token.DOT, token.LPAREN, token.LBRACKET:
		if next.Line == mark.Line && next.Col == mark.Col+len(mark.Lexeme) {
			open, close = "("+keyword+" ", ")"
		}
	}
	endLine, endCol := tokenEndPos(prev)
	e.Fix = &Fix{Title: fmt.Sprintf("Write `%s` in front", keyword), Edits: []Edit{
		{Start: front, End: front, Text: open},
		{Start: Pos{endLine, endCol}, End: Pos{mark.Line, mark.Col + len(mark.Lexeme)}, Text: close},
	}}
	return e
}

// markFront is where the keyword for a mark after operand goes: where the
// operand starts, or a zero Pos when the parser recorded no span for it.
func markFront(operand ast.Node) Pos {
	if hs, ok := operand.(ast.HasSpan); ok && !hs.GetSpan().IsZero() {
		sp := hs.GetSpan()
		return Pos{sp.StartLine, sp.StartCol}
	}
	return Pos{}
}

// TryOnRead is the help and the fix for a try meant on a name or a field
// read, shown as written (`found`, `resp.body`), that a `?` written against
// it joined instead: the try is written `try found`. The read starts at
// start and its last name ends at nameEnd; the fix writes `try ` at start
// and removes nameEnd up to end, the `?`. The checker gives it for an
// unknown `found?` where `found` is in scope.
func TryOnRead(shown string, start, nameEnd, end Pos) (string, *Fix) {
	written := "try " + shown
	return fmt.Sprintf("to pass up `%s`'s failure, write `%s`", shown, written),
		&Fix{Title: "Write `" + written + "`", Edits: []Edit{
			{Start: start, End: start, Text: "try "},
			{Start: nameEnd, End: end, Text: ""},
		}}
}
