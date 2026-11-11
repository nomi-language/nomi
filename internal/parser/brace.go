package parser

import (
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/token"
)

// braceOpensStruct reports whether the `{` at offset from the cursor opens
// an anonymous struct literal rather than a block, where an expression
// starts and either could (spec §3 *Braces*). The body of an `if`, a `fn`,
// a `case` and the other forms that always take a block never asks.
//
// Past the `{` and any line breaks and comments:
//
//   - `..` opens a struct update, `{..base, f: v}`;
//   - a name and a `,` open a struct, `{a, b: 2}` (an error the struct
//     literal's parser reports, since a field is written `a:`);
//   - a name and a `:` open a struct, `{a: 1}`, `{a:}`, unless an `=` sits
//     at the top level before the next `,` or `}`, which makes the name
//     an annotated binding, the first statement of a block:
//     `{ total: Int = 0 ... }`;
//   - anything else, `{}` included, opens a block.
//
// The top level skips what parentheses, brackets, braces and a string's
// interpolations hold, and a type's arguments, a `<` right after a type
// name (`Map<String, Int>`) to its `>`. The `=` is the binding's alone:
// `==`, `=>`, `<=`, `>=`, `!=` and `..=` are tokens of their own, and the
// `=` of an `if`'s pattern condition, between the `if` and its body's `{`,
// is the condition's (`{f: if Some(n) = m { n } else { 0 }}`).
//
// tree-sitter-nomi's scanner (scan_struct_brace) makes the same choice
// over characters, and TestTreeSitterParsesWhatTheParserAccepts holds the
// two together.
func (p *Parser) braceOpensStruct(offset int) bool {
	i := p.pos + offset
	if i >= len(p.tokens) || p.tokens[i].Type != token.LBRACE {
		return false
	}
	i++
	for i < len(p.tokens) {
		switch p.tokens[i].Type {
		case token.NEWLINE, token.COMMENT, token.BLANK_LINE:
			i++
			continue
		}
		break
	}
	if i >= len(p.tokens) {
		return false
	}
	switch p.tokens[i].Type {
	case token.DOTDOT:
		return true
	case token.IDENT:
	default:
		return false
	}
	if i+1 >= len(p.tokens) {
		return false
	}
	switch p.tokens[i+1].Type {
	case token.COMMA:
		return true
	case token.COLON:
	default:
		return false
	}
	depth, angles := 0, 0
	ifHead := false // between a top-level `if` and its body's `{`
	for j := i + 2; j < len(p.tokens); j++ {
		t := p.tokens[j]
		switch t.Type {
		case token.IF:
			if depth == 0 {
				ifHead = true
			}
		case token.LBRACE:
			if depth == 0 {
				ifHead = false
			}
			depth++
		case token.LPAREN, token.LBRACKET, token.STRING_START, token.TRIPLE_STRING_START:
			depth++
		case token.RPAREN, token.RBRACKET, token.STRING_END, token.TRIPLE_STRING_END:
			depth--
		case token.RBRACE:
			if depth == 0 && angles == 0 {
				return true
			}
			depth--
		case token.LT:
			if prev := p.tokens[j-1]; prev.Type == token.TYPE_IDENT && adjacent(prev, t) {
				angles++
			}
		case token.GT:
			if angles > 0 {
				angles--
			}
		case token.COMMA:
			if depth == 0 && angles == 0 {
				return true
			}
		case token.EQ:
			if depth == 0 && angles == 0 && !ifHead {
				return false
			}
		case token.EOF:
			return true
		}
		if depth < 0 {
			return true
		}
	}
	return true
}

// punColonEnds reports whether the `:` just consumed after a field or
// argument name ends the item, `name:`, which is `name: name`: the next
// token past line breaks and comments is a `,` or close.
func (p *Parser) punColonEnds(close token.TokenType) bool {
	for i := p.pos; i < len(p.tokens); i++ {
		switch p.tokens[i].Type {
		case token.NEWLINE, token.COMMENT, token.BLANK_LINE:
			continue
		case token.COMMA:
			return true
		default:
			return p.tokens[i].Type == close
		}
	}
	return false
}

// punColonEndsAt is punColonEnds for the `:` at offset from the cursor,
// not yet consumed.
func (p *Parser) punColonEndsAt(offset int, close token.TokenType) bool {
	saved := p.pos
	p.pos += offset + 1
	defer func() { p.pos = saved }()
	return p.punColonEnds(close)
}

// canStartPattern reports whether the token at the cursor can begin a
// pattern: one canStartPatternAssertion names, or a `{` that opens a struct
// pattern, `{x:, y:}`, by braceOpensStruct's rule.
func (p *Parser) canStartPattern() bool {
	if p.atEnd() {
		return false
	}
	t := p.peek().Type
	return canStartPatternAssertion(t) || t == token.LBRACE && p.braceOpensStruct(0)
}

// dotBraceError is the error at a `.{`, the `.` at dot: an anonymous
// struct, its type and its pattern open with the brace alone. The fix
// drops the dot.
func dotBraceError(dot token.Token) error {
	return ParseError{Line: dot.Line, Col: dot.Col,
		Message: "an anonymous struct is written with its brace alone, `{x: 1}`, with no `.`",
		Fix:     Replace("Drop the `.`", dot.Line, dot.Col, dot.Line, dot.Col+1, "")}
}

// barePunError is the error at a field written as its name alone, `P{a}`:
// a punned field is `a:`, which is `a: a`. head is the literal's or
// pattern's name, empty for an anonymous one. The fix writes the `:`.
func barePunError(field token.Token, head string) ParseError {
	name := field.Lexeme
	return ParseError{Line: field.Line, Col: field.Col,
		Message: "a field is written `" + name + ": value`, or `" + name + ":` for `" + name + ": " + name + "`",
		Hints:   []string{"write `" + head + "{" + name + ":}`"},
		Fix:     Replace("Write `"+name+":`", field.Line, field.Col+len(name), field.Line, field.Col+len(name), ":")}
}

// nameOnlyBlock records a soft error at a block that begins an expression
// and holds a bare name alone on one line, `{article}`: its value is the
// name, so the block is never needed, and it is almost always a struct
// written without its field's colon, `{article:}` (spec §3 *Braces*). A
// body, the block after `fn`, `if` or `else`, is no expression and never
// asks. A block over several lines is no pun: `nomi fmt` writes a lambda's
// one-name body that way when the lambda's parameters carry a comment. The
// fix writes the colon.
func (p *Parser) nameOnlyBlock(b *ast.Block) {
	if len(b.Stmts) != 1 || b.EndLine != b.Line {
		return
	}
	stmt := b.Stmts[0]
	if es, ok := stmt.(*ast.ExprStmt); ok {
		stmt = es.Expr
	}
	id, ok := stmt.(*ast.Ident)
	if !ok {
		return
	}
	n := id.Name
	p.softError(ParseError{Line: b.Line, Col: b.Col,
		Message: "`{" + n + "}` is a block whose value is `" + n + "`; write `" + n + "`, or `{" + n + ":}` for a struct with the field `" + n + "`",
		Fix:     Replace("Write `{"+n+":}`", id.Line, id.Col+len(n), id.Line, id.Col+len(n), ":")})
}

// fieldColon reads what follows a field name the cursor is just past, in a
// struct literal or pattern. A `:` is left for the caller to consume, and
// pun is false. A field written as its name alone, when a separator or the
// close follows, is barePunError, recorded as a soft error: the parse goes
// on as though the `:` were written, pun is true, and every bare field of a
// file is reported in one pass. Anything else is a missing separator, as
// in `Point{x = 1}`, returned as err.
func (p *Parser) fieldColon(field token.Token, head string) (pun bool, err error) {
	if !p.atEnd() && p.peek().Type == token.COLON {
		return false, nil
	}
	if p.bareFieldEnds() {
		p.softError(barePunError(field, head))
		return true, nil
	}
	return false, missingFieldComma(p.peek(), field.Lexeme)
}

// bareFieldEnds reports whether the token at the cursor ends a field
// written as its name alone: a separator or the close.
func (p *Parser) bareFieldEnds() bool {
	if p.atEnd() {
		return true
	}
	switch p.peek().Type {
	case token.COMMA, token.RBRACE, token.NEWLINE, token.SEMICOLON, token.COMMENT, token.BLANK_LINE, token.EOF:
		return true
	}
	return false
}

// typeHead is how a struct literal's or pattern's name is written, empty
// for an anonymous one.
func typeHead(t ast.TypeExpr) string {
	if t == nil {
		return ""
	}
	return t.TypeString()
}

// emptyAnonStructMessage is the error at an anonymous struct type or
// pattern with no field, `{}`: a `{}` where a value starts is an empty
// block, so no literal could build one.
const emptyAnonStructMessage = "an anonymous struct has at least one field; `{}` is an empty block"
