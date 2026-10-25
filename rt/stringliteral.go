package rt

import (
	"fmt"
	"strconv"
	"strings"
	"unicode"
)

// How a String is written as Nomi source. One table and two encoders serve
// every place a string is shown as code: `String.to_literal`, a String's
// Debug (`dbg`, `io.inspect`, `Debug.inspect`, at any depth), an assertion's
// `values:` row, the debugger's variable view, and the formatter. The lexer
// decodes escapes through DecodeStringEscape, so the two directions read one
// table.

// stringEscapes maps the character after a backslash to the rune it decodes
// to, for the single-character escapes a Nomi string literal has. `\u{HEX}`
// is not single-character, and `\$` is only an escape before `{`; both are
// handled beside the table.
var stringEscapes = map[byte]rune{
	'n':  '\n',
	't':  '\t',
	'\\': '\\',
	'"':  '"',
}

// runeEscapes is stringEscapes reversed.
var runeEscapes = func() map[rune]byte {
	m := make(map[rune]byte, len(stringEscapes))
	for b, r := range stringEscapes {
		m[r] = b
	}
	return m
}()

// DecodeStringEscape answers the rune a single-character escape decodes to
// (after is the character following the backslash) and whether it is one.
func DecodeStringEscape(after byte) (rune, bool) {
	r, ok := stringEscapes[after]
	return r, ok
}

// StringLiteral is s as a Nomi string literal that reads back as s: quoted,
// with `\n`, `\t`, `\\` and `\"` escaped, `\u{...}` for any other rune that
// is not printable (a carriage return is `\u{d}`, NUL `\u{0}`, DEL
// `\u{7f}`), and `${` written `\${`, so nothing in it interpolates. A `$` or
// a `{` alone, a non-ASCII letter and an emoji pass through as they are.
func StringLiteral(s string) string {
	var b strings.Builder
	b.Grow(len(s) + 2)
	b.WriteByte('"')
	writeStringLiteralBody(&b, s, true)
	b.WriteByte('"')
	return b.String()
}

// StringLiteralBody is StringLiteral's escaping without the quotes and
// without the `${` rule, for a writer that places the text inside a literal
// it is building and decides interpolation openers itself (the formatter).
func StringLiteralBody(s string) string {
	var b strings.Builder
	b.Grow(len(s))
	writeStringLiteralBody(&b, s, false)
	return b.String()
}

func writeStringLiteralBody(b *strings.Builder, s string, openers bool) {
	for i, r := range s {
		if esc, ok := runeEscapes[r]; ok {
			b.WriteByte('\\')
			b.WriteByte(esc)
		} else if r == '$' && openers && i+1 < len(s) && s[i+1] == '{' {
			b.WriteString(`\$`)
		} else if unicode.IsPrint(r) {
			b.WriteRune(r)
		} else {
			fmt.Fprintf(b, `\u{%x}`, r)
		}
	}
}

// UnquoteStringLiteral is StringLiteral's inverse: the String a text that
// StringLiteral wrote reads back as, or false when text is not one (an
// assertion row that is not a String's). It reads the escapes StringLiteral
// writes and no others; the lexer reads the whole literal syntax.
func UnquoteStringLiteral(text string) (string, bool) {
	if len(text) < 2 || text[0] != '"' || text[len(text)-1] != '"' {
		return "", false
	}
	body := text[1 : len(text)-1]
	var b strings.Builder
	b.Grow(len(body))
	for i := 0; i < len(body); i++ {
		c := body[i]
		if c == '"' {
			return "", false
		}
		if c != '\\' {
			b.WriteByte(c)
			continue
		}
		i++
		if i >= len(body) {
			return "", false
		}
		after := body[i]
		if r, ok := stringEscapes[after]; ok {
			b.WriteRune(r)
			continue
		}
		switch {
		case after == '$' && i+1 < len(body) && body[i+1] == '{':
			b.WriteByte('$')
		case after == 'u' && i+1 < len(body) && body[i+1] == '{':
			end := strings.IndexByte(body[i+2:], '}')
			if end < 1 || end > 6 {
				return "", false
			}
			n, err := strconv.ParseUint(body[i+2:i+2+end], 16, 32)
			if err != nil || n > unicode.MaxRune || (n >= 0xD800 && n <= 0xDFFF) {
				return "", false
			}
			b.WriteRune(rune(n))
			i += 2 + end
		default:
			return "", false
		}
	}
	return b.String(), true
}
