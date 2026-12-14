package lexer

import (
	"github.com/nomi-language/nomi/internal/strlit"
	"github.com/nomi-language/nomi/internal/token"
	"sort"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"
)

// Lex tokenizes the source string into a slice of tokens.
//
// A shebang line (see Shebang) yields no token: it is for the operating
// system, not part of the program. The lexer still steps over it, so every
// token after it keeps its source line and column.
//
// The token slice starts at one token per six bytes of source, about what
// the stdlib averages (7.6), so a file lexes with at most one regrowth. From a
// capacity of 64 the 45k-token stdlib regrew a slice of 88-byte tokens about
// ten times per file, which was 6 MB of copying and 40% of Lex's time.
func Lex(source string) []token.Token {
	l := &lexer{
		source: source,
		tokens: make([]token.Token, 0, len(source)/6+16),
		line:   1,
		col:    1,
	}
	for range len(Shebang(source)) {
		l.advance()
	}
	l.scan()
	return l.tokens
}

// Shebang returns the source's `#!` interpreter line without its line
// ending, or "" when there is none. Only the first line can be one: `#!`
// must start at byte offset 0. Anywhere else `#!` is a lexical error.
func Shebang(source string) string {
	if !strings.HasPrefix(source, "#!") {
		return ""
	}
	line, _, _ := strings.Cut(source, "\n")
	return strings.TrimSuffix(line, "\r")
}

// IsComplete checks whether the input appears to be a complete expression,
// suitable for the REPL to decide whether to evaluate or continue reading.
// Returns false if there are unclosed delimiters or the last token cannot
// end a statement (e.g., trailing operators, pipes, commas).
func IsComplete(source string) bool {
	if source == "" {
		return true
	}
	tokens := Lex(source)

	// Check for unclosed delimiters
	depth := 0
	for _, tok := range tokens {
		switch tok.Type {
		case token.LPAREN, token.LBRACKET, token.LBRACE:
			depth++
		case token.RPAREN, token.RBRACKET, token.RBRACE:
			depth--
		}
	}
	if depth > 0 || openBodies(tokens) > 0 {
		return false
	}

	// Find last non-EOF, non-NEWLINE, non-trivia token
	for i := len(tokens) - 1; i >= 0; i-- {
		tok := tokens[i]
		switch tok.Type {
		case token.EOF, token.NEWLINE, token.COMMENT, token.TEST_PROMPT, token.BLANK_LINE:
			continue
		case token.ILLEGAL:
			// A string that may span lines and is still open continues on
			// the next line; any other malformed token is reported now.
			return tok.Problem != unterminatedRaw && tok.Problem != unterminatedTriple
		}
		return canEndStatement(tok.Type)
	}
	// No real tokens: empty or whitespace.
	return true
}

// openBodies counts the bodies tokens open and do not close with `end`, by
// the tokens alone: a declaration keyword (`fn name(`, `struct`, `enum`,
// `interface`, `impl`, `test`) starting a line or after a modifier
// (IsVisibilityModifier, `opaque`), `case`, `begin`, and a
// `then`, a lambda's `->`, a binding's `else` or `import` that ends its
// line, and a `concurrent` block's head starting a line (ConcurrentHead). A
// REPL reads on until each has its `end`.
func openBodies(tokens []token.Token) int {
	type opener struct{ then, iface bool }
	var open []opener
	endsLine := func(i int) bool {
		if i+1 >= len(tokens) {
			return true
		}
		n := tokens[i+1]
		return n.Type == token.NEWLINE || n.Type == token.COMMENT || n.Type == token.EOF || n.Line > tokens[i].Line
	}
	startsLine := func(i int) bool {
		return i == 0 || tokens[i-1].Line < tokens[i].Line || IsVisibilityModifier(tokens[i-1], tokens[i]) || tokens[i-1].Type == token.OPAQUE
	}
	for i, t := range tokens {
		switch t.Type {
		case token.END:
			if len(open) > 0 {
				open = open[:len(open)-1]
			}
		case token.CASE, token.BEGIN:
			open = append(open, opener{})
		case token.THEN:
			if endsLine(i) && (i == 0 || tokens[i-1].Type != token.PIPE) {
				open = append(open, opener{then: true})
			}
		case token.ELSE:
			if endsLine(i) && (len(open) == 0 || !open[len(open)-1].then) {
				open = append(open, opener{})
			}
		case token.ARROW:
			if !endsLine(i) {
				continue
			}
			for j := i - 1; j >= 0 && tokens[j].Line == t.Line; j-- {
				if tokens[j].Type == token.FN {
					open = append(open, opener{})
					break
				}
			}
		case token.STRUCT, token.ENUM, token.INTERFACE, token.IMPL, token.TEST:
			if startsLine(i) {
				open = append(open, opener{iface: t.Type == token.INTERFACE})
			}
		case token.FN:
			inIface := len(open) > 0 && open[len(open)-1].iface
			if !inIface && startsLine(i) && i+2 < len(tokens) && tokens[i+1].Type == token.IDENT &&
				(tokens[i+2].Type == token.LPAREN || tokens[i+2].Type == token.LT) {
				open = append(open, opener{})
			}
		case token.IMPORT:
			if endsLine(i) {
				open = append(open, opener{})
			}
		case token.IDENT:
			if _, block := ConcurrentHead(tokens, i); block && startsLine(i) || t.Lexeme == "group" && endsLine(i) && startsLine(i) {
				open = append(open, opener{})
			}
			if t.Lexeme == "group" && startsLine(i) && i+1 < len(tokens) && tokens[i+1].Line == t.Line &&
				(tokens[i+1].Type == token.STRING_LITERAL || tokens[i+1].Type == token.STRING_START) {
				open = append(open, opener{})
			}
		}
	}
	return len(open)
}

type lexer struct {
	source             string
	tokens             []token.Token
	pos                int
	line               int
	col                int
	inTestPromptedLine bool
}

func (l *lexer) scan() {
	for !l.atEnd() {
		before := len(l.tokens)
		l.scanToken()
		// A string literal's Lexeme is its value, not its source text, so
		// its end is where the step that read it stopped.
		if n := len(l.tokens); n > before && endsAtCursor(l.tokens[n-1].Type) {
			l.tokens[n-1].EndCol = l.col
			if l.line != l.tokens[n-1].Line {
				l.tokens[n-1].EndLine = l.line
			}
		}
	}
	l.emit(token.EOF, "")
}

func (l *lexer) scanToken() {
	ch := l.peek()

	switch {
	case ch == '\n':
		l.scanNewline()
	case ch == ' ' || ch == '\t' || ch == '\r':
		l.advance()
	case ch == '/' && l.peekAt(1) == '/':
		l.scanLineComment()
	case ch == '"':
		l.scanString("")
	case ch == '`':
		l.scanRawBacktick("")
	case ch == '\'':
		l.scanCodepoint()
	case isDigit(ch):
		l.scanNumber()
	case isIdentStart(ch):
		l.scanIdentifier()
	default:
		l.scanOperatorOrDelimiter()
	}
}

// --- Newlines ---

func (l *lexer) scanNewline() {
	line, col := l.line, l.col
	// Consume all consecutive newlines (and whitespace between them),
	// counting how many `\n` characters we saw so we can decide whether
	// a blank line (2+ newlines) was present.
	nlCount := 0
	for !l.atEnd() {
		ch := l.peek()
		if ch == '\n' {
			nlCount++
			l.advance()
		} else if ch == ' ' || ch == '\t' || ch == '\r' {
			l.advance()
		} else {
			break
		}
	}
	if nlCount > 0 {
		l.inTestPromptedLine = false
	}
	// Find the last non-COMMENT token to decide whether to emit NEWLINE.
	// Trailing COMMENT tokens (from `// ...` on the preceding line) should not
	// suppress a newline that would otherwise be emitted.
	lastIdx := len(l.tokens) - 1
	for lastIdx >= 0 && (l.tokens[lastIdx].Type == token.COMMENT || l.tokens[lastIdx].Type == token.TEST_PROMPT) {
		lastIdx--
	}
	// Only emit NEWLINE if previous token can end a statement
	// and the next token is not |> (pipe continuation).
	// BLANK_LINE emission follows the same gate: blank lines only matter
	// between statements, not inside expressions (multi-line calls,
	// list literals, etc.) where the formatter handles layout itself.
	if lastIdx >= 0 && canEndStatement(l.tokens[lastIdx].Type) {
		if !l.atEnd() {
			nextPos := l.nextTokenStartPosAfterPrompt()
			next := byte(0)
			nextNext := byte(0)
			if nextPos < len(l.source) {
				next = l.source[nextPos]
			}
			if nextPos+1 < len(l.source) {
				nextNext = l.source[nextPos+1]
			}
			// Suppress newline before pipe continuation or closing delimiters
			if (next == '|' && nextNext == '>') || next == ')' || next == ']' {
				return
			}
			// A comparison or boolean operator cannot start an expression,
			// so a line that starts with one continues the expression above.
			if startsContinuationOperator(l.source[nextPos:]) {
				return
			}
		}
		l.tokens = append(l.tokens, token.Token{Type: token.NEWLINE, Lexeme: "\n", Line: line, Col: col})
		// A run of 2+ newlines represents a blank line separator between
		// statements. Emit at most one BLANK_LINE token (multi-blank collapse).
		if nlCount >= 2 {
			l.tokens = append(l.tokens, token.Token{Type: token.BLANK_LINE, Lexeme: "", Line: line, Col: col})
		}
	}
}

// startsContinuationOperator reports whether rest, the text where the next
// line starts, begins with a binary operator that no expression starts
// with: `==`, `!=`, `<`, `<=`, `>`, `>=`, `<<<`, `>>>`, `&&&`, `|||`, `^^^`,
// `and`, `or`, `is` or `in`. Such a line
// continues the expression on the line above, as one starting with `|>`
// does. `-` and `!` start expressions too, so a line starting with one
// keeps its line break.
func startsContinuationOperator(rest string) bool {
	switch {
	case strings.HasPrefix(rest, "=="), strings.HasPrefix(rest, "!="):
		return true
	case strings.HasPrefix(rest, "<"), strings.HasPrefix(rest, ">"):
		return true
	case strings.HasPrefix(rest, "&&&"), strings.HasPrefix(rest, "|||"), strings.HasPrefix(rest, "^^^"):
		return true
	}
	for _, word := range []string{"and", "or", "is", "in", "where"} {
		if strings.HasPrefix(rest, word) && (len(rest) == len(word) || !isIdentPart(rest[len(word)])) {
			return true
		}
	}
	return false
}

func (l *lexer) nextTokenStartPosAfterPrompt() int {
	if l.peek() != '/' || l.peekAt(1) != '/' || l.peekAt(2) != '!' || !l.linePrefixIsWhitespace(l.pos) {
		return l.pos
	}
	i := l.pos + 3
	for i < len(l.source) && (l.source[i] == ' ' || l.source[i] == '\t') {
		i++
	}
	return i
}

// --- Comments ---

func (l *lexer) scanLineComment() {
	startLine, startCol := l.line, l.col
	start := l.pos

	if l.peekAt(2) == '!' && l.linePrefixIsWhitespace(start) {
		l.advance()
		l.advance()
		l.advance()
		l.inTestPromptedLine = true
		l.tokens = append(l.tokens, token.Token{
			Type:   token.TEST_PROMPT,
			Lexeme: "//!",
			Line:   startLine,
			Col:    startCol,
		})
		return
	}

	// Skip "//"
	l.advance()
	l.advance()

	// Check for doc comment: "///" but NOT "////" (four slashes is a regular comment)
	if !l.atEnd() && l.peek() == '/' && (l.pos+1 >= len(l.source) || l.source[l.pos+1] != '/') {
		l.advance() // skip third '/'
		textStart := l.pos
		for !l.atEnd() && l.peek() != '\n' {
			l.advance()
		}
		text := strings.TrimSuffix(l.source[textStart:l.pos], "\r")
		l.tokens = append(l.tokens, token.Token{
			Type: token.DOC_COMMENT, Lexeme: text, Line: startLine, Col: startCol,
		})
		return
	}

	// Regular comment — consume to end of line and emit COMMENT token
	for !l.atEnd() && l.peek() != '\n' {
		l.advance()
	}
	l.tokens = append(l.tokens, token.Token{
		Type: token.COMMENT, Lexeme: strings.TrimSuffix(l.source[start:l.pos], "\r"), Line: startLine, Col: startCol,
	})
}

func (l *lexer) linePrefixIsWhitespace(pos int) bool {
	for i := pos - 1; i >= 0; i-- {
		switch l.source[i] {
		case '\n':
			return true
		case ' ', '\t', '\r':
			continue
		default:
			return false
		}
	}
	return true
}

// --- Strings ---

// scanRawBacktick scans a raw backtick string. The cursor is at the
// opening backtick; if tag is non-empty it is a PascalCase typed literal
// tag that was consumed immediately before the backtick.
//
// Backtick strings disable escape processing and `${...}` interpolation.
// When the literal spans multiple lines it uses the same
// indentation rules as triple-quoted strings: a leading newline after the
// opener is stripped, the closing delimiter's indentation anchors body
// indentation stripping, and a final newline before the closer is stripped.
func (l *lexer) scanRawBacktick(tag string) {
	startLine, startCol := l.line, l.col
	stripAttachedPrompts := l.inTestPromptedLine
	l.advance() // consume opening backtick

	l.skipCRBeforeLF()
	if !l.atEnd() && l.peek() == '\n' {
		l.advance()
		if stripAttachedPrompts {
			l.skipAttachedTestPromptPrefix()
		}
	}

	buf := make([]byte, 0, 128)
	for !l.atEnd() {
		ch := l.peek()
		if ch == '`' {
			endLine := l.line
			l.advance()
			endCol := l.col - 1

			if endLine > startLine {
				parts := []tripleStringPart{{isText: true, text: string(buf)}}
				indent := tripleStringMinIndent(parts)
				if lastNL := strings.LastIndex(parts[0].text, "\n"); lastNL >= 0 {
					parts[0].text = parts[0].text[:lastNL]
				}
				content := stripLinesIndent(assembleTripleText(parts), indent, true)

				kind := token.RAW_TRIPLE_STRING_LITERAL
				if tag != "" {
					kind = token.RAW_TAGGED_TRIPLE_STRING_LITERAL
				}
				l.tokens = append(l.tokens, token.Token{Type: kind, Lexeme: content, Tag: tag, Line: startLine, Col: startCol, EndLine: endLine, EndCol: endCol, Indent: len(indent)})
				return
			}

			kind := token.RAW_STRING_LITERAL
			if tag != "" {
				kind = token.RAW_TAGGED_STRING_LITERAL
			}
			l.tokens = append(l.tokens, token.Token{Type: kind, Lexeme: string(buf), Tag: tag, Line: startLine, Col: startCol})
			return
		}
		if ch >= utf8.RuneSelf {
			var ok bool
			if buf, ok = l.takeRune(buf); !ok {
				l.illegalString(invalidUTF8InString, startLine, startCol)
				return
			}
			continue
		}
		if ch == '\r' && l.peekAt(1) == '\n' {
			// A CRLF line end is a line end, as LF is.
			l.advance()
			continue
		}
		buf = append(buf, byte(ch))
		l.advance()
	}
	l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: string(buf),
		Problem: unterminatedRaw, Line: startLine, Col: startCol})
}

// scanString scans a regular (non-raw) single-line string. Cursor sits
// at the opening `"` on entry. If tag is non-empty, the *opener* token
// kind is the tagged variant (TAGGED_STRING_LITERAL or
// TAGGED_STRING_START) carrying Tag; subsequent STRING_PART/STRING_END
// for an interpolated form are kind-shape-identical to the untagged
// case (no Tag on those — only the opener carries it).
func (l *lexer) scanString(tag string) {
	startLine, startCol := l.line, l.col
	openLine, openCol := startLine, startCol

	// Check for triple-quoted string
	if l.peekAt(1) == '"' && l.peekAt(2) == '"' {
		l.scanTripleStringWithMode(false /* raw */, tag)
		return
	}

	// Skip opening quote
	l.advance()

	buf := make([]byte, 0, 32)
	hasInterpolation := false
	firstPart := true
	// The `$name`s of the text being read (token.DollarRef), the byte of
	// text before the cursor (0 at the text's start and after an escape),
	// and where the literal's opening token is once one of its texts
	// holds a `$name`.
	var dollars []token.DollarRef
	prev := byte(0)
	openPos, openTok, anyDollars := l.pos-1, -1, false

	for !l.atEnd() {
		ch := l.peek()

		if ch == '"' {
			// End of string
			l.advance()
			if hasInterpolation {
				// Closing token: STRING_END regardless of tagged-ness.
				// Tag was attached only to the opening START.
				l.tokens = append(l.tokens, token.Token{Type: token.STRING_END, Lexeme: string(buf), Line: startLine, Col: startCol, Dollars: dollars})
			} else {
				kind := token.STRING_LITERAL
				if tag != "" {
					kind = token.TAGGED_STRING_LITERAL
				}
				openTok = len(l.tokens)
				l.tokens = append(l.tokens, token.Token{Type: kind, Lexeme: string(buf), Tag: tag, Line: startLine, Col: startCol, Dollars: dollars})
			}
			if anyDollars || len(dollars) > 0 {
				l.tokens[openTok].Source = l.source[openPos:l.pos]
			}
			return
		}

		if ch == '\\' {
			// Escape sequence
			l.advance()
			if l.atEnd() {
				break
			}
			esc := l.peek()
			l.advance()
			if esc == 'u' {
				if l.peek() != '{' {
					l.illegalString(`\u escape requires braces, e.g. \u{1F600}`, startLine, startCol)
					return
				}
				l.advance() // skip '{'
				hexStart := l.pos
				for !l.atEnd() && l.peek() != '}' {
					l.advance()
				}
				hexStr := l.source[hexStart:l.pos]
				if l.atEnd() || l.peek() != '}' {
					l.illegalString(`unterminated \u{...} escape`, startLine, startCol)
					return
				}
				l.advance() // skip '}'
				// strlit decodes the escape for codepoint literals too: 1-6
				// hex digits naming a scalar value. A surrogate would
				// otherwise be coerced to U+FFFD.
				codepoint, problem := strlit.DecodeUnicodeEscape(hexStr)
				if problem != "" {
					l.illegalString(problem, startLine, startCol)
					return
				}
				buf = append(buf, []byte(string(codepoint))...)
			} else if esc == '$' && l.peek() == '{' {
				// `\${` writes a literal `${`; only that pair needs escaping.
				buf = append(buf, '$')
			} else if r, ok := strlit.DecodeSimple(byte(esc)); ok {
				// Simple escape (\n, \r, \t, \\, \") decoded via the shared strlit
				// table, so the lexer and the formatter's encoder can't drift.
				buf = append(buf, []byte(string(r))...)
			} else {
				// Unknown escape — reject it rather than silently keeping the
				// backslash literal. Valid escapes: \n \r \t \\ \" and \u{HEX}.
				l.illegalString(`invalid escape \`+string(rune(esc)), startLine, startCol)
				return
			}
			prev = 0
			continue
		}

		if ch == '$' && l.peekAt(1) == '{' {
			// Start interpolation
			hasInterpolation = true
			if firstPart {
				kind := token.STRING_START
				if tag != "" {
					kind = token.TAGGED_STRING_START
				}
				openTok = len(l.tokens)
				l.tokens = append(l.tokens, token.Token{Type: kind, Lexeme: string(buf), Tag: tag, Line: startLine, Col: startCol, Dollars: dollars})
				firstPart = false
			} else {
				l.tokens = append(l.tokens, token.Token{Type: token.STRING_PART, Lexeme: string(buf), Line: startLine, Col: startCol, Dollars: dollars})
			}
			anyDollars = anyDollars || len(dollars) > 0
			dollars, prev = nil, 0
			buf = buf[:0]
			l.advance() // skip '$'
			l.advance() // skip '{'

			// Scan tokens inside interpolation until matching '}'
			if !l.scanInterpolation() {
				l.illegalString("unterminated ${...} in a string; close it with }", openLine, openCol)
				return
			}
			startLine, startCol = l.line, l.col
			continue
		}

		if ch >= utf8.RuneSelf {
			var ok bool
			if buf, ok = l.takeRune(buf); !ok {
				l.illegalString(invalidUTF8InString, openLine, openCol)
				return
			}
			prev = 0
			continue
		}
		if ch == '$' && tag == "" {
			dollars = l.noteDollar(dollars, prev)
		}
		buf = append(buf, byte(ch))
		prev = ch
		l.advance()
	}

	l.illegalString(`unterminated string; close it with "`, openLine, openCol)
}

// noteDollar adds to dollars the `$name` at the cursor, a `$` in a
// string's text with prev the byte of text before it: the `$` and the
// identifier after it, when there is one and prev is no `$`, `{` or
// backslash (token.DollarRef).
func (l *lexer) noteDollar(dollars []token.DollarRef, prev byte) []token.DollarRef {
	if prev == '$' || prev == '{' || prev == '\\' || !isIdentStart(l.peekAt(1)) {
		return dollars
	}
	end := l.pos + 2
	for end < len(l.source) && isIdentPart(l.source[end]) {
		end++
	}
	return append(dollars, token.DollarRef{Name: l.source[l.pos+1 : end], Line: l.line, Col: l.col})
}

// invalidUTF8InString is the problem a string literal holding a byte that
// is not UTF-8 reports. A string is text: no escape writes such a byte
// (`\u{...}` names a Unicode scalar value), so nothing, `nomi fmt`
// included, could write the literal back as it was.
const invalidUTF8InString = "a string literal must be UTF-8 text; this one holds a byte that is not UTF-8"

// takeRune appends the multi-byte UTF-8 sequence at the cursor to buf and
// steps over it, or reports false when the bytes there are not UTF-8.
func (l *lexer) takeRune(buf []byte) ([]byte, bool) {
	r, size := utf8.DecodeRuneInString(l.source[l.pos:])
	if r == utf8.RuneError && size <= 1 {
		return buf, false
	}
	buf = append(buf, l.source[l.pos:l.pos+size]...)
	for range size {
		l.advance()
	}
	return buf, true
}

// illegalString ends a string literal at a malformed escape: an ILLEGAL token
// whose Problem is the diagnosis, which the parser reports verbatim as it
// does a malformed codepoint literal's.
func (l *lexer) illegalString(problem string, line, col int) {
	l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: problem, Problem: problem, Line: line, Col: col})
}

// scanCodepoint scans an ASCII codepoint literal, `'a'` or `'\n'`. The cursor
// sits at the opening quote. The body runs to the next unescaped `'` on the
// same line; strlit.DecodeCodepoint decides whether it is one ASCII
// codepoint. A malformed literal becomes an ILLEGAL token carrying the
// diagnosis as its Problem, spanning the whole literal so scanning resumes
// after it.
func (l *lexer) scanCodepoint() {
	startLine, startCol := l.line, l.col
	l.advance() // opening quote
	start := l.pos
	for !l.atEnd() && l.peek() != '\n' && l.peek() != '\'' {
		if l.peek() == '\\' && l.pos+1 < len(l.source) && l.source[l.pos+1] != '\n' {
			l.advance()
		}
		l.advance()
	}
	if l.atEnd() || l.peek() != '\'' {
		l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: "'" + l.source[start:l.pos],
			Problem: "unterminated codepoint literal; close it with '", Line: startLine, Col: startCol})
		return
	}
	body := l.source[start:l.pos]
	l.advance() // closing quote
	if _, problem := strlit.DecodeCodepoint(body); problem != "" {
		l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: "'" + body + "'", Problem: problem, Line: startLine, Col: startCol})
		return
	}
	l.tokens = append(l.tokens, token.Token{Type: token.CODEPOINT_LITERAL, Lexeme: body, Line: startLine, Col: startCol})
}

// scanInterpolation scans the tokens of a `${...}` hole and consumes its
// closing brace. It reports false when the source ends first.
func (l *lexer) scanInterpolation() bool {
	braceDepth := 1
	for !l.atEnd() && braceDepth > 0 {
		ch := l.peek()
		if ch == '{' {
			braceDepth++
			l.emit(token.LBRACE, "{")
			l.advance()
		} else if ch == '}' {
			braceDepth--
			if braceDepth == 0 {
				l.advance() // consume closing brace, don't emit it
				return true
			}
			l.emit(token.RBRACE, "}")
			l.advance()
		} else {
			l.scanToken()
		}
	}
	return false
}

// --- Triple-quoted strings ---

// tripleStringPart holds either a text segment or a placeholder for interpolated tokens.
type tripleStringPart struct {
	isText  bool
	text    string
	dollars []token.DollarRef // the `$name`s of a text segment
	tokens  []token.Token     // interpolated expression tokens
}

// scanTripleStringWithMode scans a triple-quoted string body. The
// `raw` flag controls how `${` and `\${` are handled inside the body:
//
//   - raw=false (regular triple-quoted): `${...}` opens an interpolation
//     slot; `\${` writes a literal `${`. The emitted token kind
//     is TRIPLE_STRING_LITERAL (no interpolation) or
//     TRIPLE_STRING_START/PART/END (with interpolation).
//   - raw=true: both `${` and `\${` are verbatim text. No
//     interpolation slots can appear, so the emitted token kind is
//     always RAW_TRIPLE_STRING_LITERAL — there is no raw interpolation
//     family.
//
// Indentation rules (leading-newline strip, min-indent baseline strip,
// trailing-newline strip) are identical in both modes — the rules
// govern indentation, not escape processing.
//
// If tag is non-empty the *opening* token kind is the tagged variant —
// TAGGED_TRIPLE_STRING_LITERAL/START in regular mode, or
// RAW_TAGGED_TRIPLE_STRING_LITERAL in raw mode (raw-tagged can't be
// interpolated). Subsequent TRIPLE_STRING_PART/END tokens reuse the
// untagged kinds (only the opener carries Tag).
func (l *lexer) scanTripleStringWithMode(raw bool, tag string) {
	startLine, startCol := l.line, l.col
	stripAttachedPrompts := l.inTestPromptedLine
	// Skip opening """
	l.advance()
	l.advance()
	l.advance()

	// Skip leading newline immediately after opening """
	l.skipCRBeforeLF()
	if !l.atEnd() && l.peek() == '\n' {
		l.advance()
		if stripAttachedPrompts {
			l.skipAttachedTestPromptPrefix()
		}
	}

	// Collect all parts (text segments and interpolation token groups)
	var parts []tripleStringPart
	buf := make([]byte, 0, 128)
	hasInterpolation := false
	// The `$name`s of the text being read and the byte of text before the
	// cursor, as scanString keeps them.
	var dollars []token.DollarRef
	prev := byte(0)

	for !l.atEnd() {
		ch := l.peek()

		// Check for closing """
		if ch == '"' && l.peekAt(1) == '"' && l.peekAt(2) == '"' {
			parts = append(parts, tripleStringPart{isText: true, text: string(buf), dollars: dollars})
			l.advance()
			l.advance()
			l.advance()
			endLine, endCol := l.line, l.col-1

			// Determine the strip baseline (Java JEP 378 semantics): the
			// minimum leading whitespace across all non-blank body lines,
			// including the closing-delimiter line.
			indent := tripleStringMinIndent(parts)

			// Remove trailing indent line from last text part
			for i := len(parts) - 1; i >= 0; i-- {
				if parts[i].isText {
					if lastNL := strings.LastIndex(parts[i].text, "\n"); lastNL >= 0 {
						parts[i].text = parts[i].text[:lastNL]
					}
					break
				}
			}

			// Emit tokens with indentation stripped from text parts.
			// The TRIPLE_STRING_* / RAW_TRIPLE_STRING_LITERAL token
			// kinds carry the source-form discriminator (vs single-line
			// STRING_*, RAW_STRING_LITERAL) end-to-end so the parser
			// can flag the resulting AST node as triple-quoted/raw and
			// the formatter can round-trip the source form.
			if raw {
				// Raw triple: a single literal token; no interpolation
				// is possible (the loop never produced interpolation
				// parts because `${` is literal in raw mode).
				full := assembleTripleText(parts)
				content := stripLinesIndent(full, indent, true)
				kind := token.RAW_TRIPLE_STRING_LITERAL
				if tag != "" {
					kind = token.RAW_TAGGED_TRIPLE_STRING_LITERAL
				}
				l.tokens = append(l.tokens, token.Token{Type: kind, Lexeme: content, Tag: tag, Line: startLine, Col: startCol, EndLine: endLine, EndCol: endCol})
				return
			}
			if !hasInterpolation {
				full := assembleTripleText(parts)
				content := stripLinesIndent(full, indent, true)
				kind := token.TRIPLE_STRING_LITERAL
				if tag != "" {
					kind = token.TAGGED_TRIPLE_STRING_LITERAL
				}
				l.tokens = append(l.tokens, token.Token{Type: kind, Lexeme: content, Tag: tag, Line: startLine, Col: startCol, EndLine: endLine, EndCol: endCol, Indent: len(indent), Dollars: dollars})
			} else {
				firstText := true
				// Track whether the *next* text part begins at a line
				// start. Initially true (the body's first text follows
				// the opening `"""\n`). After an interpolation slot,
				// the next text part continues mid-line — its leading
				// bytes are user content, not indent. After a text
				// part whose final char is `\n`, the following part
				// begins at a line start again.
				nextAtLineStart := true
				for _, p := range parts {
					if p.isText {
						stripped := stripLinesIndent(p.text, indent, nextAtLineStart)
						if firstText {
							kind := token.TRIPLE_STRING_START
							tt := tag
							if tag != "" {
								kind = token.TAGGED_TRIPLE_STRING_START
							} else {
								tt = ""
							}
							l.tokens = append(l.tokens, token.Token{Type: kind, Lexeme: stripped, Tag: tt, Line: startLine, Col: startCol, EndLine: endLine, EndCol: endCol, Indent: len(indent), Dollars: p.dollars})
							firstText = false
						} else {
							l.tokens = append(l.tokens, token.Token{Type: token.TRIPLE_STRING_PART, Lexeme: stripped, Line: startLine, Col: startCol, EndLine: endLine, EndCol: endCol, Dollars: p.dollars})
						}
						// Update nextAtLineStart for whatever text part
						// follows. Subsequent parts after this text are
						// either interpolation tokens (which don't
						// affect line-start status — see below) or
						// another text part (rare but possible if two
						// adjacent slots produce empty interpolation —
						// not a real shape today).
						if strings.HasSuffix(p.text, "\n") {
							nextAtLineStart = true
						} else {
							nextAtLineStart = false
						}
					} else {
						l.tokens = append(l.tokens, p.tokens...)
						// After an interpolation slot the next text
						// part begins mid-line.
						nextAtLineStart = false
					}
				}
				// Change the last text token from TRIPLE_STRING_START/
				// TAGGED_TRIPLE_STRING_START/TRIPLE_STRING_PART to
				// TRIPLE_STRING_END (the END token is shape-identical
				// regardless of tagged-ness — only the opener carries
				// the tag).
				for i := len(l.tokens) - 1; i >= 0; i-- {
					tt := l.tokens[i].Type
					if tt == token.TRIPLE_STRING_START || tt == token.TAGGED_TRIPLE_STRING_START || tt == token.TRIPLE_STRING_PART {
						l.tokens[i].Type = token.TRIPLE_STRING_END
						break
					}
				}
			}
			return
		}

		if !raw && ch == '\\' && l.peekAt(1) == '$' && l.peekAt(2) == '{' {
			// `\${` writes a literal `${` (regular triple only). It is the
			// one backslash sequence a triple-quoted string reads.
			buf = append(buf, '$', '{')
			l.advance()
			l.advance()
			l.advance()
			prev = 0
			continue
		}

		if !raw && ch == '$' && l.peekAt(1) == '{' {
			// Start interpolation (regular triple only — raw treats
			// `${` as verbatim text).
			parts = append(parts, tripleStringPart{isText: true, text: string(buf), dollars: dollars})
			dollars, prev = nil, 0
			buf = buf[:0]
			hasInterpolation = true
			l.advance() // skip '$'
			l.advance() // skip '{'

			// Capture interpolation tokens
			savedLen := len(l.tokens)
			if !l.scanInterpolation() {
				l.tokens = l.tokens[:savedLen]
				l.illegalString("unterminated ${...} in a triple-quoted string; close it with }", startLine, startCol)
				return
			}
			interpTokens := make([]token.Token, len(l.tokens)-savedLen)
			copy(interpTokens, l.tokens[savedLen:])
			l.tokens = l.tokens[:savedLen]
			parts = append(parts, tripleStringPart{isText: false, tokens: interpTokens})
			continue
		}

		if ch >= utf8.RuneSelf {
			var ok bool
			if buf, ok = l.takeRune(buf); !ok {
				l.illegalString(invalidUTF8InString, startLine, startCol)
				return
			}
			prev = 0
			continue
		}
		// No escape processing — backslashes are literal in both
		// regular and raw triple-quoted strings.
		if ch == '\r' && l.peekAt(1) == '\n' {
			// A CRLF line end is a line end, as LF is.
			l.advance()
			continue
		}
		if ch == '$' && !raw && tag == "" {
			dollars = l.noteDollar(dollars, prev)
		}
		buf = append(buf, byte(ch))
		prev = ch
		l.advance()
		if stripAttachedPrompts && ch == '\n' {
			l.skipAttachedTestPromptPrefix()
		}
	}

	l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: string(buf),
		Problem: unterminatedTriple, Line: startLine, Col: startCol})
}

// The problems of a raw or triple-quoted string still open at the end of
// the source, which IsComplete reads as an input that continues.
const (
	unterminatedRaw    = "unterminated raw string; close it with `"
	unterminatedTriple = `unterminated triple-quoted string; close it with """`
)

// skipCRBeforeLF steps over the CR of a CRLF line end, so a multi-line
// string in a file saved with CRLF (Git's checkout on Windows) holds the
// text it holds with LF.
func (l *lexer) skipCRBeforeLF() {
	if !l.atEnd() && l.peek() == '\r' && l.peekAt(1) == '\n' {
		l.advance()
	}
}

func (l *lexer) skipAttachedTestPromptPrefix() bool {
	pos := l.pos
	for pos < len(l.source) && (l.source[pos] == ' ' || l.source[pos] == '\t' || l.source[pos] == '\r') {
		pos++
	}
	if pos+2 >= len(l.source) || l.source[pos] != '/' || l.source[pos+1] != '/' || l.source[pos+2] != '!' {
		return false
	}
	for l.pos < pos+3 {
		l.advance()
	}
	if !l.atEnd() && (l.peek() == ' ' || l.peek() == '\t') {
		l.advance()
	}
	return true
}

// tripleStringMinIndent computes the strip baseline as the minimum leading
// whitespace across all non-blank body lines, including the closing-delimiter
// line. Blank (whitespace-only) lines are excluded from the calculation but
// their content is stripped per the computed baseline.
func tripleStringMinIndent(parts []tripleStringPart) string {
	// Concatenate all text parts into the body content. Note that
	// interpolation segments split text at the boundary; for indent
	// purposes we treat the concatenated text as the body. The final
	// line of the concatenated text is always the closing-delimiter
	// line (everything after the last '\n' before the closing """).
	var b strings.Builder
	for _, p := range parts {
		if p.isText {
			b.WriteString(p.text)
		}
	}
	lines := strings.Split(b.String(), "\n")
	var minIndent string
	seen := false
	for i, line := range lines {
		isLast := i == len(lines)-1
		ind := extractIndent(line)
		// Blank (empty or whitespace-only) lines are excluded from the
		// min calc, except the closing-delimiter line which is always
		// included (it anchors the baseline even when its indent is
		// shorter than the body's).
		if !isLast && (line == "" || ind == line) {
			continue
		}
		if !seen || len(ind) < len(minIndent) {
			minIndent = ind
			seen = true
		}
	}
	if !seen {
		return ""
	}
	return minIndent
}

// assembleTripleText concatenates all text parts (for non-interpolated case).
func assembleTripleText(parts []tripleStringPart) string {
	var b strings.Builder
	for _, p := range parts {
		if p.isText {
			b.WriteString(p.text)
		}
	}
	return b.String()
}

// stripLinesIndent removes up to len(indent) leading whitespace characters
// from each line in s, matching characters from the indent prefix. Lines
// that contributed to the min-indent baseline have at least this prefix and
// are stripped fully; blank lines with less leading whitespace are stripped
// of whatever they have (rather than left untouched, which would drag stray
// spaces into the body content).
//
// `firstAtLineStart` controls whether s's first line is treated as the
// start of a body line (true) or a continuation of the prior line (false).
// Text parts that follow a `${...}` interpolation slot continue mid-line
// in the source; their leading bytes are NOT indent and must not be
// stripped. Subsequent lines (after a `\n` inside s) are always treated
// as line starts and stripped per the baseline regardless of this flag.
func stripLinesIndent(s string, indent string, firstAtLineStart bool) string {
	if indent == "" {
		return s
	}
	lines := strings.Split(s, "\n")
	for i, line := range lines {
		if i == 0 && !firstAtLineStart {
			continue
		}
		n := 0
		for n < len(indent) && n < len(line) && line[n] == indent[n] {
			n++
		}
		lines[i] = line[n:]
	}
	return strings.Join(lines, "\n")
}

func extractIndent(line string) string {
	for i := 0; i < len(line); i++ {
		if line[i] != ' ' && line[i] != '\t' {
			return line[:i]
		}
	}
	return line // entire line is whitespace
}

// --- Numbers ---

func (l *lexer) scanNumber() {
	startLine, startCol := l.line, l.col
	start := l.pos
	isFloat := false

	if l.peek() == '0' && l.pos+1 < len(l.source) {
		next := l.source[l.pos+1]
		if next == 'x' || next == 'X' {
			l.advance() // '0'
			l.advance() // 'x'
			for !l.atEnd() && (isHexDigit(l.peek()) || l.peek() == '_') {
				l.advance()
			}
			l.number(token.INT, percentInBase10, start, startLine, startCol)
			return
		}
		if next == 'b' || next == 'B' {
			l.advance() // '0'
			l.advance() // 'b'
			for !l.atEnd() && (l.peek() == '0' || l.peek() == '1' || l.peek() == '_') {
				l.advance()
			}
			l.number(token.INT, percentInBase10, start, startLine, startCol)
			return
		}
		if next == 'o' || next == 'O' {
			l.advance() // '0'
			l.advance() // 'o'
			for !l.atEnd() && ((l.peek() >= '0' && l.peek() <= '7') || l.peek() == '_') {
				l.advance()
			}
			l.number(token.INT, percentInBase10, start, startLine, startCol)
			return
		}
	}

	// Decimal integer or float
	for !l.atEnd() && (isDigit(l.peek()) || l.peek() == '_') {
		l.advance()
	}

	// Check for '.' (float)
	if !l.atEnd() && l.peek() == '.' && l.pos+1 < len(l.source) && isDigit(l.source[l.pos+1]) {
		isFloat = true
		l.advance() // '.'
		for !l.atEnd() && (isDigit(l.peek()) || l.peek() == '_') {
			l.advance()
		}
	}

	// Check for 'e'/'E' (scientific notation)
	hasExponent := false
	if !l.atEnd() && (l.peek() == 'e' || l.peek() == 'E') {
		isFloat = true
		hasExponent = true
		l.advance()
		if !l.atEnd() && (l.peek() == '+' || l.peek() == '-') {
			l.advance()
		}
		for !l.atEnd() && (isDigit(l.peek()) || l.peek() == '_') {
			l.advance()
		}
	}

	// Check for a trailing 'd'/'D' decimal suffix (1.50d, 5d, 1_000.00D). The
	// suffix is case-insensitive to match every other numeric letter-marker in
	// this lexer (0x/0X, 0b/0B, 0o/0O, e/E). Only when the number has NO
	// exponent (no `1.5e3d` decimals — by design, decimal literals carry no
	// exponent), and only when the char after the suffix is not an identifier
	// char, so `1.50d` lexes as one DECIMAL token while `1.50days`/`1.50Days`
	// stays FLOAT `1.50` + ident. A suffix after a bare integer mantissa (`5d`)
	// is a valid scale-0 decimal.
	if !hasExponent && !l.atEnd() && (l.peek() == 'd' || l.peek() == 'D') &&
		!(l.pos+1 < len(l.source) && isIdentPart(l.source[l.pos+1])) {
		l.advance() // consume 'd'/'D'
		l.tokens = append(l.tokens, token.Token{Type: token.DECIMAL, Lexeme: l.source[start:l.pos], Line: startLine, Col: startCol})
		return
	}

	typ := token.INT
	if isFloat {
		typ = token.FLOAT
	}
	percentProblem := ""
	if hasExponent {
		percentProblem = "a percent literal has no exponent: write the number in full before the `%`"
	}
	l.number(typ, percentProblem, start, startLine, startCol)
}

// percentInBase10 is the problem with a `%` right after an integer literal
// written in another base.
const percentInBase10 = "a percent literal is written in base 10, as in `250%`"

// number appends the number l.source[start:l.pos] scanned as typ, an INT or
// a FLOAT. A `%` right after it makes it a percent literal, `250%`, one
// PERCENT_LITERAL token with the `%` in it, unless problem says why this
// number cannot be one (another base, an exponent): then the number and its
// `%` are one ILLEGAL token carrying problem. A `%` after a space is the
// PERCENT token, which no operator spells.
func (l *lexer) number(typ token.TokenType, problem string, start, line, col int) {
	if !l.atEnd() && l.peek() == '%' {
		l.advance()
		tok := token.Token{Type: token.PERCENT_LITERAL, Lexeme: l.source[start:l.pos], Line: line, Col: col}
		if problem != "" {
			tok.Type, tok.Problem = token.ILLEGAL, problem
		}
		l.tokens = append(l.tokens, tok)
		return
	}
	l.tokens = append(l.tokens, token.Token{Type: typ, Lexeme: l.source[start:l.pos], Line: line, Col: col})
}

// --- Identifiers and keywords ---

// reservedWords are the reserved words (spec §2 *Keywords*): each one's
// token, what it is for in a few words, and a name to write instead of it,
// which the parser's error at a reserved word written as a name gives.
// Every other list of them reads this one: the lexer's lookup, IsKeyword,
// ReservedWords and KeywordPurpose here, and outside Go the test
// TestKeywordListsMatchTheLexer (internal/docscheck).
var reservedWords = []struct {
	word    string
	tok     token.TokenType
	purpose string
	instead string
}{
	{"and", token.AND, "logical and", "both"},
	{"as", token.AS, "renames an import or names a whole pattern match", "alias"},
	{"assert", token.ASSERT, "a test's assertion", "check"},
	{"begin", token.BEGIN, "opens a block expression", "start"},
	{"break", token.BREAK, "stops an iteration", "stop"},
	{"case", token.CASE, "matches a value against patterns", "kind"},
	{"continue", token.CONTINUE, "goes on to the next iteration", "next"},
	{"dbg", token.DBG, "prints a value while debugging", "debug"},
	{"defer", token.DEFER, "runs a call when its block ends", "later"},
	{"else", token.ELSE, "the other branch of an `if`", "otherwise"},
	{"end", token.END, "closes a body", "finish"},
	{"enum", token.ENUM, "declares an enum", "variant"},
	{"export", token.EXPORT, "exports a function to the host", "exported"},
	{"extern", token.EXTERN, "reserved, with no construct", "external"},
	{"fn", token.FN, "declares a function or a lambda", "f"},
	{"for", token.FOR, "names the type an `impl` is for", "target"},
	{"if", token.IF, "a conditional", "condition"},
	{"impl", token.IMPL, "implements an interface or a type's functions", "implementation"},
	{"import", token.IMPORT, "imports a file", "imported"},
	{"in", token.IN, "tests membership, `x in collection`", "input"},
	{"interface", token.INTERFACE, "declares an interface", "contract"},
	{"is", token.IS, "tests a value against a pattern", "matches"},
	{"must", token.MUST, "stops the program on a failure", "required"},
	{"not", token.NOT, "logical not", "negated"},
	{"once", token.ONCE, "declares a value computed on first read", "cached"},
	{"opaque", token.OPAQUE, "hides a type's representation", "hidden"},
	{"or", token.OR, "logical or", "either"},
	{"pub", token.PUB, "makes a declaration public", "public"},
	{"refute", token.REFUTE, "a test's negative assertion", "check"},
	{"return", token.RETURN, "leaves a function with a value", "result"},
	{"self", token.SELF, "the implementing type in an interface", "value"},
	{"struct", token.STRUCT, "declares a struct", "record"},
	{"subtype", token.SUBTYPE, "declares a subtype, a narrower set of another type's values", "narrowed"},
	{"tap", token.TAP, "a pipe stage run for its effect", "peek"},
	{"test", token.TEST, "declares a test", "check"},
	{"try", token.TRY, "propagates a failure out of the function", "attempt"},
	{"then", token.THEN, "starts an `if`'s branch, or a pipe stage that applies a function", "next"},
	{"type", token.TYPE, "declares a distinct type", "kind"},
	{"typealias", token.TYPEALIAS, "declares another name for a type", "alias"},
	{"unreachable", token.UNREACHABLE, "marks code that cannot run", "never"},
	{"when", token.WHEN, "an arm's guard, or a type's rule", "condition"},
	{"where", token.WHERE, "bounds type parameters", "place"},
	{"with", token.WITH, "replaces an application field for a block", "options"},
}

// keywords and keywordTokens index reservedWords by word and by token.
var keywords, keywordTokens = func() (map[string]int, map[token.TokenType]bool) {
	byWord := make(map[string]int, len(reservedWords))
	byTok := make(map[token.TokenType]bool, len(reservedWords))
	for i, r := range reservedWords {
		byWord[r.word] = i
		byTok[r.tok] = true
	}
	return byWord, byTok
}()

// IsKeyword reports whether t is a reserved word's token.
func IsKeyword(t token.TokenType) bool { return keywordTokens[t] }

// IsReservedWord reports whether word is a reserved word.
func IsReservedWord(word string) bool {
	_, ok := keywords[word]
	return ok
}

// KeywordPurpose is what the reserved word word is for and a name to
// write instead of it, or false when word is not reserved.
func KeywordPurpose(word string) (purpose, instead string, ok bool) {
	i, ok := keywords[word]
	if !ok {
		return "", "", false
	}
	return reservedWords[i].purpose, reservedWords[i].instead, true
}

// contextualWords are the words that are keywords only where their
// construct stands and ordinary names elsewhere (spec §2 *Keywords*). The
// lexer gives each an IDENT; the parser recognizes it by lexeme in its
// construct, and a few here (IsVisibilityModifier, IsComplete).
// `TestContextualWordsAreListed` (internal/parser) holds this list to the
// lexemes the parser and the lexer compare against.
var contextualWords = []string{
	"boot", "clock", "concurrent", "derive", "embed", "embeds", "error", "group",
	"host", "noun", "on", "open", "phrase", "private", "setup", "subtests", "todo",
}

// ConcurrentHead reports whether tokens[i] opens a `concurrent` block
// (spec §16): the contextual word `concurrent` followed by the end of its
// line, or by one name and the end of its line (`concurrent scope`).
// named says the name is there, at tokens[i+1]. A line ends at a newline,
// at a comment on the same line or at the end of the input. Anywhere else
// `concurrent` is an ordinary name. The parser reads a block by it, and
// IsComplete and the language server's body spans count one.
func ConcurrentHead(tokens []token.Token, i int) (named, ok bool) {
	t := tokens[i]
	if t.Type != token.IDENT || t.Lexeme != "concurrent" {
		return false, false
	}
	lineEnds := func(j int) bool {
		if j >= len(tokens) {
			return true
		}
		n := tokens[j]
		return n.Type == token.NEWLINE || n.Type == token.EOF || n.Type == token.COMMENT && n.Line == t.Line
	}
	if lineEnds(i + 1) {
		return false, true
	}
	if n := tokens[i+1]; n.Type == token.IDENT && n.Line == t.Line && lineEnds(i+2) {
		return true, true
	}
	return false, false
}

// IsVisibilityModifier reports whether t, followed by next, is a visibility
// modifier: `pub`, or the contextual word `private` where a declaration's
// keyword, a name (a `host` or keyword declaration) or another modifier
// follows it on its line. `private` anywhere else is a name. The parser
// reads a modifier by it, and IsComplete finds a declaration after one.
func IsVisibilityModifier(t, next token.Token) bool {
	if t.Type == token.PUB {
		return true
	}
	if t.Type != token.IDENT || t.Lexeme != "private" {
		return false
	}
	switch next.Type {
	case token.FN, token.STRUCT, token.ENUM, token.TYPE, token.SUBTYPE, token.OPAQUE,
		token.INTERFACE, token.TYPEALIAS, token.ONCE, token.IMPORT, token.EXPORT,
		token.EXTERN, token.PUB, token.IMPL, token.TEST, token.IDENT:
		return true
	}
	return false
}

// ReservedWords returns the reserved words, which the lexer turns into
// keyword tokens and which cannot name anything, sorted.
func ReservedWords() []string {
	words := make([]string, 0, len(reservedWords))
	for _, r := range reservedWords {
		words = append(words, r.word)
	}
	sort.Strings(words)
	return words
}

// ContextualWords returns the words that are keywords only where their
// construct stands, sorted.
func ContextualWords() []string {
	return append([]string(nil), contextualWords...)
}

// NameEnd is where the name whose word is src[start:end] ends. A name that
// does not start with an uppercase letter takes the one `?` right after its
// word (`empty?`, `found?`). The lexer reads names by it, and so does
// anything else that finds a name's extent in text. A reserved word takes
// no `?`: `then?` is `then` and a `?` no name took.
func NameEnd(src string, start, end int) int {
	if start < end && end < len(src) && src[end] == '?' && TakesQuestionMark(src[start:end]) {
		return end + 1
	}
	return end
}

// TakesQuestionMark reports whether a `?` written right after word, a name
// or a reserved word, is part of a name: word does not start with an
// uppercase letter, has no `?` of its own and is not a reserved word.
func TakesQuestionMark(word string) bool {
	return word != "" && !unicode.IsUpper(rune(word[0])) && !strings.HasSuffix(word, "?") && !IsReservedWord(word)
}

func (l *lexer) scanIdentifier() {
	startLine, startCol := l.line, l.col
	start := l.pos
	l.advance()
	for !l.atEnd() && isIdentPart(l.peek()) {
		l.advance()
	}
	lexeme := l.source[start:l.pos]

	if i, ok := keywords[lexeme]; ok {
		tt := reservedWords[i].tok
		l.tokens = append(l.tokens, token.Token{Type: tt, Lexeme: lexeme, Line: startLine, Col: startCol})
		return
	}

	if NameEnd(l.source, start, l.pos) > l.pos {
		l.advance()
		lexeme = l.source[start:l.pos]
	}

	// Bare "_" is UNDERSCORE, but "_foo" etc. remain IDENT
	if lexeme == "_" {
		l.tokens = append(l.tokens, token.Token{Type: token.UNDERSCORE, Lexeme: lexeme, Line: startLine, Col: startCol})
		return
	}

	// Typed literal: a PascalCase identifier (a type name) immediately
	// adjacent (no whitespace) to a `"`/`"""` or raw backtick opener — the tag is the
	// type whose `impl Literal` block backs the literal. The body is
	// scanned by the existing string scanners with the tag threaded
	// through; only the opener token gets the tagged kind + Tag field. A
	// snake_case identifier adjacent to a literal opener is NOT a typed literal (tags
	// are types): it lexes as an ordinary IDENT followed by a separate
	// STRING_LITERAL, which the parser rejects as two adjacent primaries.
	// Whitespace between identifier and the opener likewise produces separate
	// tokens (the adjacency rule is preserved).
	if !l.atEnd() && l.peek() == '`' && unicode.IsUpper(rune(lexeme[0])) {
		l.scanRawBacktick(lexeme)
		return
	}
	if !l.atEnd() && l.peek() == '"' && unicode.IsUpper(rune(lexeme[0])) {
		l.scanString(lexeme)
		return
	}

	typ := token.IDENT
	if unicode.IsUpper(rune(lexeme[0])) {
		typ = token.TYPE_IDENT
	}
	l.tokens = append(l.tokens, token.Token{Type: typ, Lexeme: lexeme, Line: startLine, Col: startCol})
}

// --- Operators and delimiters ---

func (l *lexer) scanOperatorOrDelimiter() {
	ch := l.peek()
	startLine, startCol := l.line, l.col

	switch ch {
	case '+':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.PLUS, Lexeme: "+", Line: startLine, Col: startCol})
	case '-':
		if l.peekAt(1) == '>' {
			l.advance()
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.ARROW, Lexeme: "->", Line: startLine, Col: startCol})
		} else {
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.MINUS, Lexeme: "-", Line: startLine, Col: startCol})
		}
	case '*':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.STAR, Lexeme: "*", Line: startLine, Col: startCol})
	case '/':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.SLASH, Lexeme: "/", Line: startLine, Col: startCol})
	case '%':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.PERCENT, Lexeme: "%", Line: startLine, Col: startCol})
	case '&':
		// `&1`, `&2`, ...: the parameter of that number of the capture
		// around it, and `&` written against a call, a parenthesized
		// expression or a literal, a string's quote among them, starts a
		// capture (spec §7, *Captures*).
		// `&&&` is bitwise and. `&&` is the C-family spelling of `and`, so
		// it is one ILLEGAL token that says so.
		if l.peekAt(1) == '&' && l.peekAt(2) == '&' {
			l.advanceN(3)
			l.tokens = append(l.tokens, token.Token{Type: token.BIT_AND, Lexeme: "&&&", Line: startLine, Col: startCol})
		} else if startsCaptureBody(l.peekAt(1)) {
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.CAPTURE, Lexeme: "&", Line: startLine, Col: startCol})
		} else if isDigit(l.peekAt(1)) {
			l.advance()
			digits := ""
			for !l.atEnd() && isDigit(l.peek()) {
				digits += string(l.peek())
				l.advance()
			}
			tok := token.Token{Type: token.PLACEHOLDER, Lexeme: "&" + digits, Line: startLine, Col: startCol}
			if n, err := strconv.Atoi(digits); err != nil || n < 1 || digits[0] == '0' {
				tok.Type = token.ILLEGAL
				tok.Problem = "a capture's parameter is numbered from 1, with no leading zero: write `&1` for the first parameter, `&2` for the second"
			}
			l.tokens = append(l.tokens, tok)
		} else if l.peekAt(1) == '&' {
			l.advance()
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: "&&",
				Problem: "Nomi spells logical and `and`: write `a and b`, not `a && b`", Line: startLine, Col: startCol})
		} else if next := l.peekAt(1); next == ' ' || next == '\t' || next == '\n' || next == '\r' || next == 0 {
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: "&", Line: startLine, Col: startCol,
				Problem: "a capture's `&` is written against its body, with no space: `&(&1 > 2)`, `&f(&1)`, `&Point{x: &1}`"})
		} else {
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: "&", Line: startLine, Col: startCol,
				Problem: token.CaptureBodyProblem})
		}
	case '?':
		// A `?` is part of a name (NameEnd) and of nothing else: one that
		// no name took is an ILLEGAL token, whose Problem the parser
		// reports, at the expression it follows when it follows one.
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: "?", Line: startLine, Col: startCol,
			Problem: token.QuestionProblem})
	case '!':
		// `!=` is not-equal, so `x!= y` is `x != y`. Any other `!` is an
		// ILLEGAL token, whose Problem the parser reports: after an
		// expression as a `must` written in the wrong place, and before one
		// as another language's logical not.
		if l.peekAt(1) == '=' {
			l.advance()
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.BANGEQ, Lexeme: "!=", Line: startLine, Col: startCol})
		} else {
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: "!", Line: startLine, Col: startCol,
				Problem: token.BangProblem})
		}
	case '=':
		if l.peekAt(1) == '>' {
			l.advance()
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.FAT_ARROW, Lexeme: "=>", Line: startLine, Col: startCol})
		} else if l.peekAt(1) == '=' {
			l.advance()
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.EQEQ, Lexeme: "==", Line: startLine, Col: startCol})
		} else {
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.EQ, Lexeme: "=", Line: startLine, Col: startCol})
		}
	case '<':
		if l.peekAt(1) == '<' && l.peekAt(2) == '<' {
			l.advanceN(3)
			l.tokens = append(l.tokens, token.Token{Type: token.SHL, Lexeme: "<<<", Line: startLine, Col: startCol})
		} else if l.peekAt(1) == '<' {
			// No construct writes two `<` together, so `<<` is the C-family
			// shift, which Nomi spells `<<<`.
			l.advanceN(2)
			l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: "<<",
				Problem: "Nomi spells shift left `<<<`: write `a <<< n`, not `a << n`", Line: startLine, Col: startCol})
		} else if l.peekAt(1) == '=' {
			l.advance()
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.LTEQ, Lexeme: "<=", Line: startLine, Col: startCol})
		} else {
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.LT, Lexeme: "<", Line: startLine, Col: startCol})
		}
	case '>':
		if l.peekAt(1) == '=' {
			l.advance()
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.GTEQ, Lexeme: ">=", Line: startLine, Col: startCol})
		} else {
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.GT, Lexeme: ">", Line: startLine, Col: startCol})
		}
	case '|':
		if l.peekAt(1) == '|' && l.peekAt(2) == '|' {
			l.advanceN(3)
			l.tokens = append(l.tokens, token.Token{Type: token.BIT_OR, Lexeme: "|||", Line: startLine, Col: startCol})
		} else if l.peekAt(1) == '>' {
			l.advance()
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.PIPE, Lexeme: "|>", Line: startLine, Col: startCol})
		} else {
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.BAR, Lexeme: "|", Line: startLine, Col: startCol})
		}
	case '.':
		// `.` followed by `.` starts a range operator (`..` or `..=`); a
		// lone `.` stays as DOT for field access etc.
		if l.peekAt(1) == '.' {
			l.advance() // consume first '.'
			l.advance() // consume second '.'
			if !l.atEnd() && l.peek() == '=' {
				l.advance() // consume '='
				l.tokens = append(l.tokens, token.Token{Type: token.DOTDOTEQ, Lexeme: "..=", Line: startLine, Col: startCol})
			} else {
				l.tokens = append(l.tokens, token.Token{Type: token.DOTDOT, Lexeme: "..", Line: startLine, Col: startCol})
			}
		} else {
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.DOT, Lexeme: ".", Line: startLine, Col: startCol})
		}
	case ',':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.COMMA, Lexeme: ",", Line: startLine, Col: startCol})
	case ':':
		if l.peekAt(1) == ':' {
			l.advance()
			l.advance()
			l.tokens = append(l.tokens, token.Token{Type: token.COLONCOLON, Lexeme: "::", Line: startLine, Col: startCol})
			break
		}
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.COLON, Lexeme: ":", Line: startLine, Col: startCol})
	case '(':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.LPAREN, Lexeme: "(", Line: startLine, Col: startCol})
	case ')':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.RPAREN, Lexeme: ")", Line: startLine, Col: startCol})
	case '[':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.LBRACKET, Lexeme: "[", Line: startLine, Col: startCol})
	case ']':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.RBRACKET, Lexeme: "]", Line: startLine, Col: startCol})
	case '{':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.LBRACE, Lexeme: "{", Line: startLine, Col: startCol})
	case '}':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.RBRACE, Lexeme: "}", Line: startLine, Col: startCol})
	case ';':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.SEMICOLON, Lexeme: ";", Line: startLine, Col: startCol})
	case '@':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.AT, Lexeme: "@", Line: startLine, Col: startCol})
	case '#':
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.HASH, Lexeme: "#", Line: startLine, Col: startCol})
	case '^':
		if l.peekAt(1) == '^' && l.peekAt(2) == '^' {
			l.advanceN(3)
			l.tokens = append(l.tokens, token.Token{Type: token.BIT_XOR, Lexeme: "^^^", Line: startLine, Col: startCol})
			break
		}
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.CARET, Lexeme: "^", Line: startLine, Col: startCol})
	case '~':
		if l.peekAt(1) == '~' && l.peekAt(2) == '~' {
			l.advanceN(3)
			l.tokens = append(l.tokens, token.Token{Type: token.BIT_NOT, Lexeme: "~~~", Line: startLine, Col: startCol})
			break
		}
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: "~", Line: startLine, Col: startCol,
			Problem: "Nomi spells bitwise not `~~~`: write `~~~n`"})
	default:
		l.advance()
		l.tokens = append(l.tokens, token.Token{Type: token.ILLEGAL, Lexeme: string(ch), Line: startLine, Col: startCol})
	}
}

// --- Helpers ---

// advanceN consumes n bytes.
func (l *lexer) advanceN(n int) {
	for range n {
		l.advance()
	}
}

func (l *lexer) atEnd() bool {
	return l.pos >= len(l.source)
}

// peek is the byte at the cursor, or 0 at the end of the source, so a scan
// that looks one byte past a truncated construct sees no character there.
func (l *lexer) peek() byte {
	return l.peekAt(0)
}

func (l *lexer) peekAt(offset int) byte {
	idx := l.pos + offset
	if idx >= len(l.source) {
		return 0
	}
	return l.source[idx]
}

func (l *lexer) advance() {
	if l.pos < len(l.source) {
		if l.source[l.pos] == '\n' {
			l.line++
			l.col = 1
		} else {
			l.col++
		}
		l.pos++
	}
}

func (l *lexer) emit(typ token.TokenType, lexeme string) {
	l.tokens = append(l.tokens, token.Token{Type: typ, Lexeme: lexeme, Line: l.line, Col: l.col})
}

func isDigit(ch byte) bool {
	return ch >= '0' && ch <= '9'
}

// startsCaptureBody reports whether ch, written right after `&`, starts a
// capture's body: a call's callee (a name or `.Variant`), `(`, or a literal's
// `#`, `%` or `[`. A `!` there is taken too, so the parser can name `not`
// for the C-family negation `&!f(&1)`.
func startsCaptureBody(ch byte) bool {
	switch {
	case ch == '(', ch == '[', ch == '{', ch == '#', ch == '%', ch == '.', ch == '!', ch == '"', ch == '`':
		return true
	case ch >= 'a' && ch <= 'z', ch >= 'A' && ch <= 'Z':
		return true
	}
	return false
}

func isHexDigit(ch byte) bool {
	return (ch >= '0' && ch <= '9') || (ch >= 'a' && ch <= 'f') || (ch >= 'A' && ch <= 'F')
}

func isIdentStart(ch byte) bool {
	return (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || ch == '_'
}

func isIdentPart(ch byte) bool {
	return isIdentStart(ch) || isDigit(ch)
}

// canEndStatement returns true for tokens that can appear at the end of a statement.
// Newlines after other tokens (operators, opening delimiters, keywords that start
// constructs) are suppressed, allowing expressions to continue on the next line.
func canEndStatement(tt token.TokenType) bool {
	switch tt {
	case token.IDENT, token.TYPE_IDENT,
		token.INT, token.FLOAT, token.DECIMAL, token.PERCENT_LITERAL, token.CODEPOINT_LITERAL,
		token.STRING_LITERAL, token.STRING_END,
		token.TRIPLE_STRING_LITERAL, token.TRIPLE_STRING_END,
		token.RAW_STRING_LITERAL, token.RAW_TRIPLE_STRING_LITERAL,
		token.TAGGED_STRING_LITERAL, token.TAGGED_TRIPLE_STRING_LITERAL,
		token.RAW_TAGGED_STRING_LITERAL, token.RAW_TAGGED_TRIPLE_STRING_LITERAL,
		token.RPAREN, token.RBRACKET, token.RBRACE, token.GT,
		token.END,
		token.RETURN, token.BREAK, token.CONTINUE,
		token.ASSERT, token.REFUTE, token.DBG,
		token.UNDERSCORE, token.PLACEHOLDER:
		return true
	default:
		return false
	}
}

// endsAtCursor reports whether a token of type t ends where the lexer step
// that produced it stopped: the literal kinds whose Lexeme is a value rather
// than source text.
func endsAtCursor(t token.TokenType) bool {
	switch t {
	case token.STRING_LITERAL, token.TRIPLE_STRING_LITERAL,
		token.RAW_STRING_LITERAL, token.RAW_TRIPLE_STRING_LITERAL,
		token.TAGGED_STRING_LITERAL, token.TAGGED_TRIPLE_STRING_LITERAL,
		token.RAW_TAGGED_STRING_LITERAL, token.RAW_TAGGED_TRIPLE_STRING_LITERAL,
		token.STRING_END, token.TRIPLE_STRING_END, token.CODEPOINT_LITERAL:
		return true
	}
	return false
}
