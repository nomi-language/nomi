package parser

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/token"
)

// FieldShorthandCode is the diagnostic code of the error for a dot and a
// field name where an expression starts, `Iter.map(users, .name)`. Nomi
// has no such shorthand: a function value is a function's name or a lambda
// (spec §7 *Lambdas*), and a leading dot is only a `.Variant`.
const FieldShorthandCode = "field-shorthand"

// fieldShorthandError is the error for the dot at the current token and the
// field names after it, `.name` or `.address.city`, each a name after a
// dot. It names the lambda that reads the same path.
func (p *Parser) fieldShorthandError() error {
	dot := p.peek()
	var path strings.Builder
	for i := 0; p.peekAt(i).Type == token.DOT && p.peekAt(i+1).Type == token.IDENT; i += 2 {
		path.WriteString("." + p.peekAt(i+1).Lexeme)
	}
	written := path.String()
	return ParseError{Line: dot.Line, Col: dot.Col, Code: FieldShorthandCode,
		Message: fmt.Sprintf("Nomi has no `%s` shorthand: to read a field in a function, write a lambda such as `fn x -> x%s`", written, written)}
}
