package parser

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/token"
)

// A postfix `?`, `parse(text)?`, is Nomi's error propagation: on an Ok or a
// Some it is the payload, and on an Err or a None the enclosing function,
// lambda or test returns that value. It is the companion of the postfix
// `!`, which traps instead, and is parsed in the same position.

// postfixQuestionAllowed reports whether a `?` right after prev follows an
// operand.
func postfixQuestionAllowed(prev token.Token) bool {
	return postfixBangAllowed(prev)
}

// tryIsGone is the error at a `try`, a reserved word.
func tryIsGone(tok token.Token) error {
	return ParseError{Line: tok.Line, Col: tok.Col,
		Message: "`try` is gone; write `expr?`",
		Hints:   []string{"a `?` after an expression propagates its Err or None: `try parse(text)` is `parse(text)?`, and `|> try f()` is `|> f()?`"}}
}

// questionAfterName reports the old spelling of a predicate's name, a `?`
// glued to a name and followed by `(`, `=` or `:` (`empty?(xs)`,
// `ready? = ...`, `check?: True`). A name cannot end in `?`, and a
// `?` there would propagate the name's value, which is never what such
// code means. q is the `?`, the current token.
func (p *Parser) questionAfterName(q token.Token) error {
	prev := p.tokens[p.pos-1]
	if prev.Type != token.IDENT || prev.Line != q.Line || prev.Col+len(prev.Lexeme) != q.Col {
		return nil
	}
	if p.pos+1 >= len(p.tokens) {
		return nil
	}
	next := p.tokens[p.pos+1]
	switch next.Type {
	case token.LPAREN:
		if next.Line != q.Line || next.Col != q.Col+1 {
			return nil
		}
	case token.EQ, token.COLON:
		if next.Line != q.Line {
			return nil
		}
	default:
		return nil
	}
	return QuestionNameError(prev.Lexeme, prev.Line, prev.Col)
}

// QuestionNameError is the error for a name written with a trailing `?`,
// the old predicate spelling, at the name's position.
func QuestionNameError(name string, line, col int) error {
	e := ParseError{Line: line, Col: col + len(name),
		Message: fmt.Sprintf("a name cannot end in `?`: `%s?` is not a name", name)}
	if renamed, ok := RenamedPredicates[name]; ok {
		e.Hints = []string{fmt.Sprintf("the predicate `%s?` is now `%s`", name, renamed)}
	} else {
		e.Hints = []string{fmt.Sprintf("name a predicate for the state it asks about, `is_%s`, or the verb it is, as in `contains`; a `?` after an expression propagates its Err or None", name)}
	}
	return e
}

// RenamedPredicates maps each std predicate's old name, without its `?`, to
// its name now.
var RenamedPredicates = map[string]string{
	"absolute":     "is_absolute",
	"all":          "all",
	"any":          "any",
	"ascii_digit":  "is_ascii_digit",
	"before":       "is_before",
	"bounded":      "is_bounded",
	"closed":       "is_closed",
	"contained_in": "is_contained_in",
	"contains":     "contains",
	"digit":        "is_digit",
	"empty":        "is_empty",
	"ends_with":    "ends_with",
	"equal":        "equal",
	"equal_within": "equal_within",
	"err":          "is_err",
	"exists":       "exists",
	"finite":       "is_finite",
	"has":          "has",
	"infinite":     "is_infinite",
	"iso":          "is_iso",
	"leap_year":    "is_leap_year",
	"letter":       "is_letter",
	"lower":        "is_lower",
	"match":        "matches",
	"nan":          "is_nan",
	"none":         "is_none",
	"not_empty":    "!is_empty",
	"null":         "is_null",
	"ok":           "is_ok",
	"prefix_of":    "is_prefix_of",
	"some":         "is_some",
	"starts_with":  "starts_with",
	"subset":       "is_subset",
	"suffix_of":    "is_suffix_of",
	"upper":        "is_upper",
	"whitespace":   "is_whitespace",
	"zero":         "is_zero",
}
