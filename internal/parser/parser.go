package parser

import (
	"errors"
	"fmt"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/strlit"
	"github.com/nomi-language/nomi/internal/token"
	"github.com/nomi-language/nomi/rt"
	"sort"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"
)

// Parser holds the token slice and current position.
type Parser struct {
	tokens        []token.Token
	pos           int
	errors        []ParseError
	fileEndTrivia []ast.Trivia // trivia after the last top-level decl through EOF

	// resilient turns on statement-level recovery inside blocks and
	// error-body recovery for lambdas. Set only by ParseResilient, which
	// is the LSP's entry point; see its doc comment for why the
	// distinction is load-bearing.
	resilient bool
	// parenTypeNoArrow makes the next parseFuncTypeAnnotation leave the
	// `->` after its `)` unread: a lambda parameter's `(A, B)` annotation
	// before the lambda's own `->` (parseParamPattern).
	parenTypeNoArrow bool
	// recoveries counts in-block recoveries performed so far. The
	// top-level loop reads it before and after each declaration to
	// decide whether that declaration is damaged.
	recoveries int
	// recovered holds the error of each statement recoverStmtInBlock
	// skipped, for ParseAll.
	recovered []ParseError
	// damaged holds one span per top-level declaration that recovery
	// had to repair.
	damaged []Span
	// nesting counts the expressions, patterns and types being parsed
	// inside one another, and tooDeep is set once that passed MaxNesting
	// (enterNested).
	nesting int
	tooDeep bool
	// exprParses counts every expression parse started, speculative ones
	// included, so a test can hold the parser's work to the input's size.
	exprParses int
	// softErrors is set once softError recorded an error.
	softErrors bool
	// soft holds every error softError was handed, including those of a
	// parse later rewound, so ParseAll can tell a soft error in its list.
	soft map[errorKey]bool
	// blockDepth counts the blocks whose statements are being parsed, so
	// a top-level-only modifier (`pub`, `export`) inside one is refused.
	blockDepth int
	// heads holds the start of each condition head being parsed (the
	// expression after `if` or `case`), where `Name {` is not a literal.
	heads []int
	// stmtExpr is one more than the index of the token that starts the
	// expression statement being parsed, and 0 outside one: a `|> subtests`
	// stage is accepted only on a pipeline that starts there
	// (parseSubtestsStage).
	stmtExpr int
}

// Span is a closed source region, in 1-based line / 1-based byte column,
// matching ast node positions and ParseError.
type Span struct {
	StartLine, StartCol int
	EndLine, EndCol     int
}

// Contains reports whether a (line, col) position falls inside the span.
func (s Span) Contains(line, col int) bool {
	if line < s.StartLine || line > s.EndLine {
		return false
	}
	if line == s.StartLine && col < s.StartCol {
		return false
	}
	if line == s.EndLine && col > s.EndCol {
		return false
	}
	return true
}

// Parse is the public API. It takes a token slice (from lexer.Lex) and returns
// a list of top-level AST nodes (statements), or an error.
//
// Trivia (comments / blank lines) that sits after the last top-level node but
// before EOF is silently dropped by this entry point. Callers that need to
// preserve end-of-file trivia (the formatter is the only one today) should
// use ParseFile instead.
func Parse(tokens []token.Token) ([]ast.Node, error) {
	p := &Parser{tokens: joinPaths(tokens)}
	stmts, err := p.parse()
	if err = withBraceBody(p.tokens, withStrayPrompt(tokens, p.firstError(err))); err != nil {
		return nil, err
	}
	NotePathUses(stmts)
	return stmts, nil
}

// ParseFile is Parse with end-of-file trivia preserved. The returned trivia
// slice contains every comment / blank-line token that appeared after the
// last top-level declaration and before EOF, in source order. Used by the
// formatter so `nomi fmt -w` preserves trailing top-level comments. A
// comment the tree has no other slot for is a dangling comment on the node
// nearest it (attachDangling).
func ParseFile(tokens []token.Token) ([]ast.Node, []ast.Trivia, error) {
	p := &Parser{tokens: joinPaths(tokens)}
	stmts, err := p.parse()
	if err = withBraceBody(p.tokens, withStrayPrompt(tokens, p.firstError(err))); err != nil {
		return nil, nil, err
	}
	attachDangling(stmts, p.fileEndTrivia, tokens)
	NotePathUses(stmts)
	return stmts, p.fileEndTrivia, nil
}

func (p *Parser) parse() ([]ast.Node, error) {
	var stmts []ast.Node

	for !p.atEnd() {
		leading := p.collectLeadingTrivia()
		if p.atEnd() {
			// Trivia after the last top-level decl is end-of-file trivia.
			// Stashed on the parser so ParseFile callers (the formatter)
			// can preserve trailing top-level comments — Parse drops it
			// for backwards compatibility with non-formatter callers.
			p.fileEndTrivia = leading
			break
		}
		docTok := p.peek()
		doc := p.collectDocComments()
		node, attachedDoc, attachedLeading, err := p.parseStmt()
		if err != nil {
			return nil, err
		}
		trailing := p.collectTrailingComment(node.LineNum())
		attachTrivia(node.(ast.HasTrivia), append(leading, attachedLeading...), trailing)
		if !attachDoc(node, mergeDocComments(doc, attachedDoc)) {
			return nil, strayDocComment(docTok, node)
		}
		stmts = append(stmts, node)
		if err := p.statementEnds(); err != nil {
			return nil, err
		}
	}
	return stmts, nil
}

// ParseWithRecovery parses tokens with error recovery. Returns all successfully
// parsed nodes and all errors encountered. Unlike Parse, it does not stop on
// the first error — it synchronizes to the next top-level declaration and continues.
//
// Like Parse, this drops end-of-file trivia.
func ParseWithRecovery(tokens []token.Token) ([]ast.Node, []ParseError) {
	p := &Parser{tokens: joinPaths(tokens)}
	stmts, errs := p.parseWithRecovery()
	return stmts, errs
}

// ParseResilient is the LSP's parse. It recovers at statement boundaries
// INSIDE blocks — not only at top-level ones — so a syntax error in a
// function body no longer discards the whole function. The valid
// statements around the damage survive, the enclosing declaration reaches
// the builder, and completion has the function's parameters and locals to
// offer at the cursor. Damaged runs become *ast.ErrorNode.
//
// It returns three things:
//
//   - nodes: the recovered tree. May contain *ast.ErrorNode, and a
//     declaration containing one is PARTIAL — some of its body was never
//     read. Suitable for scopes, symbols and navigation. Not suitable for
//     any judgement about the declaration as a whole.
//   - errs: the parse errors. These come from the STRICT pass, not the
//     resilient one, so the editor's syntax diagnostics are exactly the
//     ones ParseWithRecovery reports today. Recovery adds nodes; it never
//     adds, moves or removes a diagnostic.
//   - damaged: one span per top-level declaration that recovery repaired.
//     A caller that runs a type checker over the tree must discard type
//     diagnostics inside these spans: a partially-read declaration is
//     ill-typed by construction, and reporting that would bury the real
//     syntax error under noise on the valid half.
//
// A file that parses cleanly takes the strict path and gets exactly
// ParseWithRecovery's tree — resilient mode only ever runs on tokens that
// already failed, so it cannot change the AST of a valid program.
//
// This is deliberately NOT what Parse or ParseWithRecovery do. `nomi run`
// and `nomi build` go through Parse, which refuses a file with a syntax
// error before producing an AST at all. Recovery is for the editor.
// ParseAll parses tokens as Parse does and, when they do not parse,
// answers every syntax error it can tell apart: each soft error (one the
// parse reads past as its fix says, such as a field written `P{x}` for
// `P{x:}`), the first of each declaration, as a strict parse finds them,
// and the first of each
// statement inside a body, as the resilient parse that the language server
// runs recovers from them (ParseResilient). Each statement's error is its
// own: recovery skips to the statement's end, so a damaged statement does
// not report the statements after it. The errors are in source order, each
// once, at most MaxParseErrors of them.
func ParseAll(tokens []token.Token) ([]ast.Node, []ParseError) {
	strict := &Parser{tokens: joinPaths(tokens)}
	nodes, errs := strict.parseWithRecovery()
	if len(errs) == 0 {
		return nodes, nil
	}
	p := &Parser{tokens: joinPaths(tokens), resilient: true}
	_, resilient := p.parseWithRecovery()
	var all []ParseError
	seen := map[errorKey]bool{}
	for _, list := range [][]ParseError{errs, resilient, p.recovered} {
		for _, e := range list {
			key := errorKey{e.Line, e.Col, e.Message}
			if !seen[key] {
				seen[key] = true
				all = append(all, e)
			}
		}
	}
	sort.SliceStable(all, func(i, j int) bool {
		return all[i].Line < all[j].Line || all[i].Line == all[j].Line && all[i].Col < all[j].Col
	})
	// Two errors on one line are one mistake read twice, unless both are
	// soft: the parse went on past the first as its fix says, so the
	// second is a mistake of its own (`P{x, y}` written for `P{x:, y:}`).
	isSoft := func(e ParseError) bool { return strict.soft[errorKey{e.Line, e.Col, e.Message}] }
	out := all[:0]
	for _, e := range all {
		if len(out) > 0 && out[len(out)-1].Line == e.Line && !(isSoft(out[len(out)-1]) && isSoft(e)) {
			continue
		}
		out = append(out, e)
	}
	out = withBraceBodies(strict.tokens, out)
	if len(out) > MaxParseErrors {
		out = out[:MaxParseErrors]
	}
	return nil, out
}

// MaxParseErrors is the most syntax errors ParseAll answers for one file.
const MaxParseErrors = 50

func ParseResilient(tokens []token.Token) ([]ast.Node, []ParseError, []Span) {
	strict := &Parser{tokens: joinPaths(tokens)}
	nodes, errs := strict.parseWithRecovery()
	if len(errs) == 0 {
		return nodes, nil, nil
	}
	p := &Parser{tokens: joinPaths(tokens), resilient: true}
	recovered, _ := p.parseWithRecovery()
	return recovered, errs, p.damaged
}

func (p *Parser) parseWithRecovery() ([]ast.Node, []ParseError) {
	var stmts []ast.Node
	for !p.atEnd() {
		leading := p.collectLeadingTrivia()
		if p.atEnd() {
			break
		}
		docTok := p.peek()
		doc := p.collectDocComments()
		declStart := p.pos
		recoveriesBefore := p.recoveries
		p.tooDeep = false
		node, attachedDoc, attachedLeading, err := p.parseStmt()
		if err != nil {
			p.recordParseError(err)
			// A statement refused at its first token (`fn = 1`, a keyword
			// written as a binding's name) consumed nothing, and when that
			// token starts a declaration synchronize stops on it again, so
			// step over it first.
			if p.pos == declStart && !p.atEnd() {
				p.advance()
			}
			p.synchronize()
			continue
		}
		trailing := p.collectTrailingComment(node.LineNum())
		attachTrivia(node.(ast.HasTrivia), append(leading, attachedLeading...), trailing)
		if !attachDoc(node, mergeDocComments(doc, attachedDoc)) {
			p.recordParseError(strayDocComment(docTok, node))
		}
		if p.recoveries > recoveriesBefore {
			p.damaged = append(p.damaged, p.spanOfTokens(declStart, p.pos))
		}
		stmts = append(stmts, node)
		if err := p.statementEnds(); err != nil {
			p.recordParseError(err)
			p.synchronize()
		}
	}
	if p.softErrors {
		// A soft error is recorded where it is found, which may be after
		// a later declaration's error was.
		sort.SliceStable(p.errors, func(i, j int) bool {
			a, b := p.errors[i], p.errors[j]
			return a.Line < b.Line || a.Line == b.Line && a.Col < b.Col
		})
	}
	NotePathUses(stmts)
	return stmts, withBraceBodies(p.tokens, withStrayPrompts(p.tokens, p.errors))
}

// spanOfTokens returns the source span covered by tokens[from:to).
func (p *Parser) spanOfTokens(from, to int) Span {
	if from >= len(p.tokens) {
		from = len(p.tokens) - 1
	}
	if to <= from {
		to = from + 1
	}
	if to > len(p.tokens) {
		to = len(p.tokens)
	}
	start := p.tokens[from]
	endLine, endCol := tokenEnd(p.tokens[to-1])
	return Span{StartLine: start.Line, StartCol: start.Col, EndLine: endLine, EndCol: endCol}
}

func (p *Parser) recordParseError(err error) {
	var parseErr ParseError
	if errors.As(err, &parseErr) {
		p.errors = append(p.errors, parseErr)
		return
	}
	tok := p.peek()
	p.errors = append(p.errors, ParseError{
		Line:    tok.Line,
		Col:     tok.Col,
		Message: err.Error(),
	})
}

// collectLeadingTrivia pulls pending COMMENT/BLANK_LINE tokens into a slice.
// NEWLINEs between trivia tokens are consumed silently.
func (p *Parser) collectLeadingTrivia() []ast.Trivia {
	var out []ast.Trivia
	for !p.atEnd() {
		switch p.peek().Type {
		case token.COMMENT:
			if isAttachedCommentTestStart(p.peek()) || isAttachedCommentTestEnd(p.peek()) {
				return out
			}
			tk := p.peek()
			out = append(out, ast.Trivia{
				Kind: ast.TriviaComment,
				Text: tk.Lexeme,
				Line: tk.Line,
				Col:  tk.Col,
			})
			p.advance()
		case token.BLANK_LINE:
			tk := p.peek()
			out = append(out, ast.Trivia{
				Kind: ast.TriviaBlankLine,
				Line: tk.Line,
				Col:  tk.Col,
			})
			p.advance()
		case token.NEWLINE, token.SEMICOLON:
			p.advance()
		default:
			return out
		}
	}
	return out
}

// collectTrailingComment grabs a same-line COMMENT following the just-parsed node.
// A comment counts as "same line" if it sits on either the node's starting line
// (nodeLine) or the line of the most recently consumed token (the node's end
// line for well-formed expressions). This accommodates multi-line constructs
// whose closing delimiter is on a later line than the node's start, so the
// idiomatic `f(\n  x,\n) // trailing` still attaches correctly.
func (p *Parser) collectTrailingComment(nodeLine int) []ast.Trivia {
	if p.atEnd() {
		return nil
	}
	if p.peek().Type != token.COMMENT {
		return nil
	}
	cmtLine := p.peek().Line
	endLine := nodeLine
	if p.pos > 0 {
		// The line the last-consumed token ends on = node's end line. A
		// multi-line string ends on a later line than it starts on.
		if l, _ := tokenEndPos(p.tokens[p.pos-1]); l > endLine {
			endLine = l
		}
	}
	if cmtLine == nodeLine || cmtLine == endLine {
		tk := p.peek()
		p.advance()
		return []ast.Trivia{{
			Kind: ast.TriviaComment,
			Text: tk.Lexeme,
			Line: tk.Line,
			Col:  tk.Col,
		}}
	}
	return nil
}

// collectCommentOnLine takes a COMMENT that sits on line, the line the
// body member just parsed ends on. A type-body member (variant, field,
// interface requirement) ends at a newline or at a same-line comment
// alike, and the comment stays with the member it follows.
func (p *Parser) collectCommentOnLine(line int) []ast.Trivia {
	if p.atEnd() || p.peek().Type != token.COMMENT || p.peek().Line != line {
		return nil
	}
	tk := p.peek()
	if isAttachedCommentTestStart(tk) || isAttachedCommentTestEnd(tk) {
		return nil
	}
	p.advance()
	return []ast.Trivia{{Kind: ast.TriviaComment, Text: tk.Lexeme, Line: tk.Line, Col: tk.Col}}
}

// prevLine is the line of the most recently consumed token.
func (p *Parser) prevLine() int {
	if p.pos == 0 {
		return 0
	}
	return p.tokens[p.pos-1].Line
}

// collectEndOfBodyTrivia consumes COMMENT and BLANK_LINE tokens (plus
// NEWLINE / SEMICOLON separators) until a non-trivia token is reached.
// Used at the tail of brace-bodied parsers (struct, enum, interface,
// struct literal, anonymous struct type, struct-shaped enum variants) to
// capture trivia sitting between the last member and the closing `}`.
//
// Mirrors collectLeadingTrivia but skips no closing-delimiter check —
// the caller is responsible for verifying the next token is the expected
// `}` (or other terminator) after this helper returns. Comments and
// blank-lines become Trivia entries in source order; bare NEWLINE /
// SEMICOLON tokens are consumed silently. The result is suitable for
// stashing on an EndTrivia field.
func (p *Parser) collectEndOfBodyTrivia() []ast.Trivia {
	var out []ast.Trivia
	for !p.atEnd() {
		switch p.peek().Type {
		case token.COMMENT:
			if isAttachedCommentTestStart(p.peek()) || isAttachedCommentTestEnd(p.peek()) {
				return out
			}
			tk := p.peek()
			out = append(out, ast.Trivia{
				Kind: ast.TriviaComment,
				Text: tk.Lexeme,
				Line: tk.Line,
				Col:  tk.Col,
			})
			p.advance()
		case token.BLANK_LINE:
			tk := p.peek()
			out = append(out, ast.Trivia{
				Kind: ast.TriviaBlankLine,
				Line: tk.Line,
				Col:  tk.Col,
			})
			p.advance()
		case token.NEWLINE, token.SEMICOLON:
			p.advance()
		default:
			return out
		}
	}
	return out
}

// attachTrivia attaches leading and trailing trivia to anything that
// implements HasTrivia. Call sites pass either an ast.Node (which must satisfy
// HasTrivia via its embedded TriviaCarrier) or a non-Node carrier like
// *ast.CaseBranch.
func attachTrivia(h ast.HasTrivia, leading, trailing []ast.Trivia) {
	if h == nil {
		return
	}
	for _, t := range leading {
		h.AddLeading(t)
	}
	for _, t := range trailing {
		h.AddTrailing(t)
	}
}

func (p *Parser) synchronize() {
	for !p.atEnd() {
		if p.atGroupStart() {
			return
		}
		switch p.peek().Type {
		case token.FN, token.TYPE, token.STRUCT, token.ENUM,
			token.TYPEALIAS, token.SUBTYPE, token.INTERFACE,
			token.IMPORT, token.PUB, token.EXTERN,
			token.EXPORT, token.ONCE, token.TEST:
			return
		}
		p.advance()
	}
}

// recoverStmtInBlock is resilient mode's in-block recovery. It is called
// from a block's statement loop after parseStmt failed, with `from` = the
// token index the failed statement started at. It skips the damaged run
// and returns an *ast.ErrorNode covering it, leaving the cursor at the
// start of the next statement (or at the token that closes the block).
//
// The boundary is the STATEMENT, for two reasons. A statement inside a
// block has an unambiguous terminator — a newline or `;` at the block's
// own bracket depth, or the `}` that closes the block — so the run to
// discard is decidable without guessing. And it is the coarsest boundary
// that still keeps what the LSP needs: the function survives, and so does
// every valid binding before and after the damage. Recovering at the
// BLOCK boundary instead would keep the signature but throw away the
// locals, which is most of what completion wants. Recovering inside an
// EXPRESSION would mean inventing operands at dozens of Pratt-parser
// sites, each one a place where a resilient parse could accept a shape
// the strict parse rejects — the one property this must not have.
// The single exception is a lambda body; see parseLambda.
func (p *Parser) recoverStmtInBlock(from int, err error) *ast.ErrorNode {
	p.recoveries++
	var pe ParseError
	if !errors.As(err, &pe) {
		tok := p.tokens[min(from, len(p.tokens)-1)]
		pe = ParseError{Line: tok.Line, Col: tok.Col, Message: err.Error()}
	}
	p.recovered = append(p.recovered, pe)
	// The brackets and bodies the damaged statement opened before the
	// error and has not closed: in `x = case v` with an arm below that
	// fails, the `end` after it closes the case, not the enclosing body.
	var open []token.TokenType
	for i := from; i < p.pos && i < len(p.tokens); i++ {
		switch t := p.tokens[i].Type; t {
		case token.LBRACE, token.LPAREN, token.LBRACKET:
			open = append(open, t)
		case token.RBRACE, token.RPAREN, token.RBRACKET:
			if len(open) > 0 && open[len(open)-1] == openerOf(t) {
				open = open[:len(open)-1]
			}
		case token.END:
			if len(open) > 0 && isBodyOpener(open[len(open)-1]) {
				open = open[:len(open)-1]
			}
		default:
			if b, ok := p.bodyOpenerAt(i, open); ok {
				open = append(open, b)
			}
		}
	}
	// carried counts the brackets at the bottom of open, the ones opened
	// before the error.
	carried := len(open)
	// parseStmt may have failed without consuming anything (a stray
	// closing bracket where a statement was expected). Step over one
	// token so the enclosing loop always makes progress.
	if p.pos == from && !p.atEnd() {
		p.advance()
	}
skip:
	for !p.atEnd() {
		switch t := p.peek().Type; t {
		case token.LBRACE, token.LPAREN, token.LBRACKET:
			open = append(open, t)
		case token.RBRACE, token.RPAREN, token.RBRACKET, token.END:
			if t == token.END {
				if len(open) == 0 || !isBodyOpener(open[len(open)-1]) {
					// Closes an enclosing body, not anything the damaged
					// statement opened. Leave it for the caller.
					break skip
				}
			} else if len(open) > 0 && isBodyOpener(open[len(open)-1]) {
				// A stray closing bracket inside a body the damaged
				// statement opened is part of the damage; the body's
				// `end` closes it.
				p.advance()
				continue
			} else if len(open) == 0 || open[len(open)-1] != openerOf(t) {
				// Closes an enclosing construct, not anything the
				// damaged statement opened. Leave it for the caller.
				break skip
			}
			open = open[:len(open)-1]
			carried = min(carried, len(open))
		case token.ELSE:
			if len(open) == 0 {
				// An enclosing `if`'s next branch.
				break skip
			}
			if b, ok := p.bodyOpenerAt(p.pos, open); ok {
				open = append(open, b)
			}
		case token.NEWLINE, token.SEMICOLON:
			// A `(` or `[` opened before the error holds no statements, so it
			// ends at the line's end: in `let = (` above more lines the `(`
			// may never be closed, and counting it would take the rest of
			// the block into the damaged run. A body the error is inside, a
			// case's or a lambda's, holds lines and keeps them.
			for carried > 0 && carried == len(open) && !isBodyOpener(open[len(open)-1]) {
				open = open[:len(open)-1]
				carried--
			}
			if len(open) == 0 {
				p.advance() // the terminator belongs to the damaged run
				break skip
			}
		case token.FN, token.TYPE, token.STRUCT, token.ENUM,
			token.TYPEALIAS, token.SUBTYPE, token.INTERFACE,
			token.IMPORT, token.PUB, token.EXTERN,
			token.EXPORT, token.ONCE, token.TEST:
			if len(open) == 0 {
				// A top-level keyword at block depth means the block's
				// `end` is missing. Stop here so the block can close
				// itself and the declaration that follows still parses.
				break skip
			}
			if b, ok := p.bodyOpenerAt(p.pos, open); ok {
				open = append(open, b)
			}
		default:
			if b, ok := p.bodyOpenerAt(p.pos, open); ok {
				open = append(open, b)
			}
		}
		p.advance()
	}
	span := p.spanOfTokens(from, p.pos)
	// Stretch the end to where the next token begins. The whitespace the
	// lexer dropped is exactly where the caret sits mid-edit: `fn x -> n + `
	// ends at the `+`, but the cursor is two columns further right, and a
	// span stopping at the last token read would not contain it — which
	// for a lambda means ScopeAt misses the lambda and its parameter is
	// not offered, the whole point of recovering here.
	if p.pos < len(p.tokens) {
		next := p.tokens[p.pos]
		if next.Line > span.EndLine || (next.Line == span.EndLine && next.Col > span.EndCol) {
			span.EndLine, span.EndCol = next.Line, next.Col
		}
	}
	return &ast.ErrorNode{
		Message: err.Error(),
		Line:    span.StartLine,
		Col:     span.StartCol,
		EndLine: span.EndLine,
		EndCol:  span.EndCol,
	}
}

// Recovery counts the bodies a damaged run opens, so the `end` that closes
// one is not taken for the enclosing body's. These stand for them on its
// stack of open brackets: an `if`'s block form, whose `else` opens nothing,
// and any other body closed by `end`.
const (
	openThenBody = token.THEN
	openEndBody  = token.END
)

func isBodyOpener(t token.TokenType) bool {
	return t == openThenBody || t == openEndBody
}

// bodyOpenerAt reports whether the token at i opens a body closed by `end`,
// by the tokens around it alone: `case`, `begin`, a `then`, a lambda's `->`
// or a binding's `else` that ends its line, `concurrent` alone on its line,
// and a declaration keyword starting a line. Resilient mode only.
func (p *Parser) bodyOpenerAt(i int, open []token.TokenType) (token.TokenType, bool) {
	t := p.tokens[i]
	endsLine := i+1 >= len(p.tokens) || p.tokens[i+1].Type == token.NEWLINE ||
		p.tokens[i+1].Type == token.COMMENT || p.tokens[i+1].Type == token.EOF || p.tokens[i+1].Line > t.Line
	switch t.Type {
	case token.CASE, token.BEGIN:
		return openEndBody, true
	case token.THEN:
		if endsLine {
			return openThenBody, true
		}
	case token.ELSE:
		if endsLine && (len(open) == 0 || open[len(open)-1] != openThenBody) {
			return openEndBody, true
		}
	case token.ARROW:
		if !endsLine {
			return 0, false
		}
		for j := i - 1; j >= 0 && p.tokens[j].Line == t.Line; j-- {
			if p.tokens[j].Type == token.FN {
				return openEndBody, true
			}
		}
	case token.IDENT:
		if t.Lexeme == "concurrent" && endsLine {
			return openEndBody, true
		}
	case token.STRUCT, token.ENUM, token.INTERFACE, token.IMPL, token.TEST:
		return openEndBody, true
	case token.FN:
		if i+2 < len(p.tokens) && p.tokens[i+1].Type == token.IDENT && (p.tokens[i+2].Type == token.LPAREN || p.tokens[i+2].Type == token.LT) {
			return openEndBody, true
		}
	}
	return 0, false
}

// openerOf is the opening bracket a closing one closes.
func openerOf(closer token.TokenType) token.TokenType {
	switch closer {
	case token.RBRACE:
		return token.LBRACE
	case token.RPAREN:
		return token.LPAREN
	}
	return token.LBRACKET
}

// blockClosedByColumnOneDecl reports whether the cursor sits on a
// declaration keyword in column 1. Resilient mode uses it to stop a
// block's statement loop: an unclosed `{` would otherwise swallow every
// declaration after it as a NESTED declaration — legal Nomi, and a worse
// reading than the one the user meant. A nested declaration is always
// indented (it is inside a block, and `nomi fmt` indents block bodies),
// so a declaration keyword in column 1 means the block's `}` is missing.
// Only consulted when p.resilient, so this cannot affect a valid parse.
func (p *Parser) blockClosedByColumnOneDecl() bool {
	if p.atEnd() {
		return false
	}
	tok := p.peek()
	if tok.Col != 1 {
		return false
	}
	switch tok.Type {
	case token.FN, token.TYPE, token.STRUCT, token.ENUM,
		token.TYPEALIAS, token.SUBTYPE, token.INTERFACE,
		token.IMPORT, token.PUB, token.EXTERN,
		token.EXPORT, token.ONCE, token.TEST:
		return true
	}
	return p.atGroupStart()
}

// resilientBlockEnd supplies the end position for a block whose closing
// `}` never arrived, and counts the omission as a recovery so the
// enclosing declaration is marked damaged. An unclosed body is the
// commonest mid-edit state there is — you have just typed `fn f() {` and
// pressed enter — and closing the block at the last token read keeps
// every declaration after it parsing normally. Resilient mode only.
func (p *Parser) resilientBlockEnd(openTok token.Token) (line, col int) {
	p.recoveries++
	if p.pos > 0 {
		return tokenEnd(p.tokens[p.pos-1])
	}
	return openTok.Line, openTok.Col
}

// rejectDecorator refuses a `@name` line where a declaration or a body item
// starts. Nomi has no decorators: a derived conformance is a `derive Iface for
// Type` declaration and implementation functions live in `impl` blocks, so
// `@derive` and `@impl` name those forms. The derive lowering builds its own
// ast.Decorator values; source never produces one.
func (p *Parser) rejectDecorator() error {
	if p.peek().Type != token.AT {
		return nil
	}
	at := p.peek()
	name := p.peekAt(1)
	switch name.Lexeme {
	case "derive":
		return errorAt(name.Line, name.Col, "`@derive` is not supported; declare a derived conformance with `derive Iface for Type`")
	case "impl":
		return errorAt(name.Line, name.Col, "`@impl` is not supported; write implementation functions inside `impl Interface for Type` blocks")
	}
	if name.Line == at.Line && isWordLexeme(name.Lexeme) {
		return errorAt(at.Line, at.Col, "`@%s` is not supported: Nomi has no decorators", name.Lexeme)
	}
	return errorAt(at.Line, at.Col, "unexpected '@': Nomi has no decorators")
}

// isWordLexeme reports whether s is spelled like a name or keyword.
func isWordLexeme(s string) bool {
	if s == "" {
		return false
	}
	for i, r := range s {
		if r == '_' || unicode.IsLetter(r) || (i > 0 && unicode.IsDigit(r)) {
			continue
		}
		return false
	}
	return true
}

func isAttachedCommentTestStart(tok token.Token) bool {
	return tok.Type == token.TEST_PROMPT
}

func isAttachedCommentTestEnd(tok token.Token) bool {
	return tok.Type == token.TEST_PROMPT
}

func (p *Parser) parseAttachedTestPrompts() ([]ast.AttachedTest, error) {
	var tests []ast.AttachedTest
	for isAttachedCommentTestStart(p.peek()) {
		test, err := p.parseAttachedCommentTest()
		if err != nil {
			return tests, err
		}
		tests = append(tests, test)
		for tt := p.peek().Type; tt == token.NEWLINE || tt == token.SEMICOLON; tt = p.peek().Type {
			p.advance()
		}
		if p.peek().Type == token.BLANK_LINE {
			if !p.hasAttachedTestPromptAfterBlankLine() {
				break
			}
			for tt := p.peek().Type; tt == token.NEWLINE || tt == token.SEMICOLON || tt == token.BLANK_LINE; tt = p.peek().Type {
				p.advance()
			}
		}
	}
	return tests, nil
}

func (p *Parser) hasAttachedTestPromptAfterBlankLine() bool {
	seenBlank := false
	for offset := 0; ; offset++ {
		switch p.peekAt(offset).Type {
		case token.NEWLINE, token.SEMICOLON:
			continue
		case token.BLANK_LINE:
			seenBlank = true
			continue
		case token.TEST_PROMPT:
			return seenBlank
		default:
			return false
		}
	}
}

func (p *Parser) parseAttachedCommentTest() (ast.AttachedTest, error) {
	openTok := p.peek()
	bodyTokens, closeTok, trailingPromptBlanks, err := p.collectAttachedTestBodyTokens(openTok)
	if err != nil {
		return ast.AttachedTest{}, err
	}
	body, recovered, soft, err := parseAttachedTestBody(bodyTokens, openTok, closeTok, p.resilient)
	if err != nil {
		return ast.AttachedTest{}, err
	}
	for _, e := range soft {
		p.softError(e)
	}
	p.recoveries += recovered
	// A damaged line may be the assertion being typed (`//! assert u.`),
	// so a recovered body keeps its bindings without one.
	if _, _, ok := firstNestedAssertion(body); !ok && recovered == 0 {
		return ast.AttachedTest{}, errorAt(openTok.Line, openTok.Col, "attached test must contain at least one assert or refute")
	}
	return ast.AttachedTest{
		Body:                 body,
		Kind:                 "test",
		Inline:               false,
		Line:                 openTok.Line,
		Col:                  openTok.Col,
		EndLine:              body.EndLine,
		EndCol:               body.EndCol,
		TrailingPromptBlanks: trailingPromptBlanks,
	}, nil
}

func (p *Parser) collectAttachedTestBodyTokens(openTok token.Token) ([]token.Token, token.Token, int, error) {
	var bodyTokens []token.Token
	closeTok := openTok
	pendingBlankPrompts := 0
	for {
		if p.atEnd() {
			return bodyTokens, closeTok, pendingBlankPrompts, nil
		}
		if p.peek().Type != token.TEST_PROMPT {
			return bodyTokens, closeTok, pendingBlankPrompts, nil
		}
		prompt := p.peek()
		p.advance()
		closeTok = prompt
		coveredThroughLine := prompt.Line
		promptHadBody := false
		for !p.atEnd() && p.peek().Type != token.TEST_PROMPT {
			tk := p.peek()
			if tk.Type == token.BLANK_LINE {
				if !promptHadBody {
					pendingBlankPrompts++
				}
				return bodyTokens, closeTok, pendingBlankPrompts, nil
			}
			if tk.Line != prompt.Line &&
				tk.Line > coveredThroughLine &&
				(isAttachedTestPostludeStart(tk.Type) || isGroupStart(tk, p.peekAt(1)) || (isHostToken(tk) && (p.peekAt(1).Type == token.FN || p.peekAt(1).Type == token.TYPE))) {
				if !promptHadBody {
					pendingBlankPrompts++
				}
				return bodyTokens, closeTok, pendingBlankPrompts, nil
			}
			if tk.Line != prompt.Line &&
				tk.Line > coveredThroughLine &&
				tk.Type != token.NEWLINE &&
				tk.Type != token.SEMICOLON &&
				tk.Type != token.BLANK_LINE {
				return nil, token.Token{}, 0, errorAt(tk.Line, tk.Col, "expected `//!` before attached test body line")
			}
			if !promptHadBody && tk.Type != token.NEWLINE && tk.Type != token.SEMICOLON {
				for i := 0; i < pendingBlankPrompts; i++ {
					bodyTokens = append(bodyTokens, token.Token{Type: token.BLANK_LINE, Line: prompt.Line, Col: prompt.Col})
				}
				pendingBlankPrompts = 0
				promptHadBody = true
			}
			bodyTokens = append(bodyTokens, tk)
			closeTok = tk
			if endLine := tokenEndLine(tk); endLine > coveredThroughLine {
				coveredThroughLine = endLine
			}
			p.advance()
		}
		if !promptHadBody {
			pendingBlankPrompts++
		}
	}
}

func isAttachedTestPostludeStart(tt token.TokenType) bool {
	switch tt {
	case token.DOC_COMMENT,
		token.COMMENT,
		token.AT,
		token.PUB,
		token.EXTERN,
		token.FN,
		token.ONCE,
		token.TYPE,
		token.STRUCT,
		token.ENUM,
		token.TYPEALIAS,
		token.SUBTYPE,
		token.INTERFACE,
		token.IMPL,
		token.OPAQUE,
		token.TEST:
		return true
	default:
		return false
	}
}

func tokenEndLine(tok token.Token) int {
	if tok.EndLine != 0 {
		return tok.EndLine
	}
	return tok.Line
}

// parseAttachedTestBody parses the statements of a `//!` group. In resilient
// mode a statement that does not parse becomes an *ast.ErrorNode, as in a
// block, so the group's other bindings stay in scope for the editor;
// recovered counts them.
func parseAttachedTestBody(tokens []token.Token, openTok, closeTok token.Token, resilient bool) (body *ast.Block, recovered int, soft []ParseError, err error) {
	bodyTokens := append([]token.Token(nil), tokens...)
	bodyTokens = append(bodyTokens, token.Token{Type: token.EOF, Line: closeTok.Line, Col: closeTok.Col})
	// The prompt's lines are a test body, so its statements are a
	// block's: a nested `test` or a `pub` is refused there, and
	// `subtests` is read as one.
	bodyParser := &Parser{tokens: joinPaths(bodyTokens), resilient: resilient, blockDepth: 1}
	var stmts []ast.Node
	var endTrivia []ast.Trivia
	for !bodyParser.atEnd() {
		leading := bodyParser.collectLeadingTrivia()
		if bodyParser.atEnd() {
			endTrivia = leading
			break
		}
		stmtStart := bodyParser.pos
		node, attachedDoc, attachedLeading, err := bodyParser.parseStmt()
		if err != nil {
			if !resilient {
				return nil, 0, nil, err
			}
			stmts = append(stmts, bodyParser.recoverStmtInBlock(stmtStart, err))
			continue
		}
		trailing := bodyParser.collectTrailingComment(node.LineNum())
		attachTrivia(node.(ast.HasTrivia), append(leading, attachedLeading...), trailing)
		attachDoc(node, attachedDoc)
		stmts = append(stmts, node)
		if err := bodyParser.statementEnds(); err != nil {
			if !resilient {
				return nil, 0, nil, err
			}
			stmts = append(stmts, bodyParser.recoverStmtInBlock(bodyParser.pos, err))
		}
	}
	body = &ast.Block{
		Stmts:   stmts,
		Line:    openTok.Line,
		Col:     openTok.Col,
		EndLine: closeTok.Line,
		EndCol:  closeTok.Col + len(closeTok.Lexeme),
	}
	for _, t := range endTrivia {
		body.AddTrailing(t)
	}
	if !resilient && len(bodyParser.errors) > 0 {
		// A fix's edit would cut across the `//!` prompts, so none is
		// offered here.
		first := bodyParser.firstError(nil).(ParseError)
		first.Fix = nil
		return nil, 0, nil, first
	}
	// A resilient parse keeps the body and hands its soft errors to the
	// file's parser, without their fixes for the same reason.
	for _, e := range bodyParser.errors {
		e.Fix = nil
		soft = append(soft, e)
	}
	return body, bodyParser.recoveries, soft, nil
}

func (p *Parser) parseAttachedTestPromptsAndDoc() ([]ast.AttachedTest, string, []ast.Trivia, error) {
	tests, err := p.parseAttachedTestPrompts()
	if err != nil {
		return nil, "", nil, err
	}
	if len(tests) == 0 {
		return tests, "", nil, nil
	}
	for {
		after, doc := p.collectPostAttachedPrelude()
		if doc != "" {
			tests[len(tests)-1].DocAfter = doc
		}
		tests[len(tests)-1].After = after
		if p.peek().Type != token.TEST_PROMPT {
			return tests, doc, nil, nil
		}
		more, err := p.parseAttachedTestPrompts()
		if err != nil {
			return nil, "", nil, err
		}
		tests = append(tests, more...)
	}
}

func (p *Parser) collectPostAttachedPrelude() ([]ast.AttachedTestAfter, string) {
	var after []ast.AttachedTestAfter
	var docLines []string
	for !p.atEnd() {
		switch p.peek().Type {
		case token.DOC_COMMENT:
			line := strings.TrimRight(p.peek().Lexeme, " \t\r")
			line = strings.TrimPrefix(line, " ")
			after = append(after, ast.AttachedTestAfter{IsDoc: true, Doc: line})
			docLines = append(docLines, line)
			p.advance()
		case token.COMMENT:
			tk := p.peek()
			after = append(after, ast.AttachedTestAfter{
				Trivia: ast.Trivia{
					Kind: ast.TriviaComment,
					Text: tk.Lexeme,
					Line: tk.Line,
					Col:  tk.Col,
				},
			})
			p.advance()
		case token.BLANK_LINE:
			p.advance()
		case token.NEWLINE, token.SEMICOLON:
			p.advance()
		default:
			if len(docLines) == 0 {
				return after, ""
			}
			return after, strings.Join(docLines, "\n")
		}
	}
	if len(docLines) == 0 {
		return after, ""
	}
	return after, strings.Join(docLines, "\n")
}

func mergeDocComments(before, after string) string {
	switch {
	case before == "":
		return after
	case after == "":
		return before
	default:
		return before + "\n" + after
	}
}

func firstNestedAssertion(n ast.Node) (line, col int, ok bool) {
	switch v := n.(type) {
	case nil:
		return 0, 0, false
	case *ast.Assertion:
		return v.Line, v.Col, true
	case *ast.PatternDestructure:
		if v.AssertLine > 0 {
			return v.AssertLine, v.AssertCol, true
		}
		return v.Line, v.Col, true
	case *ast.Block:
		for _, stmt := range v.Stmts {
			if line, col, ok := firstNestedAssertion(stmt); ok {
				return line, col, true
			}
		}
	case *ast.ExprStmt:
		return firstNestedAssertion(v.Expr)
	case *ast.Binding:
		return firstNestedAssertion(v.Value)
	case *ast.With:
		return firstNestedAssertion(v.Value)
	case *ast.Subtests:
		// The statement fails as one assertion does, whatever its body
		// holds: a row may fail by a helper's final Err(AssertionFailure),
		// which only the checker can see. The checker rejects a body that
		// can never fail.
		return v.Line, v.Col, true
	case *ast.Defer:
		return firstNestedAssertion(v.Call)
	case *ast.TupleDestructure:
		return firstNestedAssertion(v.Value)
	case *ast.StructDestructure:
		return firstNestedAssertion(v.Value)
	case *ast.DistinctDestructure:
		return firstNestedAssertion(v.Value)
	case *ast.PatternBinding:
		if line, col, ok := firstNestedAssertion(v.Value); ok {
			return line, col, true
		}
		if v.Else == nil {
			return 0, 0, false
		}
		if v.Else.Block != nil {
			return firstNestedAssertion(v.Else.Block)
		}
		for _, arm := range v.Else.Arms {
			if line, col, ok := firstNestedAssertion(arm.Guard); ok {
				return line, col, true
			}
			if line, col, ok := firstNestedAssertion(arm.Body); ok {
				return line, col, true
			}
		}
	case *ast.Binary:
		if line, col, ok := firstNestedAssertion(v.Left); ok {
			return line, col, true
		}
		return firstNestedAssertion(v.Right)
	case *ast.Unary:
		return firstNestedAssertion(v.Right)
	case *ast.GroupedExpr:
		return firstNestedAssertion(v.Expr)
	case *ast.Capture:
		return firstNestedAssertion(v.Body)
	case *ast.Call:
		if line, col, ok := firstNestedAssertion(v.Func); ok {
			return line, col, true
		}
		for _, arg := range v.Args {
			if line, col, ok := firstNestedAssertion(arg); ok {
				return line, col, true
			}
		}
	case *ast.NamedArg:
		return firstNestedAssertion(v.Value)
	case *ast.FieldAccess:
		return firstNestedAssertion(v.Object)
	case *ast.ListLit:
		for _, item := range v.Operands() {
			if line, col, ok := firstNestedAssertion(item); ok {
				return line, col, true
			}
		}
	case *ast.TupleLit:
		for _, item := range v.Items {
			if line, col, ok := firstNestedAssertion(item); ok {
				return line, col, true
			}
		}
	case *ast.MapLit:
		for _, s := range v.Spreads {
			if line, col, ok := firstNestedAssertion(s.Head); ok {
				return line, col, true
			}
		}
		for _, entry := range v.Entries {
			if line, col, ok := firstNestedAssertion(entry.Key); ok {
				return line, col, true
			}
			if line, col, ok := firstNestedAssertion(entry.Value); ok {
				return line, col, true
			}
		}
	case *ast.StructLit:
		for _, field := range v.Fields {
			if line, col, ok := firstNestedAssertion(field.Value); ok {
				return line, col, true
			}
		}
	case *ast.If:
		if line, col, ok := firstNestedAssertion(v.Cond); ok {
			return line, col, true
		}
		if line, col, ok := firstNestedAssertion(v.Then); ok {
			return line, col, true
		}
		return firstNestedAssertion(v.Else)
	case *ast.Case:
		if line, col, ok := firstNestedAssertion(v.Value); ok {
			return line, col, true
		}
		for _, branch := range v.Branches {
			if line, col, ok := firstNestedAssertion(branch.Guard); ok {
				return line, col, true
			}
			if line, col, ok := firstNestedAssertion(branch.Body); ok {
				return line, col, true
			}
		}
	case *ast.Lambda:
		return firstNestedAssertion(v.Body)
	case *ast.Then:
		return firstNestedAssertion(v.Fn())
	case *ast.Tap:
		return firstNestedAssertion(v.Fn())
	case *ast.TryOp:
		return firstNestedAssertion(v.Expr)
	case *ast.Unwrap:
		return firstNestedAssertion(v.Expr)
	case *ast.Dbg:
		return firstNestedAssertion(v.Expr)
	case *ast.Return:
		return firstNestedAssertion(v.Value)
	case *ast.Break:
		return firstNestedAssertion(v.Value)
	case *ast.ConcurrentBlock:
		return firstNestedAssertion(v.Body)
	}
	return 0, 0, false
}

func (p *Parser) parseStmt() (ast.Node, string, []ast.Trivia, error) {
	if err := p.rejectDecorator(); err != nil {
		return nil, "", nil, err
	}
	attachedTests, attachedDoc, attachedLeading, err := p.parseAttachedTestPromptsAndDoc()
	if err != nil {
		return nil, "", nil, err
	}
	if err := p.rejectDecorator(); err != nil {
		return nil, "", nil, err
	}

	start := p.pos
	node, err := p.parseStmtInner()
	if err != nil {
		return nil, "", nil, err
	}
	p.recordSpan(node, start)

	if len(attachedTests) > 0 {
		if err := attachDeclarationAttachedTests(node, attachedTests, declarationContext(node)); err != nil {
			return nil, "", nil, err
		}
	}
	return node, attachedDoc, attachedLeading, nil
}

func declarationContext(node ast.Node) string {
	switch node.(type) {
	case *ast.FuncDef:
		return "a function declaration"
	case *ast.ExternFunc:
		return "a host fn declaration"
	case *ast.StructDef:
		return "a struct declaration"
	case *ast.EnumDef:
		return "an enum declaration"
	case *ast.TypeDef:
		return "a type declaration"
	case *ast.ExternType:
		return "a host type declaration"
	case *ast.TypeAlias:
		return "a typealias declaration"
	case *ast.InterfaceDef:
		return "an interface declaration"
	case *ast.ImplBlock:
		return "an impl block"
	case *ast.ImplConformance:
		return "a derive declaration"
	case *ast.OnceBinding:
		return "a once binding"
	default:
		return "this declaration kind"
	}
}

func attachDeclarationAttachedTests(node ast.Node, tests []ast.AttachedTest, context string) error {
	if len(tests) == 0 {
		return nil
	}
	if !attachAttachedTests(node, tests) {
		return errorAt(tests[0].Line, tests[0].Col, "attached test prompt is not supported on %s", context)
	}
	return nil
}

func attachAttachedTests(node ast.Node, tests []ast.AttachedTest) bool {
	switch n := node.(type) {
	case *ast.FuncDef:
		n.AttachedTests = tests
	case *ast.ExternFunc:
		n.AttachedTests = tests
	case *ast.StructDef:
		n.AttachedTests = tests
	case *ast.EnumDef:
		n.AttachedTests = tests
	case *ast.TypeDef:
		n.AttachedTests = tests
	case *ast.ExternType:
		n.AttachedTests = tests
	case *ast.TypeAlias:
		n.AttachedTests = tests
	case *ast.InterfaceDef:
		n.AttachedTests = tests
	case *ast.ImplBlock:
		n.AttachedTests = tests
	case *ast.ImplConformance:
		n.AttachedTests = tests
	case *ast.OnceBinding:
		n.AttachedTests = tests
	default:
		return false
	}
	return true
}

func rejectAttachedTestsOnNonDeclaration(tests []ast.AttachedTest, context string) error {
	if len(tests) == 0 {
		return nil
	}
	return errorAt(tests[0].Line, tests[0].Col, "attached test prompt is not supported on %s", context)
}

// nestedTestMessage is the error at a `test` inside a body: a function's, a
// lambda's, a test's, a `once` initializer's or any block in one.
const nestedTestMessage = "a `test` is declared at the top level of a file or in a `group`; it cannot be nested inside a body"

// nestedGroupMessage is the error at a `group "name"` inside a body.
const nestedGroupMessage = "a `group` is declared at the top level of a file; it cannot be nested inside a body"

// parseBlockStmt parses one statement of a block body.
func (p *Parser) parseBlockStmt() (ast.Node, string, []ast.Trivia, error) {
	p.blockDepth++
	defer func() { p.blockDepth-- }()
	return p.parseStmt()
}

func (p *Parser) parseStmtInner() (ast.Node, error) {
	if err := p.confusedStmt(); err != nil {
		return nil, err
	}
	if p.peekAt(1).Type == token.EQ {
		if err := keywordAsName(p.peek(), "a binding"); err != nil {
			return nil, err
		}
	}
	if p.peek().Type == token.EXPORT {
		return p.parseExportFunc()
	}
	// Inline visibility modifier: `pub fn`, `pub type`, `pub opaque type`,
	// `pub interface`, `pub typealias`, `pub once`, and `pub host (fn|type)`.
	if p.peek().Type == token.PUB {
		pubTok := p.peek()
		if p.blockDepth > 0 {
			return nil, errorAt(pubTok.Line, pubTok.Col, "`pub` applies to top-level declarations only")
		}
		p.advance() // consume PUB
		if p.atEnd() {
			return nil, errorAt(pubTok.Line, pubTok.Col, "expected 'fn', 'struct', 'enum', 'type', 'opaque', 'interface', 'typealias', 'once', or 'host' after 'pub'")
		}
		switch p.peek().Type {
		case token.FN:
			return p.parseFuncDef(true, false)
		case token.STRUCT:
			return p.parseStructDef(true, false)
		case token.ENUM:
			return p.parseEnumDef(true, false)
		case token.TYPE:
			return p.parseTypeDefOrForeignBinding(true, false)
		case token.SUBTYPE:
			return p.parseTypeDef(true, false)
		case token.OPAQUE:
			p.advance() // consume OPAQUE
			if p.atEnd() {
				return nil, errorAt(pubTok.Line, pubTok.Col, "'pub opaque' must be followed by 'struct', 'enum', or 'type'")
			}
			switch p.peek().Type {
			case token.STRUCT:
				return p.parseStructDef(true, true)
			case token.ENUM:
				return p.parseEnumDef(true, true)
			case token.TYPE:
				return p.parseTypeDefOrForeignBinding(true, true)
			case token.SUBTYPE:
				return p.parseTypeDef(true, true)
			default:
				return nil, errorAt(pubTok.Line, pubTok.Col, "'pub opaque' must be followed by 'struct', 'enum', or 'type'")
			}
		case token.INTERFACE:
			return p.parseInterfaceDef(true)
		case token.TYPEALIAS:
			return p.parseTypeAlias(true)
		case token.ONCE:
			return p.parseOnceBinding(true)
		case token.IMPORT:
			return p.parseImportStmt(&pubTok)
		case token.EXPORT:
			return nil, errorAt(pubTok.Line, pubTok.Col, "an exported function takes no `pub`: write `export fn`")
		case token.IDENT:
			if p.peek().Lexeme != "host" {
				if p.startsKeywordDecl() {
					return p.parseKeywordDecl(true)
				}
				if kw := p.peek(); p.peekAt(1).Type == token.TYPE_IDENT {
					// `pub strct Point`.
					return nil, errorAt(kw.Line, kw.Col, "`%s` declares nothing: a type is declared with `struct`, `enum` or `type`", kw.Lexeme)
				}
				return nil, errorAt(pubTok.Line, pubTok.Col, "'pub' is not valid before %s", tokenShown(p.peek()))
			}
			return p.parseHost(true, false)
		case token.EXTERN:
			return nil, errorAt(pubTok.Line, pubTok.Col, "runtime-provided declarations use `host`, not `extern`")
		default:
			return nil, errorAt(pubTok.Line, pubTok.Col, "'pub' is not valid before %s", tokenShown(p.peek()))
		}
	}

	if p.peek().Type == token.IDENT && p.peek().Lexeme == "gopkg" {
		return p.parseGoPackageDecl()
	}

	if p.peek().Type == token.IDENT && p.peek().Lexeme == "go" {
		if p.peekAt(1).Type == token.LBRACE {
			return nil, errorAt(p.peek().Line, p.peek().Col, "Nomi has no `go { ... }` blocks; declare a Go package with `gopkg \"import/path\" as alias` and bind its functions and types with `go alias.Symbol`")
		}
		return nil, errorAt(p.peek().Line, p.peek().Col, "Go package handles use `gopkg \"import/path\"`")
	}

	// `extern` is reserved for the FFI surface, but runtime-provided
	// declarations use the clearer `host` spelling.
	if p.peek().Type == token.EXTERN {
		return p.parseExtern(false, false)
	}

	// Host declarations: host fn ... or host type ...
	if p.startsHostDecl() {
		return p.parseHost(false, false)
	}

	// Function definition: fn name(...) { ... }. A `fn` also starts a
	// lambda (`fn x -> x + 1`). Inside a block startsFuncDecl tells them
	// apart; at the top level, where a declaration is what belongs, only a
	// `fn` whose next tokens can begin nothing but a lambda's parameters is
	// one, so a declaration missing its `(` keeps the declaration's error.
	if p.peek().Type == token.FN && (p.blockDepth > 0 && p.startsFuncDecl() || p.blockDepth == 0 && !p.startsLambda()) {
		return p.parseFuncDef(false, false)
	}

	// Interface definition: Interface Name { ... }
	if p.peek().Type == token.INTERFACE {
		return p.parseInterfaceDef(false)
	}

	if p.peek().Type == token.IDENT && p.peek().Lexeme == "implements" {
		return nil, errorAt(p.peek().Line, p.peek().Col, "interface implementation uses `impl`, not `implements`")
	}

	// Top-level derive: derive [<generics>] Iface for Receiver.
	if p.peek().Type == token.IDENT && p.peek().Lexeme == "derive" {
		return p.parseDeriveDecl()
	}

	// A keyword declaration: two names in a row at the top level, or a
	// qualified name and a name, by the general rule
	// `[pub] [module.]keyword name [(params)] [-> type] [[Tag]raw body]`.
	if p.blockDepth == 0 && p.startsKeywordDecl() {
		return p.parseKeywordDecl(false)
	}

	// Top-level impl: impl [<generics>] Iface for Receiver { ... }.
	// The header names the one interface; the body holds plain `fn` /
	// `host fn` methods.
	if p.peek().Type == token.IMPL {
		return p.parseImplBlock()
	}

	// Import statement: import Path
	if p.peek().Type == token.IMPORT {
		return p.parseImportStmt(nil)
	}

	// Once binding: once name: T = expression
	if p.peek().Type == token.ONCE {
		return p.parseOnceBinding(false)
	}

	// Struct definition: struct Name { ... }
	if p.peek().Type == token.STRUCT {
		return p.parseStructDef(false, false)
	}

	// Enum definition: enum Name { ... }
	if p.peek().Type == token.ENUM {
		return p.parseEnumDef(false, false)
	}

	// Type definition or external type binding: type Name [InnerType] /
	// [opaque] type RawConn go ffi.Conn
	if p.peek().Type == token.TYPE {
		return p.parseTypeDefOrForeignBinding(false, false)
	}

	// Subtype: subtype Name Parent [and Parent...] [where ...] [when rule]
	if p.peek().Type == token.SUBTYPE {
		return p.parseTypeDef(false, false)
	}

	// Opaque distinct-type / struct / enum (private): opaque (struct|enum|type) Name ...
	if p.peek().Type == token.OPAQUE {
		opaqueTok := p.peek()
		p.advance() // consume OPAQUE
		if p.atEnd() {
			return nil, errorAt(opaqueTok.Line, opaqueTok.Col, "'opaque' must be followed by 'struct', 'enum', or 'type'")
		}
		switch p.peek().Type {
		case token.STRUCT:
			return p.parseStructDef(false, true)
		case token.ENUM:
			return p.parseEnumDef(false, true)
		case token.TYPE:
			return p.parseTypeDefOrForeignBinding(false, true)
		case token.SUBTYPE:
			return p.parseTypeDef(false, true)
		default:
			return nil, errorAt(opaqueTok.Line, opaqueTok.Col, "'opaque' must be followed by 'struct', 'enum', or 'type'")
		}
	}

	// Type alias: typealias Name Target
	if p.peek().Type == token.TYPEALIAS {
		return p.parseTypeAlias(false)
	}

	// Return statement: return [expr]
	if p.peek().Type == token.RETURN {
		return p.parseReturn()
	}

	// Break statement: break [expr]
	if p.peek().Type == token.BREAK {
		return p.parseBreak()
	}

	// Continue statement: continue
	if p.peek().Type == token.CONTINUE {
		return p.parseContinue()
	}

	if p.peek().Type == token.DEFER {
		return p.parseDefer()
	}

	// `with App.field = value`: an application-field override lasting to
	// the end of the enclosing block.
	if p.peek().Type == token.WITH {
		return p.parseWith()
	}

	// Test declarations: test "name" { ... } / group "name" { ... }. `group`
	// is a contextual keyword, read as one only at the top level.
	if p.peek().Type == token.TEST || (p.blockDepth == 0 && p.atGroupStart()) {
		if p.blockDepth > 0 {
			// A test is a declaration of the file or of a group. The
			// nested one is still read, so the rest of the body parses
			// and an editor keeps its scopes.
			tok := p.peek()
			p.softError(ParseError{Line: tok.Line, Col: tok.Col, Message: nestedTestMessage})
		}
		return p.parseTestDecl()
	}
	// In a body `group` is an ordinary name, but a name followed on its
	// line by a string starts no statement, so `group "name"` there is a
	// misplaced group. It is read as one, as a nested `test` is.
	if p.blockDepth > 0 && p.atGroupStart() && p.peekAt(1).Type != token.NEWLINE {
		tok := p.peek()
		p.softError(ParseError{Line: tok.Line, Col: tok.Col, Message: nestedGroupMessage})
		return p.parseTestDecl()
	}

	// Assertions: assert expr / refute expr / assert pattern = expr
	if p.peek().Type == token.ASSERT || p.peek().Type == token.REFUTE {
		return p.parseAssertion()
	}

	// `subtests rows, pattern { body }`: a contextual keyword, so a name
	// `subtests` keeps working everywhere else.
	if node, ok, err := p.tryParseSubtests(); ok || err != nil {
		return node, err
	}

	// Struct destructuring: .{ident, ident} = expr  or  .{ident: ident, ...} = expr
	if p.braceOpensStruct(0) {
		savedPos := p.pos
		line := p.peek().Line
		col := p.peek().Col
		p.advance() // consume LBRACE
		var lc listComments
		p.listGap(&lc)

		var fields []ast.StructPatternField
		// bare holds the fields written as their names alone, reported
		// (barePunError) once the statement is a destructure.
		var bare []token.Token
		valid := true
		for valid {
			if p.atEnd() || p.peek().Type != token.IDENT {
				valid = false
				break
			}
			fieldTok := p.peek()
			fieldName := fieldTok.Lexeme
			p.advance()
			spf := ast.StructPatternField{Name: fieldName, NameLine: fieldTok.Line, NameCol: fieldTok.Col, Binding: fieldName, BindingLine: fieldTok.Line, BindingCol: fieldTok.Col}

			switch {
			case !p.atEnd() && p.peek().Type == token.COLON:
			case p.bareFieldEnds():
				bare = append(bare, fieldTok)
			default:
				valid = false
			}
			if !valid {
				break
			}
			if p.peek().Type == token.COLON && !p.punColonEndsAt(0, token.RBRACE) {
				p.advance() // consume COLON
				bindTok, inner, ok := p.parseDestructureName()
				if !ok || bindTok.Type != token.IDENT {
					valid = false
					break
				}
				spf.Comments.After = append(spf.Comments.After, inner...)
				spf.Binding = bindTok.Lexeme
				spf.BindingLine = bindTok.Line
				spf.BindingCol = bindTok.Col
			}
			if !p.atEnd() && p.peek().Type == token.COLON {
				p.advance() // consume the COLON of a punned `name:`
			}
			fields = append(fields, spf)
			lc.item(fieldComments(&fields[len(fields)-1].Comments))
			p.listAfter(&lc)

			// Skip comma/newline separators
			end := p.pos
			if !p.atEnd() && (p.peek().Type == token.COMMA || p.peek().Type == token.NEWLINE) {
				p.advance()
				p.listGap(&lc)
			}

			if !p.atEnd() && p.peek().Type == token.RBRACE {
				break
			}
			// Two fields need a comma between them. Leave the source to
			// the struct literal parse below, which reports it.
			if !p.commaSince(end) {
				valid = false
			}
		}

		if valid && len(fields) > 0 && !p.atEnd() && p.peek().Type == token.RBRACE {
			lc.close()
			p.advance() // consume RBRACE
			if !p.atEnd() && p.peek().Type == token.EQ {
				for _, f := range bare {
					p.softError(barePunError(f, ""))
				}
				p.advance() // consume EQ
				val, err := p.parseExpr(1)
				if err != nil {
					return nil, err
				}
				return p.withBindingElse(savedPos, &ast.StructDestructure{Fields: fields, Value: val, Line: line, Col: col}, val, line, col, false)
			}
		}

		// Not a struct destructure — restore position
		p.pos = savedPos
	}

	// Tuple destructuring: (ident, ident, ...) = expr
	if p.peek().Type == token.LPAREN {
		savedPos := p.pos
		line := p.peek().Line
		col := p.peek().Col
		p.advance() // consume LPAREN

		var bindings []*ast.Ident
		var discards []*ast.WildcardPattern
		var lc listComments
		lc.open(p)
		valid := true
		for valid {
			if p.atEnd() {
				valid = false
				break
			}
			t, inner, ok := p.parseDestructureName()
			if !ok {
				valid = false
				break
			}
			if t.Type == token.IDENT {
				id := &ast.Ident{Name: t.Lexeme, Line: t.Line, Col: t.Col}
				if len(inner) > 0 {
					nodeComments(id)().Before = inner
				}
				lc.item(nodeComments(id))
				bindings = append(bindings, id)
			} else {
				// A wildcard has no node to keep comments (listComments.item).
				lc.pending = append(lc.pending, inner...)
				lc.item(nil)
				bindings = append(bindings, nil) // nil = wildcard
				discards = append(discards, &ast.WildcardPattern{Line: t.Line, Col: t.Col})
			}
			p.listAfter(&lc)

			if p.atEnd() {
				valid = false
				break
			}
			if p.peek().Type == token.RPAREN {
				lc.close()
				p.advance() // consume RPAREN
				break
			}
			if p.peek().Type != token.COMMA {
				valid = false
				break
			}
			p.advance() // consume COMMA
			p.listAfter(&lc)
		}

		if valid && len(bindings) >= 2 && !p.atEnd() && p.peek().Type == token.EQ {
			p.advance() // consume EQ
			val, err := p.parseExpr(1)
			if err != nil {
				return nil, err
			}
			return p.withBindingElse(savedPos, &ast.TupleDestructure{Bindings: bindings, Discards: discards, Value: val, Line: line, Col: col}, val, line, col, false)
		}

		// Not a tuple destructure — restore position
		p.pos = savedPos
	}

	// Distinct type destructure: TypeName(binding) = expr or
	// module.TypeName(binding) = expr.
	if p.peek().Type == token.TYPE_IDENT || (p.peek().Type == token.IDENT && p.peekAt(1).Type == token.DOT) {
		savedPos := p.pos
		typeExpr, typeName, typeLine, typeCol, ok := p.parseDistinctDestructureTypePrefix()
		if !ok || p.atEnd() || p.peek().Type != token.LPAREN {
			p.pos = savedPos
		} else {
			p.advance() // consume LPAREN

			// A comment around the binding has no slot here; it stays
			// unclaimed, and attachDangling places it, as the variant
			// pattern this statement would otherwise be read as does.
			p.listBoundaryComments()
			var binding *ast.Ident
			// A comment in the binding's parentheses stays unclaimed, and
			// attachDangling places it.
			bt, _, valid := p.parseDestructureName()
			if valid && bt.Type == token.IDENT {
				binding = &ast.Ident{Name: bt.Lexeme, Line: bt.Line, Col: bt.Col}
			}
			p.listBoundaryComments()
			if valid && !p.atEnd() && p.peek().Type == token.RPAREN {
				p.advance() // consume RPAREN
				if !p.atEnd() && p.peek().Type == token.EQ {
					p.advance() // consume EQ
					value, err := p.parseExpr(1)
					if err != nil {
						return nil, err
					}
					return p.withBindingElse(savedPos, &ast.DistinctDestructure{
						TypeName:     typeName,
						TypeNameExpr: typeExpr,
						Binding:      binding,
						Value:        value,
						Line:         typeLine,
						Col:          typeCol,
					}, value, typeLine, typeCol, true)
				}
			}
			p.pos = savedPos
		}
	}

	// Binding: IDENT EQ expr / _ EQ expr / IDENT COLON TypeExpr EQ expr /
	// _ COLON TypeExpr EQ expr (but not IDENT EQEQ — that's an equality
	// expression).
	if (p.peek().Type == token.IDENT || p.peek().Type == token.UNDERSCORE) &&
		(p.peekAt(1).Type == token.EQ || p.peekAt(1).Type == token.COLON) {
		start := p.pos
		tok := p.peek()
		p.advance() // consume binding name

		var typeAnn ast.TypeExpr
		if p.peek().Type == token.COLON {
			p.advance() // consume COLON
			ann, err := p.parseTypeAnnotation()
			if err != nil {
				return nil, err
			}
			typeAnn = ann
		}

		if p.peek().Type != token.EQ {
			got := p.peek()
			return nil, errorAt(got.Line, got.Col, "expected `=` after binding name%s, got %s", annotationContext(typeAnn), tokenShown(got))
		}
		p.advance() // consume EQ

		value, err := p.parseExpr(1)
		if err != nil {
			return nil, err
		}
		return p.withBindingElse(start, &ast.Binding{
			Name:           tok.Lexeme,
			TypeAnnotation: typeAnn,
			Value:          value,
			Line:           tok.Line,
			Col:            tok.Col,
		}, value, tok.Line, tok.Col, false)
	}

	// Any other pattern followed by `=`: `Ok((w, h)) = parse(text) else { ... }`.
	if p.canStartPattern() {
		if node, ok, err := p.tryParsePatternBinding(); ok || err != nil {
			return node, err
		}
	}

	outerStmt := p.stmtExpr
	p.stmtExpr = p.pos + 1
	expr, err := p.parseExpr(1)
	p.stmtExpr = outerStmt
	if err != nil {
		return nil, err
	}
	if st, ok := expr.(*ast.Subtests); ok {
		// `rows |> subtests pattern { body }` is the `subtests` statement.
		return st, nil
	}

	return &ast.ExprStmt{Expr: expr, Line: expr.LineNum(), Col: 0}, nil
}

// startsFuncDecl reports whether the `fn` at the cursor starts a function
// declaration rather than a lambda: a name followed by its parameter list's
// `(` or its type parameters' `<`. Anything else after `fn` (`->`, a
// parameter followed by `,`, `:`, `=` or `->`, or a pattern) is a lambda's
// parameter list. Function names are snake_case, so `fn Duration(ns) -> ns`
// is a lambda that takes a `Duration` apart.
func (p *Parser) startsFuncDecl() bool {
	name, next := p.peekAt(1), p.peekAt(2)
	return name.Type == token.IDENT && (next.Type == token.LPAREN || next.Type == token.LT)
}

// startsLambda reports whether the `fn` at the cursor can only start a
// lambda: `->` follows it, or a pattern no function name begins (`(a, b)`,
// `{`, `[`, `{`, `[`, `_`, `.Variant`), or a name followed by what follows a
// lambda parameter (`,`, `:`, `=`, `->`, `as`). A capitalized name, or a
// `(` holding a parameter with its type (`fn (x: Int)`), stays a
// declaration's here, so `fn Add(x: Int)` at the top level reports its name
// rather than a lambda's missing `->`.
func (p *Parser) startsLambda() bool {
	next := p.peekAt(1)
	switch next.Type {
	case token.ARROW, token.HASH, token.PERCENT, token.LBRACKET, token.LBRACE, token.UNDERSCORE, token.DOT:
		return true
	case token.LPAREN:
		return p.peekAt(2).Type != token.IDENT || p.peekAt(3).Type != token.COLON
	case token.IDENT:
		switch p.peekAt(2).Type {
		case token.COMMA, token.COLON, token.EQ, token.ARROW, token.AS:
			return true
		}
	case token.TYPE_IDENT:
		// A headed bracket pattern, `fn Items[x] -> x`, which no
		// declaration's name is followed by.
		if p.peekAt(2).Type == token.LBRACKET {
			return true
		}
	}
	return false
}

// parseDestructureName consumes the name a destructuring binds in one of its
// slots, `n` or `_`, and returns its token. Parentheses around it change
// nothing: `{"k" => (n)} = m`, `Meters((n)) = d` and `((a), b) = t` are the
// destructures without them, as `Some((n))` is the pattern `Some(n)`. On
// failure the position is left wherever it stopped; the caller restores it.
func (p *Parser) parseDestructureName() (token.Token, []ast.Trivia, bool) {
	// The comments inside the parentheses are returned for the caller to
	// keep with the name.
	var comments []ast.Trivia
	take := func() {
		same, own := p.listBoundaryComments()
		comments = append(append(comments, same...), own...)
	}
	depth := 0
	for !p.atEnd() && p.peek().Type == token.LPAREN {
		depth++
		p.advance()
		take()
	}
	if p.atEnd() || (p.peek().Type != token.IDENT && p.peek().Type != token.UNDERSCORE) {
		return token.Token{}, nil, false
	}
	name := p.peek()
	p.advance()
	for ; depth > 0; depth-- {
		take()
		if p.atEnd() || p.peek().Type != token.RPAREN {
			return token.Token{}, nil, false
		}
		p.advance()
	}
	return name, comments, true
}

// parseExpr is the Pratt parsing core.
func (p *Parser) parseExpr(minPrec int) (ast.Node, error) {
	return p.parseExprWithPipeStop(minPrec, false)
}

func (p *Parser) parseExprWithPipeStop(minPrec int, stopAtPipe bool) (ast.Node, error) {
	if err := p.enterNested(); err != nil {
		return nil, err
	}
	defer p.leaveNested()
	p.exprParses++
	start := p.pos
	var left ast.Node
	var err error
	if !p.atEnd() && p.peek().Type == token.NOT && minPrec <= notOperandPrecedence {
		left, err = p.parseNot(stopAtPipe)
	} else {
		left, err = p.parsePrefixWithPipeStop(stopAtPipe)
	}
	if err != nil {
		return nil, err
	}

	for {
		// Each operand, call and access the loop builds spans from the
		// expression's first token to the last one consumed so far.
		p.recordSpan(left, start)
		if p.atEnd() {
			break
		}
		var leadingForRight []ast.Trivia
		if trivia, ok := p.consumeStandaloneInfixComment(minPrec); ok {
			leadingForRight = trivia
		}
		// Tolerate a trailing comment immediately followed by an infix
		// continuation (e.g., `foo() // note` on one line, `|> bar()` on
		// the next). When the token after the COMMENT would itself advance
		// the expression, we consume the COMMENT silently so the expression
		// keeps parsing. Otherwise we leave the COMMENT in place so the
		// statement-level trailing-comment logic can attach it.
		if p.peek().Type == token.COMMENT {
			if p.pos+1 < len(p.tokens) && p.infixPrecedenceAt(p.pos+1) >= minPrec {
				// Mid-expression COMMENT tokens between infix operators attach
				// as TRAILING trivia so formatters can emit them after the
				// corresponding step (e.g. mid-pipe trailing comments:
				// `foo() // note` before `|> bar()`).
				//
				// When `left` is itself a Binary (we're in the middle of a
				// chain), attach to its RHS — that's the "step" the comment
				// actually follows. Otherwise attach to `left` itself (first
				// step in a chain).
				tk := p.peek()
				target := left
				if b, ok := left.(*ast.Binary); ok && b.Right != nil {
					target = b.Right
				}
				if ht, ok := target.(ast.HasTrivia); ok {
					ht.AddTrailing(ast.Trivia{
						Kind: ast.TriviaComment,
						Text: tk.Lexeme,
						Line: tk.Line,
						Col:  tk.Col,
					})
				}
				p.advance()
				continue
			}
		}
		// A postfix `!`, `Map.get(m, k)!`, unwraps the expression's Result
		// or Maybe. It is written against the expression, on its line; a
		// `!` that starts the next line is the prefix `!` parsePrefix
		// rejects.
		if bang := p.peek(); bang.Type == token.BANG && p.pos > 0 && p.tokens[p.pos-1].Line == bang.Line && postfixBangAllowed(p.tokens[p.pos-1]) {
			p.advance()
			left = &ast.Unwrap{Expr: left, Line: bang.Line, Col: bang.Col}
			continue
		}
		// A postfix `?`, `parse(text)?`, propagates the expression's Err or
		// None out of the enclosing function and is otherwise its payload.
		// Like `!`, it is written against the expression, on its line. A
		// `?` after a pipe stage the stage itself did not take (`|> if c {
		// a } else { b }?`) is a `?` stage of the pipe.
		if q := p.peek(); q.Type == token.QUESTION && p.pos > 0 && p.tokens[p.pos-1].Line == q.Line && postfixQuestionAllowed(p.tokens[p.pos-1]) {
			p.advance()
			if b, isPipe := left.(*ast.Binary); isPipe && b.Op == "|>" {
				left = pipeNode(left, &ast.TryOp{Line: q.Line, Col: q.Col}, q.Line, q.Col)
			} else {
				left = &ast.TryOp{Expr: left, Line: q.Line, Col: q.Col}
			}
			continue
		}
		if err := p.subscriptAt(start); err != nil {
			return nil, err
		}
		// Turbofish: `f<T>(...)` — explicit type args on a call. Speculatively
		// parse a `<Type, ...>` list immediately followed by `(`; otherwise `<`
		// is the comparison operator handled below. Restricted to callable
		// left-hand sides (a name or a module/field path). The trailing-`(`
		// requirement keeps this from misreading ordinary comparisons; the only
		// residual ambiguity, `expr < Type > (args)`, is virtually never a valid
		// comparison (it would compare a Bool).
		if p.peek().Type == token.LT && isTurbofishCallable(left) {
			if typeArgs, ok := p.tryParseTurbofish(); ok {
				lp := p.peek()
				p.advance() // consume LPAREN
				args, end, err := p.parseArgList()
				if err != nil {
					return nil, err
				}
				left = &ast.Call{Func: left, Args: args, EndTrivia: end, TypeArgs: typeArgs, Line: lp.Line, Col: lp.Col}
				continue
			}
			// `List<String>.from_json(json)`: a type with arguments as a
			// call's owner (type_owner_call.go).
			if err := p.typeOwnerCall(left); err != nil {
				return nil, err
			}
		}

		tok := p.peek()
		if stopAtPipe && tok.Type == token.PIPE {
			break
		}
		if p.atOrOperatorSpelledBars(tok) {
			return nil, errorAt(tok.Line, tok.Col, "Nomi spells logical or `or`: write `a or b`, not `a || b`")
		}
		if p.atConcatSpelledPluses(tok) {
			// `[n] ++ rest`: Haskell's and Elixir's concatenation. The
			// plain error at the second `+` would say it needs an operand.
			return nil, ParseError{Line: tok.Line, Col: tok.Col,
				Message: "Nomi joins two lists, or two strings, with `+`: write `a + b`, not `a ++ b`",
				Fix:     Replace("Write `+`", tok.Line, tok.Col, tok.Line, tok.Col+2, "+")}
		}
		shr := p.shiftRightAt(p.pos)
		if !shr && tok.Type == token.GT && p.adjacentGTs(p.pos) && p.prevLine() == tok.Line {
			return nil, errorAt(tok.Line, tok.Col, "Nomi spells shift right `>>>`: write `a >>> n`, not `a >> n`")
		}
		if tok.Type == token.NOT && p.peekAt(1).Type == token.IN && p.prevLine() == tok.Line {
			// `x not in xs`: Python's spelling. Nomi negates the test.
			return nil, ParseError{Line: tok.Line, Col: tok.Col,
				Message: "`not in` is not an operator",
				Hints:   []string{"to test that a collection does not hold a value, write `not x in xs`"}}
		}
		if tok.Type == token.LPAREN && p.pos > 0 && tokenEndLine(p.tokens[p.pos-1]) != tok.Line {
			// A call's `(` is on the line its callee ends on. One that
			// starts a later line starts a tuple or a grouping, a statement
			// of its own: `x = f()!` and then `(a, b) = pair`.
			break
		}
		prec := p.infixPrecedenceAt(p.pos)
		if prec < minPrec {
			break
		}

		switch tok.Type {
		case token.DOT:
			p.advance() // consume DOT
			field := p.peek()
			if field.Type == token.INT || field.Type == token.FLOAT {
				// `t.0`, `t.1.0`: a tuple's items are read by ordinal
				// name. The error says which, and the parse goes on as if
				// it were written, each name at its digits.
				names, err := p.tupleIndexError(receiverSpelling(left), field)
				if err != nil {
					return nil, err
				}
				p.advance()
				col, dot, dotLine := field.Col, tok.Col, tok.Line
				for i, name := range names {
					left = &ast.FieldAccess{Object: left, Field: &ast.Ident{Name: name, Line: field.Line, Col: col}, Line: dotLine, Col: dot}
					dotLine = field.Line
					dot = col + len(strings.Split(field.Lexeme, ".")[i])
					col = dot + 1
				}
				break
			}
			if field.Type == token.LBRACE && adjacent(tok, field) {
				return nil, errorAt(tok.Line, tok.Col, "a field name follows `.` after a value; `{` starts a struct literal of its own, written where a value starts")
			}
			if field.Type != token.IDENT && field.Type != token.TYPE_IDENT {
				return nil, errorAt(tok.Line, tok.Col, "expected field name after '.'")
			}
			p.advance()
			left = &ast.FieldAccess{Object: left, Field: &ast.Ident{Name: field.Lexeme, Line: field.Line, Col: field.Col}, Line: tok.Line, Col: tok.Col}

		case token.LPAREN:
			p.advance() // consume LPAREN
			args, end, err := p.parseArgList()
			if err != nil {
				return nil, err
			}
			left = &ast.Call{Func: left, Args: args, EndTrivia: end, Line: tok.Line, Col: tok.Col}

		case token.DOTDOT, token.DOTDOTEQ:
			// Bounded range operator: requires both operands. The
			// open-ended forms (`5..`, `5..=`) have been removed —
			// use `Range.from(N)` instead.
			p.advance() // consume DOTDOT/DOTDOTEQ
			if p.atEnd() || !canStartRangeOperand(p.peek().Type) {
				return nil, errorAt(tok.Line, tok.Col, "range requires a right-hand operand; "+
					"open-ended ranges have been removed — "+
					"use `Range.from(N)` for unbounded ascending from N")
			}
			end, err := p.parseExprWithPipeStop(prec+1, stopAtPipe)
			if err != nil {
				return nil, err
			}
			left = &ast.RangeLit{
				Start:     left,
				End:       end,
				Inclusive: tok.Type == token.DOTDOTEQ,
				Line:      tok.Line, Col: tok.Col,
			}

		case token.PIPE:
			p.advance()
			if p.atSubtestsStage() {
				// The stage ends the statement, so nothing more joins it.
				return p.parseSubtestsStage(left, start, leadingForRight)
			}
			right, err := p.parsePipeRight(left, tok, leadingForRight)
			if err != nil {
				return nil, err
			}
			left = right

		case token.AS:
			// `value as Type` (spec §5 *Type ascription*).
			if prev, chained := left.(*ast.Ascription); chained {
				return nil, ParseError{Line: tok.Line, Col: tok.Col,
					Message: "`as` can't follow another `as`: an expression has one ascribed type",
					Hints:   []string{fmt.Sprintf("keep the type the value needs: `... as %s`, or drop this one", prev.Type.TypeString())}}
			}
			p.advance() // consume AS
			if p.atEnd() || p.peek().Line != tok.Line && p.peek().Type == token.NEWLINE {
				return nil, errorAt(tok.Line, tok.Col, "expected a type after `as`: `value as Type`")
			}
			te, err := p.parseSingleTypeAnnotation()
			if err != nil {
				return nil, err
			}
			left = &ast.Ascription{Value: left, Type: te, Line: tok.Line, Col: tok.Col}
			p.recordSpan(left, start)

		case token.IS:
			if err := chainedWithIs(left, tok); err != nil {
				return nil, err
			}
			p.advance() // consume IS
			pattern, err := p.parseIsPattern(tok)
			if err != nil {
				return nil, err
			}
			left = &ast.Is{Value: left, Pattern: pattern, Line: tok.Line, Col: tok.Col}
			if err := p.isPatternEnds(); err != nil {
				return nil, err
			}

		case token.IN:
			if err := chainedWithIn(left, tok); err != nil {
				return nil, err
			}
			p.advance() // consume IN
			if p.atEnd() || !canStartRangeOperand(p.peek().Type) {
				return nil, errorAt(tok.Line, tok.Col, "expected a collection after `in`: `x in xs`")
			}
			// The collection holds what binds more tightly than the ordering
			// operators, so `x in a < b` is inEnds' error at `<`, not
			// `x in (a < b)`.
			right, err := p.parseExprWithPipeStop(infixPrecedence(token.LT)+1, stopAtPipe)
			if err != nil {
				return nil, err
			}
			for _, tr := range leadingForRight {
				if hasTrivia, ok := right.(ast.HasTrivia); ok {
					hasTrivia.AddLeading(tr)
				}
			}
			left = &ast.Binary{Left: left, Op: "in", Right: right, Line: tok.Line, Col: tok.Col}
			if err := p.inEnds(); err != nil {
				return nil, err
			}

		default:
			if tok.Type == token.OR && trailingIs(left) != nil && p.orStartsPattern() {
				return nil, ParseError{Line: tok.Line, Col: tok.Col,
					Message: "this `or` joins two Bool values, and a pattern cannot be its right operand: `is` takes one pattern",
					Hints:   []string{"to test several patterns, put them in parentheses: `kind is (.Circle or .Square)`"}}
			}
			op := tok.Lexeme
			p.advance()
			if shr {
				p.advance()
				p.advance()
				op = ">>>"
			}
			// Left-associative: use prec+1 for the right operand.
			right, err := p.parseExprWithPipeStop(prec+1, stopAtPipe)
			if err != nil {
				return nil, err
			}
			for _, tr := range leadingForRight {
				if hasTrivia, ok := right.(ast.HasTrivia); ok {
					hasTrivia.AddLeading(tr)
				}
			}
			left = &ast.Binary{
				Left:  left,
				Op:    op,
				Right: right,
				Line:  tok.Line,
				Col:   tok.Col,
			}
		}
	}

	p.recordSpan(left, start)
	return left, nil
}

// isComparison reports whether n is a comparison written without
// parentheses: `a == b`, `a < b`. `is` does not chain with one.
func isComparison(n ast.Node) bool {
	b, ok := n.(*ast.Binary)
	if !ok {
		return false
	}
	switch b.Op {
	case "==", "!=", "<", ">", "<=", ">=":
		return true
	}
	return false
}

// chainedWithIs is the error for an `is` whose left operand is a comparison
// written without parentheses: `a == b is P` does not chain, as `x is P ==
// b` does not (isPatternEnds), since a reader cannot tell which side the
// test takes.
func chainedWithIs(left ast.Node, isTok token.Token) error {
	if !isComparison(left) {
		return nil
	}
	return ParseError{Line: isTok.Line, Col: isTok.Col,
		Message: "`is` does not chain with a comparison",
		Hints:   []string{"put one side in parentheses: `(a == b) is True`, or `a == (b is P)`"}}
}

// isMembership reports whether n is an `in` test written without
// parentheses: `x in xs`.
func isMembership(n ast.Node) bool {
	b, ok := n.(*ast.Binary)
	return ok && b.Op == "in"
}

// chainedWithIn is the error for an `in` whose left operand is a comparison
// written without parentheses: `a == b in flags` does not chain, as `x in xs
// == b` does not (inEnds).
func chainedWithIn(left ast.Node, inTok token.Token) error {
	if !isComparison(left) {
		return nil
	}
	return ParseError{Line: inTok.Line, Col: inTok.Col,
		Message: "`in` does not chain with a comparison",
		Hints:   []string{"put one side in parentheses: `(a == b) in flags`, or `a == (b in xs)`"}}
}

// inEnds checks the token after an `in` test's collection. `in` binds like
// `==` and does not associate: `x in xs == b`, `x in xs < y`, `x in xs is P`
// and `x in xs in ys` are errors that ask for parentheses.
func (p *Parser) inEnds() error {
	if p.atEnd() {
		return nil
	}
	tok := p.peek()
	switch tok.Type {
	case token.EQEQ, token.BANGEQ, token.LT, token.GT, token.LTEQ, token.GTEQ, token.IS, token.IN:
		if tok.Type == token.GT && p.shiftRightAt(p.pos) {
			return nil
		}
		if tok.Type == token.IN {
			return ParseError{Line: tok.Line, Col: tok.Col,
				Message: "`in` does not chain with another `in`",
				Hints:   []string{"join two tests with `and`: `x in xs and x in ys`"}}
		}
		return ParseError{Line: tok.Line, Col: tok.Col,
			Message: fmt.Sprintf("`in` does not chain with `%s`", tok.Lexeme),
			Hints:   []string{fmt.Sprintf("put the test in parentheses: `(x in xs) %s ...`", tok.Lexeme)}}
	}
	return nil
}

// parseIsPattern parses the pattern after `is`, the cursor just past it: one
// pattern as a `case` arm writes it, with an `as` after it, and an `or` only
// in parentheses (`kind is (.Circle or .Square)`), since a bare `or` after
// the pattern is the Boolean `or`. A name the pattern binds is the checker's
// error: `is` binds nothing.
func (p *Parser) parseIsPattern(isTok token.Token) (ast.Node, error) {
	if !p.atEnd() && p.peek().Type == token.NOT {
		not := p.peek()
		return nil, ParseError{Line: not.Line, Col: not.Col,
			Message: "`is not` is not an operator",
			Hints:   []string{"to test that a value does not match, write `not x is P`"}}
	}
	if p.atEnd() || !p.canStartPattern() {
		return nil, errorAt(isTok.Line, isTok.Col, "expected a pattern after `is`, as a `case` arm writes one: `x is Some(_)`")
	}
	if err := p.enterNested(); err != nil {
		return nil, err
	}
	defer p.leaveNested()
	start := p.pos
	pattern, err := p.parseSinglePatternInner()
	if err != nil {
		return nil, err
	}
	p.recordSpan(pattern, start)
	if pattern, err = p.parsePatternAs(pattern, start); err != nil {
		return nil, err
	}
	p.recordSpan(pattern, start)
	return pattern, nil
}

// isPatternEnds checks the token after an `is` test's pattern. The pattern
// is not an expression, so no operator that binds more tightly than `is`
// may follow it, and `is` does not chain with a comparison: `x is P == b`
// and `x is P |> f()` are errors that ask for parentheses.
func (p *Parser) isPatternEnds() error {
	if p.atEnd() {
		return nil
	}
	tok := p.peek()
	switch tok.Type {
	case token.EQEQ, token.BANGEQ, token.LT, token.GT, token.LTEQ, token.GTEQ, token.IS, token.IN:
		if tok.Type == token.GT && p.shiftRightAt(p.pos) {
			break
		}
		if tok.Type == token.IS {
			return ParseError{Line: tok.Line, Col: tok.Col,
				Message: "`is` does not chain with another `is`",
				Hints:   []string{"join two tests with `and`: `x is P and y is Q`"}}
		}
		if tok.Type == token.IN {
			return ParseError{Line: tok.Line, Col: tok.Col,
				Message: "`is` does not chain with `in`",
				Hints:   []string{"put the test in parentheses: `(x is P) in flags`"}}
		}
		return ParseError{Line: tok.Line, Col: tok.Col,
			Message: fmt.Sprintf("`is` does not chain with `%s`", tok.Lexeme),
			Hints:   []string{"put the test in parentheses: `(x is P) == b`"}}
	}
	if p.infixPrecedenceAt(p.pos) > infixPrecedence(token.IS) {
		op := tok.Lexeme
		if p.shiftRightAt(p.pos) {
			op = ">>>"
		}
		return ParseError{Line: tok.Line, Col: tok.Col,
			Message: fmt.Sprintf("an `is` test's pattern ends before `%s`", op),
			Hints:   []string{fmt.Sprintf("to use the test's value, put the test in parentheses: `(x is P) %s ...`", op)}}
	}
	return nil
}

// trailingIs is the `is` test that ends n, written last in a run of `and`,
// `or` and `not` (`a and x is P`), or nil.
func trailingIs(n ast.Node) *ast.Is {
	for {
		switch v := n.(type) {
		case *ast.Is:
			return v
		case *ast.Binary:
			if v.Op != "and" && v.Op != "or" {
				return nil
			}
			n = v.Right
		case *ast.Unary:
			if v.Op != "not" {
				return nil
			}
			n = v.Right
		default:
			return nil
		}
	}
}

// orStartsPattern reports whether the `or` at the cursor is followed by what
// can only be a pattern: `_`, a dot-leading variant `.Square`, or `#.` and
// `%.` variant patterns. After an `is` test that `or` is the author writing
// `x is .A or .B` for `x is (.A or .B)`. Any other operand is read as the
// Boolean `or`'s, and the checker hints at the parentheses when it is not
// a Bool.
func (p *Parser) orStartsPattern() bool {
	next := p.peekAt(1)
	switch next.Type {
	case token.UNDERSCORE:
		return true
	case token.DOT:
		return p.peekAt(2).Type == token.TYPE_IDENT
	}
	return false
}

// atOrOperatorSpelledBars reports whether tok, just after an operand, starts
// `||` written as an operator: two adjacent bars on the operand's line. The
// C-family `a || b` is `a or b` in Nomi, and the plain error at the bar
// would never mention `or`.
func (p *Parser) atOrOperatorSpelledBars(tok token.Token) bool {
	if tok.Type != token.BAR || p.pos == 0 || p.prevLine() != tok.Line {
		return false
	}
	next := p.peekAt(1)
	return next.Type == token.BAR && next.Line == tok.Line && next.Col == tok.Col+1
}

// atConcatSpelledPluses reports whether tok, just after an operand, starts
// `++` written as an infix operator: two adjacent pluses on the operand's
// line with an operand after them on that line. A `++` that ends its line is
// `x++`, which the statement's own error names (confusion.go).
func (p *Parser) atConcatSpelledPluses(tok token.Token) bool {
	if tok.Type != token.PLUS || p.pos == 0 || p.prevLine() != tok.Line {
		return false
	}
	next, after := p.peekAt(1), p.peekAt(2)
	return next.Type == token.PLUS && next.Line == tok.Line && next.Col == tok.Col+1 &&
		after.Line == tok.Line && after.Type != token.EOF && after.Type != token.NEWLINE
}

func (p *Parser) parsePipeRight(left ast.Node, pipeTok token.Token, leadingForRight []ast.Trivia) (ast.Node, error) {
	switch {
	case p.atPipeValueKeyword():
		return p.parsePipeValueKeywordStage(left, pipeTok, leadingForRight)
	case !p.atEnd() && p.peek().Type == token.IF:
		return p.parsePipeIfStage(left, pipeTok, leadingForRight)
	case !p.atEnd() && p.peek().Type == token.CASE:
		return p.parsePipeCaseStage(left, pipeTok, leadingForRight)
	case !p.atEnd() && (p.peek().Type == token.THEN || p.peek().Type == token.TAP):
		return p.parsePipeLambdaStage(left, pipeTok, leadingForRight)
	case !p.atEnd() && p.peek().Type == token.NOT:
		return p.parsePipeNotStage(left, pipeTok, leadingForRight)
	default:
		right, err := p.parseExpr(infixPrecedence(token.PIPE) + 1)
		if err != nil {
			return nil, err
		}
		right, tries := peelQuestions(right)
		for _, tr := range leadingForRight {
			if hasTrivia, ok := right.(ast.HasTrivia); ok {
				hasTrivia.AddLeading(tr)
			}
		}
		return questionStages(pipeNode(left, right, pipeTok.Line, pipeTok.Col), tries), nil
	}
}

// parsePipeNotStage parses `|> not stage`, the negation of the stage's
// result: `x |> not String.is_empty()` is `not String.is_empty(x)`. The
// stage is an ordinary stage, a call possibly unwrapped with `!`, or another
// `not` stage; the pipe's Right is the ast.Unary over it.
func (p *Parser) parsePipeNotStage(left ast.Node, pipeTok token.Token, leadingForRight []ast.Trivia) (ast.Node, error) {
	tok := p.peek()
	start := p.pos
	p.advance() // consume NOT
	var stage ast.Node
	if !p.atEnd() && p.peek().Type == token.NOT {
		inner, err := p.parsePipeNotStage(left, pipeTok, nil)
		if err != nil {
			return nil, err
		}
		stage = inner.(*ast.Binary).Right
	} else {
		right, err := p.parseExpr(infixPrecedence(token.PIPE) + 1)
		if err != nil {
			return nil, err
		}
		if _, tries := peelQuestions(right); len(tries) > 0 {
			q := tries[0]
			return nil, ParseError{Line: q.Line, Col: q.Col,
				Message: "a `not` stage cannot end in `?`: the `?` would propagate the call's failure, not the negation's",
				Hints:   []string{"propagate in a stage of its own and negate after it: `|> f()? |> then fn ok -> not ok`"}}
		}
		stage = right
	}
	not := &ast.Unary{Op: "not", Right: stage, Line: tok.Line, Col: tok.Col}
	p.recordSpan(not, start)
	for _, tr := range leadingForRight {
		not.AddLeading(tr)
	}
	return pipeNode(left, not, pipeTok.Line, pipeTok.Col), nil
}

// peelQuestions takes the `?`s off a pipe stage: `x |> f()?` is the stage
// `f()` and then a `?` stage, since the `?` propagates the stage's result,
// not a value `f()` would return without the piped argument. It answers
// the stage and its `?`s, innermost first.
func peelQuestions(stage ast.Node) (ast.Node, []*ast.TryOp) {
	var tries []*ast.TryOp
	for {
		try, isTry := stage.(*ast.TryOp)
		if !isTry || try.Expr == nil {
			break
		}
		tries = append([]*ast.TryOp{try}, tries...)
		stage = try.Expr
	}
	return stage, tries
}

// questionStages appends a `?` stage to pipe for each of tries.
func questionStages(pipe ast.Node, tries []*ast.TryOp) ast.Node {
	for _, try := range tries {
		q := &ast.TryOp{Line: try.Line, Col: try.Col}
		q.Span = ast.Span{StartLine: q.Line, StartCol: q.Col, EndLine: q.Line, EndCol: q.Col + 1}
		pipe = pipeNode(pipe, q, q.Line, q.Col)
	}
	return pipe
}

// parsePipeLambdaStage parses `|> then fn v -> body`, the stage that applies
// a lambda to the piped value, and `|> tap fn v -> body`, the stage that runs
// one on it and passes the value on. The lambda's body ends at the next `|>`
// of the pipeline, the one place a lambda body does not run to the end of
// its expression; braces (`then fn v -> { v |> f() }`) keep a pipe inside it.
func (p *Parser) parsePipeLambdaStage(left ast.Node, pipeTok token.Token, leadingForRight []ast.Trivia) (ast.Node, error) {
	start := p.pos
	tok := p.peek()
	p.advance() // consume THEN or TAP
	// `|> then? fn v -> ...` applies the lambda and propagates its result's
	// Err or None: the `then` stage, then a `?` stage.
	var question *token.Token
	if q := p.peek(); !p.atEnd() && q.Type == token.QUESTION && q.Line == tok.Line && q.Col == tok.Col+len(tok.Lexeme) {
		if tok.Type == token.TAP {
			return nil, ParseError{Line: q.Line, Col: q.Col, Message: "`tap` passes its input on unchanged, so there is no result for a `?` to propagate",
				Hints: []string{"handle the failure inside the lambda, or use `then?` to replace the value"}}
		}
		question = &q
		p.advance()
	}
	var stage interface {
		ast.Node
		AddLeading(ast.Trivia)
	}
	if !p.atEnd() && p.peek().Type == token.CAPTURE {
		// `then &divide(100, &1)`: a capture ends with its body, so the
		// stages after it stay in the pipeline.
		capStart := p.pos
		fn, err := p.parseExpr(tryOperandPrecedence)
		if err != nil {
			return nil, err
		}
		p.recordSpan(fn, capStart)
		capture, ok := fn.(*ast.Capture)
		if !ok {
			return nil, errorAt(tok.Line, tok.Col, "%s", pipeStageOperandMessage(tok))
		}
		if tok.Type == token.TAP {
			stage = &ast.Tap{Capture: capture, Line: tok.Line, Col: tok.Col}
		} else {
			stage = &ast.Then{Capture: capture, Line: tok.Line, Col: tok.Col}
		}
	} else if !p.atEnd() && (p.peek().Type == token.IDENT || p.peek().Type == token.TYPE_IDENT || p.peek().Type == token.LPAREN) {
		// `tap io.print`: a function by name. `then f` would be `|> f()`.
		// The name may stand in parentheses, `tap (concurrent)`, which
		// `nomi fmt` writes for a name that ending its line would make a
		// keyword; the stage holds the name inside them.
		nameStart := p.pos
		fn, err := p.parseExpr(tryOperandPrecedence)
		if err != nil {
			return nil, err
		}
		p.recordSpan(fn, nameStart)
		name, ok := pipeStageFuncName(fn)
		fn = ungroupPipeStageName(fn)
		if tok.Type == token.THEN {
			msg := ParseError{Line: tok.Line, Col: tok.Col, Message: pipeStageOperandMessage(tok)}
			if ok {
				msg.Hints = []string{fmt.Sprintf("write `|> %s()` for a function by name", name)}
			}
			return nil, msg
		}
		if !ok {
			e := ParseError{Line: tok.Line, Col: tok.Col, Message: pipeStageOperandMessage(tok)}
			if call, isCall := fn.(*ast.Call); isCall {
				if callee, named := pipeStageFuncName(call.Func); named {
					e.Hints = []string{fmt.Sprintf("write `tap %s` to call it with the piped value, or a capture such as `tap &%s(&1, ...)` to pass more arguments", callee, callee)}
				}
			}
			return nil, e
		}
		stage = &ast.Tap{Name: fn, Line: tok.Line, Col: tok.Col}
	} else {
		if p.atEnd() || p.peek().Type != token.FN {
			return nil, errorAt(tok.Line, tok.Col, "%s", pipeStageOperandMessage(tok))
		}
		lamStart := p.pos
		lam, err := p.parseLambdaStop(true)
		if err != nil {
			return nil, err
		}
		p.recordSpan(lam, lamStart)
		if tok.Type == token.TAP {
			stage = &ast.Tap{Lambda: lam.(*ast.Lambda), Line: tok.Line, Col: tok.Col}
		} else {
			stage = &ast.Then{Lambda: lam.(*ast.Lambda), Line: tok.Line, Col: tok.Col}
		}
	}
	p.recordSpan(stage, start)
	for _, tr := range leadingForRight {
		stage.AddLeading(tr)
	}
	result := pipeNode(left, stage, pipeTok.Line, pipeTok.Col)
	if question != nil {
		q := &ast.TryOp{Line: question.Line, Col: question.Col}
		q.Span = ast.Span{StartLine: q.Line, StartCol: q.Col, EndLine: q.Line, EndCol: q.Col + 1}
		result = pipeNode(result, q, q.Line, q.Col)
	}
	return result, nil
}

// pipeStageOperandMessage is the error for a `then` or `tap` stage whose
// operand is no function the stage takes.
func pipeStageOperandMessage(tok token.Token) string {
	if tok.Type == token.TAP {
		return "`tap` takes a function: write `tap f`, `tap fn v -> ...` or `tap &f(&1)`"
	}
	return "`then` takes a lambda or a capture: write `then fn v -> ...` or `then &f(&1)`"
}

// pipeStageFuncName spells n when it is a function's name, as a `tap` stage
// takes one: `log_it`, `io.print`, `Log.info`, perhaps in parentheses,
// `(concurrent)`. ok is false for any other expression.
func pipeStageFuncName(n ast.Node) (string, bool) {
	switch x := n.(type) {
	case *ast.GroupedExpr:
		if x.Expr != nil {
			return pipeStageFuncName(x.Expr)
		}
	case *ast.Ident:
		return x.Name, true
	case *ast.TypeIdent:
		return x.Name, true
	case *ast.FieldAccess:
		if x.Field == nil {
			return "", false
		}
		if owner, ok := pipeStageFuncName(x.Object); ok {
			return owner + "." + x.Field.Name, true
		}
	}
	return "", false
}

func (p *Parser) parsePipeValueKeywordStage(left ast.Node, pipeTok token.Token, leadingForRight []ast.Trivia) (ast.Node, error) {
	var keywords []ast.Node
	for p.atPipeValueKeyword() {
		kw := p.parseBarePipeValueKeyword()
		keywords = append(keywords, kw)
		if !p.atEnd() && (p.peek().Type == token.THEN || p.peek().Type == token.TAP) && p.peek().Line == kw.LineNum() {
			stage := p.peek().Lexeme
			return nil, errorAt(p.peek().Line, p.peek().Col, "%s does not prefix a `%s` stage: write `|> %s fn v -> ...` and `|> %s` as two stages",
				pipeKeywordName(kw), stage, stage, strings.Trim(pipeKeywordName(kw), "`"))
		}
		if p.atEnd() || p.peek().Line != kw.LineNum() || !canStartRangeOperand(p.peek().Type) {
			if len(keywords) == 1 {
				for _, tr := range leadingForRight {
					if hasTrivia, ok := kw.(ast.HasTrivia); ok {
						hasTrivia.AddLeading(tr)
					}
				}
				return pipeNode(left, kw, pipeTok.Line, pipeTok.Col), nil
			}
			return nil, p.errorOnLine(kw.LineNum(), "keyword-prefixed pipe stage requires an expression after %s", pipeKeywordName(kw))
		}
	}

	stage, err := p.parseExpr(infixPrecedence(token.PIPE) + 1)
	if err != nil {
		return nil, err
	}
	stage, tries := peelQuestions(stage)
	for _, tr := range leadingForRight {
		if hasTrivia, ok := stage.(ast.HasTrivia); ok {
			hasTrivia.AddLeading(tr)
		}
	}

	result := questionStages(pipeNode(left, stage, pipeTok.Line, pipeTok.Col), tries)
	for i := len(keywords) - 1; i >= 0; i-- {
		result = pipeNode(result, keywords[i], keywords[i].LineNum(), 0)
	}
	return result, nil
}

func (p *Parser) parsePipeIfStage(left ast.Node, pipeTok token.Token, leadingForRight []ast.Trivia) (ast.Node, error) {
	stageStart := p.pos
	tok := p.peek()
	p.advance() // consume IF

	var condition ast.Node
	if p.atEnd() || p.peek().Type != token.THEN {
		var err error
		condition, err = p.parseExpr(1)
		if err != nil {
			return nil, err
		}
	}
	ifNode, err := p.parseIfBranches(tok, nil, nil, false)
	if err != nil {
		return nil, err
	}
	ifNode.StagePrefix = condition != nil
	p.recordSpan(ifNode, stageStart)
	for _, tr := range leadingForRight {
		ifNode.AddLeading(tr)
	}

	if condition == nil {
		return pipeNode(left, ifNode, pipeTok.Line, pipeTok.Col), nil
	}
	return pipeNode(pipeNode(left, condition, pipeTok.Line, pipeTok.Col), ifNode, tok.Line, tok.Col), nil
}

func (p *Parser) parsePipeCaseStage(left ast.Node, pipeTok token.Token, leadingForRight []ast.Trivia) (ast.Node, error) {
	stageStart := p.pos
	tok := p.peek()
	p.advance() // consume CASE

	var value ast.Node
	if !p.atLineEnd() && !p.atEndWord() {
		var err error
		value, err = p.parseExpr(1)
		if err != nil {
			return nil, err
		}
	}
	branches, endTrivia, err := p.parseCaseBody(tok, true, "case")
	if err != nil {
		return nil, err
	}

	caseNode := &ast.Case{Value: nil, Branches: branches, StagePrefix: value != nil, Line: tok.Line, Col: tok.Col}
	p.recordSpan(caseNode, stageStart)
	for _, tr := range leadingForRight {
		caseNode.AddLeading(tr)
	}
	for _, tr := range endTrivia {
		caseNode.AddTrailing(tr)
	}

	if value == nil {
		return pipeNode(left, caseNode, pipeTok.Line, pipeTok.Col), nil
	}
	return pipeNode(pipeNode(left, value, pipeTok.Line, pipeTok.Col), caseNode, tok.Line, tok.Col), nil
}

func (p *Parser) atPipeValueKeyword() bool {
	if p.atEnd() {
		return false
	}
	tok := p.peek()
	switch tok.Type {
	case token.ASSERT, token.REFUTE, token.DBG:
		return true
	default:
		return false
	}
}

func (p *Parser) parseBarePipeValueKeyword() ast.Node {
	start := p.pos
	node := p.parseBarePipeValueKeywordInner()
	p.recordSpan(node, start)
	return node
}

func (p *Parser) parseBarePipeValueKeywordInner() ast.Node {
	tok := p.peek()
	p.advance()
	switch tok.Type {
	case token.ASSERT:
		return &ast.Assertion{Line: tok.Line, Col: tok.Col}
	case token.REFUTE:
		return &ast.Assertion{Refute: true, Line: tok.Line, Col: tok.Col}
	case token.DBG:
		return &ast.Dbg{Line: tok.Line, Col: tok.Col}
	}
	return &ast.Ident{Name: tok.Lexeme, Line: tok.Line, Col: tok.Col}
}

// todoReasonFollows reports whether the `todo` at the cursor has a reason:
// a string literal starting on its line, which parseTodo reads (and
// rejects when it interpolates or carries a tag).
func (p *Parser) todoReasonFollows() bool {
	if p.pos+1 >= len(p.tokens) {
		return false
	}
	next := p.tokens[p.pos+1]
	if next.Line != p.tokens[p.pos].Line {
		return false
	}
	switch next.Type {
	case token.STRING_LITERAL, token.TRIPLE_STRING_LITERAL,
		token.RAW_STRING_LITERAL, token.RAW_TRIPLE_STRING_LITERAL,
		token.STRING_START, token.TRIPLE_STRING_START,
		token.TAGGED_STRING_START, token.TAGGED_TRIPLE_STRING_START,
		token.TAGGED_STRING_LITERAL, token.TAGGED_TRIPLE_STRING_LITERAL,
		token.RAW_TAGGED_STRING_LITERAL, token.RAW_TAGGED_TRIPLE_STRING_LITERAL:
		return true
	}
	return false
}

// parseTodo parses `todo "reason"`; a bare `todo` is an identifier
// (todoReasonFollows). The reason starts on the `todo`'s line. It is a
// string literal in any of the four uninterpolated forms (`"..."`, `"""..."""` and the two raw forms):
// the reason is fixed text that `nomi build` and the editor list without
// running anything, so an interpolated or tagged string is rejected here.
func (p *Parser) parseTodo() (ast.Node, error) {
	tok := p.peek()
	p.advance()
	n := &ast.Todo{Line: tok.Line, Col: tok.Col}
	if p.atEnd() || p.peek().Line != tok.Line {
		return n, nil
	}
	switch next := p.peek(); next.Type {
	case token.STRING_LITERAL, token.TRIPLE_STRING_LITERAL,
		token.RAW_STRING_LITERAL, token.RAW_TRIPLE_STRING_LITERAL:
		reasonStart := p.pos
		reason, err := p.parsePrefix()
		if err != nil {
			return nil, err
		}
		p.recordSpan(reason, reasonStart)
		n.Reason = reason.(*ast.StringLit)
	case token.STRING_START, token.TRIPLE_STRING_START,
		token.TAGGED_STRING_START, token.TAGGED_TRIPLE_STRING_START,
		token.TAGGED_STRING_LITERAL, token.TAGGED_TRIPLE_STRING_LITERAL,
		token.RAW_TAGGED_STRING_LITERAL, token.RAW_TAGGED_TRIPLE_STRING_LITERAL:
		return nil, errorAt(next.Line, next.Col,
			"a `todo` reason is a plain string literal: it cannot interpolate or carry a tag")
	}
	return n, nil
}

// parseUnreachable parses `unreachable "reason"`. The reason is required,
// starts on the keyword's line, and is a string literal in one of the forms
// a `todo` reason takes: it states the invariant the program claims, as
// fixed text a reader checks without running anything.
func (p *Parser) parseUnreachable() (ast.Node, error) {
	tok := p.peek()
	p.advance()
	n := &ast.Unreachable{Line: tok.Line, Col: tok.Col}
	if p.atEnd() || p.peek().Line != tok.Line {
		return nil, unreachableWithoutReason(tok)
	}
	switch next := p.peek(); next.Type {
	case token.STRING_LITERAL, token.TRIPLE_STRING_LITERAL,
		token.RAW_STRING_LITERAL, token.RAW_TRIPLE_STRING_LITERAL:
		reasonStart := p.pos
		reason, err := p.parsePrefix()
		if err != nil {
			return nil, err
		}
		p.recordSpan(reason, reasonStart)
		n.Reason = reason.(*ast.StringLit)
	case token.STRING_START, token.TRIPLE_STRING_START,
		token.TAGGED_STRING_START, token.TAGGED_TRIPLE_STRING_START,
		token.TAGGED_STRING_LITERAL, token.TAGGED_TRIPLE_STRING_LITERAL,
		token.RAW_TAGGED_STRING_LITERAL, token.RAW_TAGGED_TRIPLE_STRING_LITERAL:
		return nil, errorAt(next.Line, next.Col,
			"an `unreachable` reason is a plain string literal: it cannot interpolate or carry a tag")
	default:
		return nil, unreachableWithoutReason(tok)
	}
	return n, nil
}

// unreachableWithoutReason is the error for an `unreachable` with no string
// literal after it on its line.
func unreachableWithoutReason(tok token.Token) error {
	return ParseError{Line: tok.Line, Col: tok.Col, Message: "`unreachable` needs a reason",
		Hints: []string{"write the invariant it claims, as in `unreachable \"every student is listed\"`"}}
}

func pipeNode(left, right ast.Node, line, col int) *ast.Binary {
	b := &ast.Binary{Left: left, Op: "|>", Right: right, Line: line, Col: col}
	if l, ok := left.(ast.HasSpan); ok {
		if r, ok := right.(ast.HasSpan); ok {
			ls, rs := l.GetSpan(), r.GetSpan()
			if !ls.IsZero() && !rs.IsZero() {
				b.Span = ast.Span{StartLine: ls.StartLine, StartCol: ls.StartCol, EndLine: rs.EndLine, EndCol: rs.EndCol}
			}
		}
	}
	return b
}

func pipeKeywordName(n ast.Node) string {
	switch v := n.(type) {
	case *ast.Dbg:
		return "`dbg`"
	case *ast.Assertion:
		if v.Refute {
			return "`refute`"
		}
		return "`assert`"
	default:
		return "keyword"
	}
}

// consumeStandaloneInfixComment recognizes a comment line between the current
// expression and an infix continuation:
//
//	x
//	// note about the next step
//	|> f()
//
// Same-line comments (`x // note`) stay trailing trivia on the left operand;
// standalone comments are leading trivia for the right operand so the formatter
// can keep them on their own line before the operator.
//
// The continuation must be `|>`, the one infix operator a line may start
// with: the lexer ends a statement at a line break before anything else, so
// without the comment `x` then `(y)` on the next line are two statements,
// and the comment must not make them the call `x(y)`.
func (p *Parser) consumeStandaloneInfixComment(minPrec int) ([]ast.Trivia, bool) {
	if p.atEnd() {
		return nil, false
	}
	tt := p.peek().Type
	if tt != token.NEWLINE && tt != token.SEMICOLON {
		return nil, false
	}
	j := p.pos
	for j < len(p.tokens) {
		tt := p.tokens[j].Type
		if tt != token.NEWLINE && tt != token.SEMICOLON {
			break
		}
		j++
	}
	if j >= len(p.tokens) || p.tokens[j].Type != token.COMMENT {
		return nil, false
	}
	k := j + 1
	for k < len(p.tokens) {
		tt := p.tokens[k].Type
		if tt != token.NEWLINE && tt != token.SEMICOLON {
			break
		}
		k++
	}
	if k >= len(p.tokens) || p.tokens[k].Type != token.PIPE || infixPrecedence(p.tokens[k].Type) < minPrec {
		return nil, false
	}
	tk := p.tokens[j]
	p.pos = k
	return []ast.Trivia{{
		Kind: ast.TriviaComment,
		Text: tk.Lexeme,
		Line: tk.Line,
		Col:  tk.Col,
	}}, true
}

// parseArgList parses a comma-separated list of expressions until RPAREN.
// Accepts an optional trailing comma. end is the comments in a list with
// no argument.
func (p *Parser) parseArgList() (args []ast.Node, end []ast.Trivia, err error) {
	var lc listComments
	lc.open(p)
	if !p.atEnd() && p.peek().Type == token.RPAREN {
		p.advance()
		return nil, lc.end(), nil
	}
	seenNamed := false
	for {
		// Check for named argument: IDENT COLON expr
		if p.peek().Type == token.IDENT && p.pos+1 < len(p.tokens) && p.tokens[p.pos+1].Type == token.COLON {
			name := p.peek().Lexeme
			line := p.peek().Line
			col := p.peek().Col
			p.advance() // consume IDENT
			p.advance() // consume COLON
			// `name:` alone, before a `,` or the `)`, is `name: name`.
			var val ast.Node = &ast.Ident{Name: name, Line: line, Col: col}
			if !p.punColonEnds(token.RPAREN) {
				if val, err = p.parseExpr(1); err != nil {
					return nil, nil, err
				}
			}
			named := &ast.NamedArg{Name: name, Value: val, Line: line, Col: col}
			lc.item(nodeComments(named))
			args = append(args, named)
			seenNamed = true
		} else {
			argLine := p.peek().Line
			arg, err := p.parseExpr(1)
			if err != nil {
				return nil, nil, err
			}
			if seenNamed {
				// A single *final* positional is allowed after named args:
				// slot routing fills the first unclaimed slot, so with one
				// argument left there is nothing to be ambiguous about, and
				// `each(items, opts: …, fn x -> …)`-style calls are too common
				// to require naming the callback. More than one, or one that
				// is not last, is the usual "positional after named" error.
				//
				// The test is the slot, not the syntax: `each(items, opts: …,
				// handler)` and `each(items, opts: …, fn x -> handler(x))` pass
				// the same kind of value to the same parameter, so accepting
				// one and rejecting the other would be a rule about how the
				// argument was written.
				next, after := p.peekPastComments(0), p.peekPastComments(1)
				nextIsClose := next == token.RPAREN
				nextIsTrailingComma := next == token.COMMA && after == token.RPAREN
				if !nextIsClose && !nextIsTrailingComma {
					return nil, nil, p.errorOnLine(argLine, "positional argument after named argument")
				}
			}
			lc.item(nodeComments(arg))
			args = append(args, arg)
		}
		p.listAfter(&lc)
		if p.atEnd() {
			return nil, nil, fmt.Errorf("expected ')' after arguments")
		}
		if p.peek().Type == token.RPAREN {
			lc.close()
			p.advance()
			return args, nil, nil
		}
		if p.peek().Type != token.COMMA {
			return nil, nil, errorAt(p.peek().Line, p.peek().Col, "expected ',' or ')' in argument list")
		}
		p.advance() // consume COMMA
		p.listAfter(&lc)
		// Allow trailing comma: COMMA followed by RPAREN closes the list.
		if !p.atEnd() && p.peek().Type == token.RPAREN {
			lc.close()
			p.advance()
			return args, nil, nil
		}
	}
}

// parsePrefixWithPipeStop is parsePrefix inside the body of a `then` stage
// when stopAtPipe is set: the prefixes whose operand runs to the end of the
// expression, a lambda and `dbg expr`, end it at the next `|>` instead.
func (p *Parser) parsePrefixWithPipeStop(stopAtPipe bool) (ast.Node, error) {
	if !stopAtPipe || p.atEnd() {
		return p.parsePrefix()
	}
	tok := p.peek()
	switch tok.Type {
	case token.FN:
		return p.parseLambdaStop(true)
	case token.DBG:
		next := p.peekAt(1)
		if next.Line != tok.Line || !canStartRangeOperand(next.Type) {
			return p.parsePrefix()
		}
		p.advance()
		expr, err := p.parseExprWithPipeStop(1, true)
		if err != nil {
			return nil, err
		}
		return &ast.Dbg{Expr: expr, Line: tok.Line, Col: tok.Col}, nil
	}
	return p.parsePrefix()
}

// parsePrefix handles literals, unary operators, and grouping.
func (p *Parser) parsePrefix() (ast.Node, error) {
	tok := p.peek()
	if err := p.confusedOperand(); err != nil {
		return nil, err
	}
	if lit, ok, err := p.tryNamedStructLit(); ok {
		return lit, err
	}

	switch tok.Type {
	case token.INT:
		p.advance()
		return intLiteral(tok)

	case token.FLOAT:
		p.advance()
		val, err := strconv.ParseFloat(tok.Lexeme, 64)
		if err != nil {
			return nil, errorAt(tok.Line, tok.Col, "invalid float %q", tok.Lexeme)
		}
		return &ast.FloatLit{Value: val, Lexeme: tok.Lexeme, Line: tok.Line, Col: tok.Col}, nil

	case token.DECIMAL:
		p.advance()
		// Keep the lexeme verbatim (incl. the trailing `d`);
		// rt.ParseDecimalLexeme strips the suffix and parses it so scale is
		// preserved (a Float would lose precision).
		return decimalLit(tok, "", tok.Line, tok.Col)

	case token.CODEPOINT_LITERAL:
		p.advance()
		return codepointLit(tok), nil

	case token.STRING_LITERAL:
		p.advance()
		return &ast.StringLit{Value: tok.Lexeme, Line: tok.Line, Col: tok.Col, Dollars: dollarRefs(tok), Source: tok.Source}, nil

	case token.TRIPLE_STRING_LITERAL:
		p.advance()
		return &ast.StringLit{Value: tok.Lexeme, Triple: true, Line: tok.Line, Col: tok.Col, EndLine: tok.EndLine, EndCol: tok.EndCol, Dollars: dollarRefs(tok)}, nil

	case token.RAW_STRING_LITERAL:
		p.advance()
		return &ast.StringLit{Value: tok.Lexeme, Raw: true, Line: tok.Line, Col: tok.Col}, nil

	case token.RAW_TRIPLE_STRING_LITERAL:
		p.advance()
		return &ast.StringLit{Value: tok.Lexeme, Triple: true, Raw: true, Line: tok.Line, Col: tok.Col, EndLine: tok.EndLine, EndCol: tok.EndCol}, nil

	case token.TAGGED_STRING_LITERAL:
		p.advance()
		return &ast.TaggedString{
			Tag:   tok.Tag,
			Parts: []ast.StringPart{ast.StringText{Value: tok.Lexeme}},
			Line:  tok.Line, Col: tok.Col,
		}, nil

	case token.TAGGED_TRIPLE_STRING_LITERAL:
		p.advance()
		return &ast.TaggedString{
			Tag:    tok.Tag,
			Triple: true,
			Parts:  []ast.StringPart{ast.StringText{Value: tok.Lexeme}},
			Line:   tok.Line, Col: tok.Col,
			BodyCol: tok.Indent + 1,
		}, nil

	case token.RAW_TAGGED_STRING_LITERAL:
		p.advance()
		return &ast.TaggedString{
			Tag:   tok.Tag,
			Raw:   true,
			Parts: []ast.StringPart{ast.StringText{Value: tok.Lexeme}},
			Line:  tok.Line, Col: tok.Col,
		}, nil

	case token.RAW_TAGGED_TRIPLE_STRING_LITERAL:
		p.advance()
		return &ast.TaggedString{
			Tag:    tok.Tag,
			Raw:    true,
			Triple: true,
			Parts:  []ast.StringPart{ast.StringText{Value: tok.Lexeme}},
			Line:   tok.Line, Col: tok.Col,
			BodyCol: tok.Indent + 1,
		}, nil

	case token.STRING_START, token.TRIPLE_STRING_START:
		return p.parseStringInterp()

	case token.TAGGED_STRING_START, token.TAGGED_TRIPLE_STRING_START:
		return p.parseTaggedStringInterp()

	case token.BANG:
		return nil, errorAt(tok.Line, tok.Col, "Nomi spells logical not `not`: write `not x`, not `!x`")

	case token.NOT:
		// parseExpr reads a `not` where it may stand; here it is the operand
		// of an operator that binds tighter than it.
		return nil, ParseError{Line: tok.Line, Col: tok.Col,
			Message: "`not` binds looser than comparisons and arithmetic, so it cannot be their operand",
			Hints:   []string{"put the negation in parentheses: `a == (not b)`, `&(not f(&1))`"}}

	case token.ASSERT, token.REFUTE:
		return p.parseAssertion()

	case token.DBG:
		p.advance()
		if p.atEnd() || p.peek().Line != tok.Line || !canStartRangeOperand(p.peek().Type) {
			return &ast.Dbg{Line: tok.Line, Col: tok.Col}, nil
		}
		expr, err := p.parseExpr(1)
		if err != nil {
			return nil, err
		}
		return &ast.Dbg{Expr: expr, Line: tok.Line, Col: tok.Col}, nil

	case token.UNREACHABLE:
		return p.parseUnreachable()

	case token.DOTDOT, token.DOTDOTEQ:
		// A `..` followed by no operand is one: the value already at the
		// field or key of an update it is written in (`visits: .. + 1`,
		// `street: rename(..)`). A range needs both bounds, and a call
		// takes no spread, so nothing else is written so.
		if tok.Type == token.DOTDOT && p.currentValueOperandAhead() {
			p.advance()
			return &ast.CurrentValue{Operand: true, Line: tok.Line, Col: tok.Col}, nil
		}
		// Open-ended range forms (`..5`, `..=5`, `5..`) have been
		// removed. Bare `..` in element position of a list literal is now
		// the spread token, handled by parseListLit before parsePrefix is
		// reached. Anywhere else, `..` without a left operand is an error.
		return nil, errorAt(tok.Line, tok.Col, "open-ended ranges have been removed; "+
			"use `0..N` / `0..=N` for closed lower bound, "+
			"`Range.from(N)` for unbounded ascending from N, "+
			"`Range.naturals()` for unbounded from 0")

	case token.MINUS:
		p.advance()
		right, err := p.parseExpr(prefixPrecedence)
		if err != nil {
			return nil, err
		}
		return &ast.Unary{Op: "-", Right: right, Line: tok.Line, Col: tok.Col}, nil

	case token.BIT_NOT:
		p.advance()
		right, err := p.parseExpr(prefixPrecedence)
		if err != nil {
			return nil, err
		}
		return &ast.Unary{Op: "~~~", Right: right, Line: tok.Line, Col: tok.Col}, nil

	case token.UNDERSCORE:
		// `_` is a discard name; read as a value it is the checker's
		// error, which says a placeholder is written `&1`.
		p.advance()
		return &ast.Ident{Name: "_", Line: tok.Line, Col: tok.Col}, nil

	case token.PLACEHOLDER:
		p.advance()
		n, _ := strconv.Atoi(tok.Lexeme[1:])
		return &ast.PlaceholderParam{N: n, Line: tok.Line, Col: tok.Col}, nil

	case token.CAPTURE:
		return p.parseCapture()

	case token.DOT:
		if p.atStructOpen(0) {
			return nil, dotBraceError(tok)
		}
		// Dot-leading variant shorthand: `.X`, `.X(args)`, `.X[...]`. Must
		// be followed by an uppercase variant identifier (TYPE_IDENT).
		// Resolution against an expected enum type happens in the
		// analyzer. A struct-payload variant's literal is `.X{...}` and a
		// map-payload one's `.X{...}`.
		if next := p.peekAt(1); next.Type == token.IDENT || isTupleIndexToken(next) {
			return p.parseFieldAccessor()
		}
		if p.peekAt(1).Type != token.TYPE_IDENT {
			return nil, errorAt(tok.Line, tok.Col, "expected a variant or field name after '.'")
		}
		p.advance() // consume DOT
		nameTok := p.peek()
		p.advance() // consume TYPE_IDENT
		// Literal-attach form: `.X[...]` (list). The TypeName field
		// carries a DotVariantType, signalling the analyzer to resolve
		// against the expected enum.
		if !p.atEnd() && p.peek().Type == token.LBRACKET {
			dvt := &ast.DotVariantType{Name: nameTok.Lexeme, Line: tok.Line, Col: tok.Col}
			return p.parseTypePrefixedListLit(dvt, tok.Line, tok.Col)
		}
		// Bare `.X` — wrapped in a DotVariant expression node. The
		// call-form `.X(args)` falls through to the postfix Call parser
		// since DotVariant lands here as a regular expression.
		return &ast.DotVariant{Name: nameTok.Lexeme, Line: tok.Line, Col: tok.Col}, nil

	case token.IDENT, token.PATH:
		// Contextual keyword: `concurrent` ending its line opens the
		// structured-concurrency scope from spec §16, closed by `end`. We can't reserve
		// `concurrent` as a hard keyword in the lexer because the stdlib
		// `import std::tasks.{Task, spawn, await}` line — and any
		// user `import std::tasks.{...}` — relies on `concurrent`
		// lexing as IDENT in module-path positions. So we keep the
		// lexer producing IDENT and check the lexeme + lookahead here,
		// mirroring how `open` is contextual inside
		// interface bodies (and `embeds` after a struct/enum head).
		if tok.Type == token.IDENT && tok.Lexeme == "concurrent" && p.pos+1 < len(p.tokens) &&
			(p.tokens[p.pos+1].Type == token.NEWLINE || p.tokens[p.pos+1].Type == token.COMMENT && p.tokens[p.pos+1].Line == tok.Line) {
			return p.parseConcurrentBlock()
		}
		// Contextual keyword: `todo` before a reason on its line is the
		// placeholder (spec §2 *Keywords*). A bare `todo` is an identifier
		// here: resolution, which knows the scopes, reads it as a binding
		// named `todo` where one is in scope and as the placeholder
		// otherwise (analysis.FileAnalysis.TodoPlaceholders).
		if tok.Type == token.IDENT && tok.Lexeme == "todo" && p.todoReasonFollows() {
			return p.parseTodo()
		}
		// A MODULE-QUALIFIED LIST-ATTACH HEAD. `shapes.Bag.Items[1, 2]`
		// names a list-payload variant or a list-distinct type through the
		// module that exports it, and the bracket body belongs to that name.
		// Every other shape's literal starts with its symbol (`shapes.Circle{r: 1}`),
		// which parseLiteralHead reads.
		//
		// `shapes.Shape.Square(4)` works at every depth because a call is a
		// POSTFIX form and the postfix parser already walks a FieldAccess
		// chain; `[` is a literal-attach form that only the primary parser
		// builds.
		//
		// Scanned before anything is consumed, and only a bracket closes the
		// chain off: a chain ending in anything else is ordinary member
		// access, which the postfix parser builds.
		if p.peekAt(1).Type == token.DOT && p.peekAt(2).Type == token.TYPE_IDENT {
			segs := 0
			for p.peekAt(1+2*segs).Type == token.DOT && p.peekAt(2+2*segs).Type == token.TYPE_IDENT {
				segs++
			}
			term := p.peekAt(1 + 2*segs).Type
			if term == token.LBRACKET {
				// Every segment but the last belongs to the owner: the
				// module alone for `shapes.Ids`, the module plus the enum
				// for `shapes.Bag.Items`. ResolveTypeExpr keys on the joined
				// dotted name either way.
				owner := []string{tok.Lexeme}
				p.advance() // consume the module IDENT
				var lastTok token.Token
				for i := range segs {
					p.advance() // consume DOT
					lastTok = p.peek()
					p.advance() // consume the segment
					if i < segs-1 {
						owner = append(owner, lastTok.Lexeme)
					}
				}
				qualType := &ast.QualifiedType{
					Module:     strings.Join(owner, "."),
					ModuleLine: tok.Line,
					ModuleCol:  tok.Col,
					Path:       pathSegments(tok),
					Member:     &ast.SimpleType{Name: lastTok.Lexeme, Line: lastTok.Line, Col: lastTok.Col},
				}
				return p.parseTypePrefixedListLit(qualType, tok.Line, tok.Col)
			}
		}
		p.advance()
		if tok.Type == token.PATH {
			// A file's full path qualifies a member, as its short name
			// does: `db::posts.post_by_id(1)`. The postfix parser reads
			// the `.member`.
			if p.peek().Type != token.DOT {
				return nil, filePathAlone(tok)
			}
			return &ast.FilePath{Segments: pathSegments(tok), Line: tok.Line, Col: tok.Col}, nil
		}
		return &ast.Ident{Name: tok.Lexeme, Line: tok.Line, Col: tok.Col}, nil

	case token.SELF:
		// `self` in expression position is the implementing type's
		// constructor inside an interface default bounded by
		// `where self: Distinct<T>` (`self(x)`, or `self` as a function
		// value). The analyzer reports it anywhere else.
		p.advance()
		return &ast.SelfExpr{Line: tok.Line, Col: tok.Col}, nil

	case token.FN:
		return p.parseLambda()

	case token.THEN, token.TAP:
		return nil, errorAt(tok.Line, tok.Col, "`%s` is a pipe stage: write `value |> %s fn v -> ...`", tok.Lexeme, tok.Lexeme)

	case token.TYPE_IDENT:
		p.advance()
		// A struct literal is the name and a `{` on its line
		// (tryNamedStructLit); a map literal starts with `%`.
		//
		// Type-prefixed list literal: `Items[1, 2, 3]` or `Arr[1, 2, 3]`,
		// the literal-attach construction form for list-payload variants
		// and list-distinct types. The analyzer resolves the type name and
		// validates the inner list against it.
		if !p.atEnd() && p.peek().Type == token.LBRACKET {
			return p.parseTypePrefixedListLit(&ast.SimpleType{Name: tok.Lexeme, Line: tok.Line, Col: tok.Col}, tok.Line, tok.Col)
		}
		// Check for dotted name: Json.Arr[ or Shape.Point
		if !p.atEnd() && p.peek().Type == token.DOT {
			// A dotted type name can put more than one segment in front of
			// the variant: `Probe.Reading.Blips[9]` constructs a variant of
			// `Probe.Reading`. Scan the chain before consuming any of it,
			// because the extra segments belong to the name only when a
			// list body closes it off — a chain that ends in anything else
			// is ordinary member access, which the postfix parser already
			// builds.
			segs := 0
			for p.peekAt(2*segs).Type == token.DOT && p.peekAt(2*segs+1).Type == token.TYPE_IDENT {
				segs++
			}
			if segs >= 2 {
				term := p.peekAt(2 * segs).Type
				if term == token.LBRACKET {
					owner := []string{tok.Lexeme}
					var lastTok token.Token
					for i := 0; i < segs; i++ {
						p.advance() // consume DOT
						lastTok = p.peek()
						p.advance() // consume the segment
						if i < segs-1 {
							owner = append(owner, lastTok.Lexeme)
						}
					}
					qualType := &ast.QualifiedType{
						Module:     strings.Join(owner, "."),
						ModuleLine: tok.Line,
						ModuleCol:  tok.Col,
						Member:     &ast.SimpleType{Name: lastTok.Lexeme, Line: lastTok.Line, Col: lastTok.Col},
					}
					return p.parseTypePrefixedListLit(qualType, tok.Line, tok.Col)
				}
			}
			// Only consume DOT if next-next token is a TYPE_IDENT (uppercase variant name)
			// For Io.print, Iter.map etc., leave DOT for postfix parsing
			if p.pos+1 < len(p.tokens) && p.tokens[p.pos+1].Type == token.TYPE_IDENT {
				p.advance() // consume DOT
				memberTok := p.peek()
				p.advance() // consume member TYPE_IDENT
				qualType := &ast.QualifiedType{
					Module:     tok.Lexeme,
					ModuleLine: tok.Line,
					ModuleCol:  tok.Col,
					Member:     &ast.SimpleType{Name: memberTok.Lexeme, Line: memberTok.Line, Col: memberTok.Col},
				}
				// Module.Variant[...] — type-prefixed list literal with
				// dotted type name (e.g., `Json.Arr[Int(1), Int(2)]`).
				if !p.atEnd() && p.peek().Type == token.LBRACKET {
					return p.parseTypePrefixedListLit(qualType, tok.Line, tok.Col)
				}
				// Shape.Point or Shape.Circle (field access)
				return &ast.FieldAccess{
					Object: &ast.TypeIdent{Name: tok.Lexeme, Line: tok.Line, Col: tok.Col},
					Field:  &ast.Ident{Name: memberTok.Lexeme, Line: memberTok.Line, Col: memberTok.Col},
					Line:   tok.Line,
					Col:    tok.Col,
				}, nil
			}
		}
		return &ast.TypeIdent{Name: tok.Lexeme, Line: tok.Line, Col: tok.Col}, nil

	case token.CASE:
		return p.parseCase()

	case token.IF:
		return p.parseIf()

	case token.LBRACKET:
		return p.parseListLit()

	case token.HASH, token.PERCENT:
		return nil, p.sigilError(false)

	case token.LBRACE:
		if p.braceOpensMap(0) {
			return p.parseMapLit(tok)
		}
		p.advance() // consume LBRACE
		return p.parseAnonStructLit(tok, p.collectLeadingTrivia())

	case token.BEGIN:
		return p.parseBegin()

	case token.LPAREN:
		return p.parseParenExpr()

	default:
		if tok.Problem != "" {
			return nil, errorAt(tok.Line, tok.Col, "%s", tok.Problem)
		}
		if err := p.doubledComma(); err != nil {
			return nil, err
		}
		return nil, p.unexpectedToken(tok)
	}
}

// codepointLit builds the node for a CODEPOINT_LITERAL token. The lexer
// emits the kind only for a body strlit.DecodeCodepoint accepts.
func codepointLit(tok token.Token) *ast.CodepointLit {
	r, _ := strlit.DecodeCodepoint(tok.Lexeme)
	return &ast.CodepointLit{Value: r, Lexeme: tok.Lexeme, Line: tok.Line, Col: tok.Col}
}

// parseListLit parses a bracket literal: `[expr, expr, ...]`, or one with
// spreads, `[x, ..xs]`, `[..xs, y, ..ys]`. The checker decides whether it
// is a List, a Vector or a Set (ast.ListLit).
func (p *Parser) parseListLit() (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume LBRACKET
	items, endTrivia, spreads, err := p.parseCollectionItems(tok, token.RBRACKET, "list literal", spreadsAnywhere)
	if err != nil {
		return nil, err
	}
	return &ast.ListLit{Items: items, Spreads: spreads, EndTrivia: endTrivia, Line: tok.Line, Col: tok.Col}, nil
}

// spreadsAnywhere, as parseCollectionItems' refuseSpread, takes a `..`
// spread at any element and any number of them.
const spreadsAnywhere = "\x00anywhere"

// parseCollectionItems parses the comma-separated elements of a list,
// vector or set literal after its opening bracket, through the closing
// one, close. tok is the literal's first token and what names the literal,
// for errors. refuseSpread says what a `..` spread is: spreadsAnywhere
// takes one at any element, any number of them; any other text is the
// error for one; the empty text parses it as an element, which refuses it.
// A spread with nothing after its `..` but a comma or the closing bracket
// is bare: its head is an *ast.CurrentValue, and a literal takes one.
//
// The comments before the closing bracket are returned as endTrivia. The
// others are the elements' and spreads' ItemComments.
func (p *Parser) parseCollectionItems(tok token.Token, close token.TokenType, what string, refuseSpread string) (items []ast.Node, endTrivia []ast.Trivia, spreads []ast.Spread, err error) {
	closeText := "]"
	if close == token.RBRACE {
		closeText = "}"
	}
	var lc listComments
	lc.open(p)
	var bare *ast.CurrentValue
	for {
		p.skipListBreaks()
		p.listAfter(&lc)
		p.skipListBreaks()
		if !p.atEnd() && p.peek().Type == close {
			endTrivia = lc.end()
			p.advance()
			return items, endTrivia, spreads, nil
		}
		var item ast.Node
		if !p.atEnd() && p.peek().Type == token.DOTDOT && refuseSpread != "" && !p.currentValueOperandStartsItem() {
			if refuseSpread != spreadsAnywhere {
				return nil, nil, nil, errorAt(p.peek().Line, p.peek().Col, "%s", refuseSpread)
			}
			// A spread: `..expr` with no left operand, or the bare `..`.
			// The infix range operator always has a left operand, so a
			// `..` here is never a range.
			spreadTok := p.peek()
			p.advance() // consume DOTDOT
			head, err := p.spreadHead(spreadTok, close)
			if err != nil {
				return nil, nil, nil, err
			}
			if cv, ok := head.(*ast.CurrentValue); ok {
				if bare != nil {
					return nil, nil, nil, errorAt(spreadTok.Line, spreadTok.Col, "%s takes one bare `..`", what)
				}
				bare = cv
			}
			spreads = append(spreads, ast.Spread{Head: head, At: len(items), Line: spreadTok.Line, Col: spreadTok.Col})
			item = head
		} else {
			item, err = p.parseExpr(1)
			if err != nil {
				return nil, nil, nil, err
			}
			items = append(items, item)
		}
		lc.item(nodeComments(item))
		p.listAfter(&lc)
		p.skipListBreaks()
		if p.atEnd() {
			return nil, nil, nil, errorAt(tok.Line, tok.Col, "expected '%s' to close %s", closeText, what)
		}
		if p.peek().Type == close {
			continue
		}
		if p.peek().Type != token.COMMA {
			return nil, nil, nil, errorAt(p.peek().Line, p.peek().Col, "expected ',' or '%s' in %s", closeText, what)
		}
		p.advance() // consume COMMA
	}
}

// spreadHead parses what follows a spread's `..` (spreadTok, consumed): an
// expression, or nothing when a comma or close comes next, which is the bare
// `..` (an *ast.CurrentValue at the `..`).
func (p *Parser) spreadHead(spreadTok token.Token, close token.TokenType) (ast.Node, error) {
	if p.bareSpreadEnds(close) {
		return &ast.CurrentValue{Line: spreadTok.Line, Col: spreadTok.Col}, nil
	}
	p.skipNewlines()
	return p.parseExpr(1)
}

// adjacent reports whether token b starts right after token a, on its line,
// with nothing between them.
func adjacent(a, b token.Token) bool {
	return b.Line == a.Line && b.Col == a.Col+len(a.Lexeme)
}

// percentOpensLiteral reports whether the `%` at offset from the cursor
// starts a hashed literal or pattern rather than standing for the remainder
// operator: a `{`, a `[`, a type name or a `.` right after it, with no space
// between (`{`, `[`, `Kvs{`, `.Obj{`). `a % b` and `a % {b}` are a
// remainder.
func (p *Parser) percentOpensLiteral(offset int) bool {
	pct, next := p.peekAt(offset), p.peekAt(offset+1)
	if pct.Type != token.PERCENT || !adjacent(pct, next) {
		return false
	}
	switch next.Type {
	case token.LBRACE, token.LBRACKET, token.TYPE_IDENT:
		return true
	case token.DOT:
		// `.Obj{`, a variant's map; `{` is the remainder of a struct.
		return p.peekAt(offset+2).Type == token.TYPE_IDENT
	case token.IDENT:
		// A module-qualified name, `geo.Tags[...]`.
		return p.peekAt(offset+2).Type == token.DOT && p.peekAt(offset+3).Type == token.TYPE_IDENT
	}
	return false
}

// parseLiteralHead reads the type or variant name a literal or pattern
// writes right after its shape's symbol, which the caller has consumed
// (sigil): `Point`, `geo.Point`, `Shape.Circle`, `geo.Shape.Circle`, or
// `.Circle`, a variant of the enum the position expects. ok is false, with
// nothing consumed, when no name follows the symbol directly.
//
// Every segment but the last names the owner, as a dotted type name is one
// name: `Probe.Reading.Steady` is the variant `Steady` of `Probe.Reading`.
func (p *Parser) parseLiteralHead(sigil token.Token) (ast.TypeExpr, bool) {
	first := p.peek()
	if p.atEnd() || !adjacent(sigil, first) {
		return nil, false
	}
	switch first.Type {
	case token.DOT:
		if p.peekAt(1).Type != token.TYPE_IDENT {
			return nil, false
		}
		p.advance() // consume DOT
		name := p.peek()
		p.advance() // consume TYPE_IDENT
		return &ast.DotVariantType{Name: name.Lexeme, Line: first.Line, Col: first.Col}, true
	case token.IDENT, token.PATH:
		// A module-qualified name needs at least one type segment.
		if p.peekAt(1).Type != token.DOT || p.peekAt(2).Type != token.TYPE_IDENT {
			return nil, false
		}
	case token.TYPE_IDENT:
	default:
		return nil, false
	}
	return p.literalNameSegments(first), true
}

// literalNameSegments reads a dotted literal name from its first segment,
// the cursor on it: `Point`, `geo.Point`, `Shape.Circle`.
func (p *Parser) literalNameSegments(first token.Token) ast.TypeExpr {
	segments := []token.Token{first}
	p.advance()
	for !p.atEnd() && p.peek().Type == token.DOT && p.peekAt(1).Type == token.TYPE_IDENT {
		p.advance() // consume DOT
		segments = append(segments, p.peek())
		p.advance() // consume the segment
	}
	last := segments[len(segments)-1]
	if len(segments) == 1 {
		return &ast.SimpleType{Name: first.Lexeme, Line: first.Line, Col: first.Col}
	}
	owner := make([]string, 0, len(segments)-1)
	for _, seg := range segments[:len(segments)-1] {
		owner = append(owner, seg.Lexeme)
	}
	return &ast.QualifiedType{
		Module:     strings.Join(owner, "."),
		ModuleLine: first.Line,
		ModuleCol:  first.Col,
		Path:       pathSegments(first),
		Member:     &ast.SimpleType{Name: last.Lexeme, Line: last.Line, Col: last.Col},
	}
}

// atStructOpen reports whether the tokens at offset from the cursor are
// `{` with nothing between the dot and the brace: the start of a struct
// whose name the position gives, as a literal or update `{x: 1}`, a type
// `{name: String}` or a pattern `{id:}`. A struct elides its name with a
// dot as an enum's variant elides its owner (`.Circle{radius:}`).
func (p *Parser) atStructOpen(offset int) bool {
	dot, brace := p.peekAt(offset), p.peekAt(offset+1)
	return dot.Type == token.DOT && brace.Type == token.LBRACE && adjacent(dot, brace)
}

// tupleArityMessage is the error for a tuple written with fewer than two
// elements.
const tupleArityMessage = "a tuple has at least two elements; `(x)` is grouping. Use a struct or distinct type if you need a wrapper"

// parseParenExpr parses what parentheses hold in an expression: one
// expression, which they group, or a tuple literal, `(a, b, ...)`, which a
// comma at their top level makes. The cursor is on the `(`. A distinct type
// over a tuple is built by a call, `Pair(1, "x")`, which is not parsed here.
func (p *Parser) parseParenExpr() (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume LPAREN
	var lc listComments
	p.listGap(&lc)
	if !p.atEnd() && p.peek().Type == token.RPAREN {
		return nil, errorAt(tok.Line, tok.Col, "`()` is no value: a tuple has at least two elements, and the empty value is `Unit`")
	}
	var items []ast.Node
	comma := false
	for {
		item, err := p.parseExpr(1)
		if err != nil {
			return nil, err
		}
		lc.item(nodeComments(item))
		items = append(items, item)
		p.listGap(&lc)
		if p.atEnd() || p.peek().Type != token.COMMA {
			break
		}
		comma = true
		p.advance() // consume COMMA
		p.listGap(&lc)
		if p.atEnd() || p.peek().Type == token.RPAREN {
			break
		}
	}
	if p.atEnd() || p.peek().Type != token.RPAREN {
		if !comma {
			if binaryOnlyOperator(p.peek().Type) {
				return nil, p.unexpectedToken(p.peek())
			}
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected ')' after expression")
		}
		return nil, errorAt(p.peek().Line, p.peek().Col, "expected ',' or ')' after a tuple element")
	}
	if len(items) < 2 && comma {
		return nil, errorAt(tok.Line, tok.Col, tupleArityMessage)
	}
	// The comments inside the parentheses stay the items' ItemComments; a
	// grouping's formatter keeps the parentheses for them.
	lc.close()
	p.advance() // consume RPAREN
	if len(items) == 1 {
		return &ast.GroupedExpr{Expr: items[0], Line: tok.Line, Col: tok.Col}, nil
	}
	return &ast.TupleLit{Items: items, Line: tok.Line, Col: tok.Col}, nil
}

// hashTupleError is the error for a tuple written with a `#` in front of
// its parentheses, at the `#`: a tuple is `(a, b)`, its pattern `(a, b)` and
// its type `(A, B)`. The fix drops the `#`.
func hashTupleError(hash token.Token) error {
	return ParseError{Line: hash.Line, Col: hash.Col,
		Message: "a tuple is written without `#`: `(a, b)`",
		Hints:   []string{"a tuple is its parentheses alone"},
		Fix:     Replace("Drop the `#`", hash.Line, hash.Col, hash.Line, hash.Col+1, "")}
}

// bareSpreadEnds reports whether the `..` just consumed is a bare spread:
// the next token, past newlines and comments, ends the element (a comma)
// or the literal (close). The position is unchanged.
func (p *Parser) bareSpreadEnds(close token.TokenType) bool {
	for i := p.pos; i < len(p.tokens); i++ {
		switch p.tokens[i].Type {
		case token.NEWLINE, token.COMMENT, token.BLANK_LINE, token.SEMICOLON:
			continue
		case token.COMMA:
			return true
		default:
			return p.tokens[i].Type == close
		}
	}
	return false
}

// skipSeparatorsOnly consumes NEWLINE / SEMICOLON tokens but preserves
// COMMENT / BLANK_LINE so the caller can capture them as EndTrivia /
// inter-element trivia. Compare to skipNewlines (which also eats
// COMMENT / BLANK_LINE — convenient for grammar positions where trivia
// is genuinely meaningless, dangerous everywhere else).
func (p *Parser) skipSeparatorsOnly() {
	for !p.atEnd() {
		t := p.peek().Type
		if t == token.NEWLINE || t == token.SEMICOLON {
			p.advance()
		} else {
			return
		}
	}
}

// Precedence table:
//
//	or                    = 2
//	and                   = 3
//	== !=                 = 4
//	< > <= >=             = 5
//	|>                    = 6
//	.. ..=                = 7
//	+ - ||| ^^^           = 8
//	* / % &&& <<< >>>     = 9
//	unary - ~~~           = 10
//
// Prefix `not` sits between `and` and `==`, as in Python: its operand is
// everything that binds at least as tightly as `==` (notOperandPrecedence),
// so `not a == b` is `not (a == b)`, `not x |> f()` is `not (x |> f())`, and
// `not a and b` is `(not a) and b`. It stands only where such an operand
// could: alone, or as an operand of `and`, `or` or another `not`. As an
// operand of a tighter operator (`a == not b`, `-not x`) it is an error that
// asks for parentheses.
//
// The bitwise operators sit where Go puts them: `&&&` and the shifts with
// `*`, `|||` and `^^^` with `+`, so `x &&& mask == 0` is `(x &&& mask) == 0`
// and `hi <<< 8 ||| lo` is `(hi <<< 8) ||| lo`.
const prefixPrecedence = 10

// notOperandPrecedence is the minimum infix precedence `not`'s operand
// consumes: `==`'s.
const notOperandPrecedence = 4

// parseNot parses `not operand`.
func (p *Parser) parseNot(stopAtPipe bool) (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume NOT
	right, err := p.parseExprWithPipeStop(notOperandPrecedence, stopAtPipe)
	if err != nil {
		return nil, err
	}
	return &ast.Unary{Op: "not", Right: right, Line: tok.Line, Col: tok.Col}, nil
}

// shiftRightAt reports whether the tokens from i are `>>>`: three `>` on one
// line with nothing between them. The lexer leaves each `>` its own token,
// so the `>>>` that closes three nested type argument lists
// (`List<List<List<Int>>>`) needs no splitting; after an operand, the
// expression parser joins them into the shift.
func (p *Parser) shiftRightAt(i int) bool {
	if i+2 >= len(p.tokens) {
		return false
	}
	a, b, c := p.tokens[i], p.tokens[i+1], p.tokens[i+2]
	return a.Type == token.GT && b.Type == token.GT && c.Type == token.GT &&
		a.Line == b.Line && b.Line == c.Line && b.Col == a.Col+1 && c.Col == b.Col+1
}

// adjacentGTs reports whether the tokens from i are two `>` written
// together, `>>`: the C-family shift, which Nomi spells `>>>`.
func (p *Parser) adjacentGTs(i int) bool {
	if i+1 >= len(p.tokens) {
		return false
	}
	a, b := p.tokens[i], p.tokens[i+1]
	return a.Type == token.GT && b.Type == token.GT && a.Line == b.Line && b.Col == a.Col+1
}

// infixPrecedenceAt is the precedence of the infix operator starting at
// token i, `>>>` included.
func (p *Parser) infixPrecedenceAt(i int) int {
	if p.shiftRightAt(i) {
		return infixPrecedence(token.STAR)
	}
	return infixPrecedence(p.tokens[i].Type)
}

// tryOperandPrecedence is the minimum infix precedence consumed by the
// operand of a prefix `?`. It sits just above `*`/`/`/`%` (STAR, 9) and
// at-or-below calls/field access, so `?` grabs exactly one postfix-level
// operand: field access (DOT, 12) and calls (LPAREN, 11) attach to the
// operand, while `*`/`/`/`%` (9) and every lower-precedence binary operator
// (`+`, `|>`, …) stay outside it. Thus `a()? |> b()` is `(a()?) |> b()`
// and `a.b.c?` is `(a.b.c)?`.
const tryOperandPrecedence = 10

// canStartRangeOperand reports whether the given token type can begin
// an expression in range-operand position. Used to distinguish forms
// like `1..` (no end) from `1..5` — when the token after `..`/`..=`
// can't start an expression, the range is open-ended on that side.
func canStartRangeOperand(tt token.TokenType) bool {
	switch tt {
	case token.RPAREN, token.RBRACKET, token.RBRACE,
		token.COMMA, token.SEMICOLON, token.NEWLINE, token.EOF,
		token.COLON, token.PIPE, token.AND, token.OR, token.IS, token.IN,
		token.EQEQ, token.BANGEQ, token.LT, token.GT, token.LTEQ, token.GTEQ,
		token.BIT_AND, token.BIT_OR, token.BIT_XOR, token.SHL,
		token.DOTDOT, token.DOTDOTEQ,
		token.COMMENT, token.BLANK_LINE, token.END, token.ELSE, token.THEN:
		return false
	}
	return true
}

// currentValueOperandAhead reports whether the `..` at the cursor is an
// operand, the value already at a field or key of an update: what follows
// it is no operand, but a closing bracket, a comma, a binary operator, a
// pipe or a line end (`visits: .. + 1`, `rename(..)`). A `..` followed by an
// operand is a spread or an open range.
func (p *Parser) currentValueOperandAhead() bool {
	switch next := p.peekAt(1).Type; next {
	case token.PLUS, token.MINUS, token.STAR, token.SLASH, token.PERCENT, token.AS:
		return true
	default:
		return !canStartRangeOperand(next)
	}
}

// currentValueOperandStartsItem reports whether the `..` at the cursor,
// at the start of a bracket literal's element, is the left operand of a
// binary operator or pipe (`[.. |> List.reverse()]`) rather than a spread.
// A `-` after it starts the spread's head: `[..-1]` is not read as a
// subtraction.
func (p *Parser) currentValueOperandStartsItem() bool {
	next := p.peekAt(1).Type
	if next == token.MINUS || next == token.DOTDOT || next == token.DOTDOTEQ || !p.currentValueOperandAhead() {
		return false
	}
	return infixPrecedence(next) > 0 || next == token.IS || next == token.IN
}

func infixPrecedence(tt token.TokenType) int {
	switch tt {
	// `as` shares `|>`'s level and its left-to-right reading, so
	// `xs |> Iter.to_list() as List<Int>` ascribes the whole pipeline, and
	// a comparison's operand holds it: `a == b as T` is `a == (b as T)`.
	case token.PIPE, token.AS:
		return 6
	case token.OR:
		return 2
	case token.AND:
		return 3
	case token.EQEQ, token.BANGEQ, token.IS, token.IN:
		return 4
	case token.LT, token.GT, token.LTEQ, token.GTEQ:
		return 5
	// Range operators sit between comparison and arithmetic so
	// `1+2..5+6` parses as `(1+2)..(5+6)` and `1..5 == 1..5` as
	// `(1..5) == (1..5)`.
	case token.DOTDOT, token.DOTDOTEQ:
		return 7
	case token.PLUS, token.MINUS, token.BIT_OR, token.BIT_XOR:
		return 8
	case token.STAR, token.SLASH, token.PERCENT, token.BIT_AND, token.SHL:
		return 9
	case token.LPAREN:
		return 11
	case token.DOT:
		return 12
	default:
		return 0
	}
}

// parseStringInterp parses an interpolated string. The opening token is
// either STRING_START (single-line `"..."`) or TRIPLE_STRING_START
// (triple-quoted `"""..."""`); the rest of the sequence must use the
// matching family — single START/PART/END or TRIPLE_START/PART/END. A
// cross-family token is treated as a parse error (it would mean the
// lexer mis-routed a triple-quoted string).
func (p *Parser) parseStringInterp() (ast.Node, error) {
	tok := p.peek()
	triple := tok.Type == token.TRIPLE_STRING_START
	partKind := token.STRING_PART
	endKind := token.STRING_END
	if triple {
		partKind = token.TRIPLE_STRING_PART
		endKind = token.TRIPLE_STRING_END
	}
	p.advance() // consume START

	var parts []ast.StringPart
	if tok.Lexeme != "" {
		parts = append(parts, ast.StringText{Value: tok.Lexeme, Dollars: dollarRefs(tok)})
	}

	// Parse the first interpolated expression
	expr, err := p.parseExpr(1)
	if err != nil {
		return nil, err
	}
	parts = append(parts, ast.StringExpr{Expr: expr})

	// Loop over PART / END (matching the family chosen by the START kind).
	for {
		if p.atEnd() {
			return nil, errorAt(tok.Line, tok.Col, "unterminated interpolated string")
		}
		cur := p.peek()
		if cur.Type == endKind {
			p.advance()
			if cur.Lexeme != "" {
				parts = append(parts, ast.StringText{Value: cur.Lexeme, Dollars: dollarRefs(cur)})
			}
			break
		}
		if cur.Type == partKind {
			p.advance()
			if cur.Lexeme != "" {
				parts = append(parts, ast.StringText{Value: cur.Lexeme, Dollars: dollarRefs(cur)})
			}
			expr, err := p.parseExpr(1)
			if err != nil {
				return nil, err
			}
			parts = append(parts, ast.StringExpr{Expr: expr})
			continue
		}
		if cur.Problem != "" {
			return nil, errorAt(cur.Line, cur.Col, "%s", cur.Problem)
		}
		return nil, errorAt(cur.Line, cur.Col, "unexpected %s in interpolated string", tokenShown(cur))
	}

	interp := &ast.StringInterp{Parts: parts, Triple: triple, Line: tok.Line, Col: tok.Col, Source: tok.Source}
	if triple {
		interp.EndLine, interp.EndCol = tok.EndLine, tok.EndCol
	}
	return interp, nil
}

// dollarRefs are the `$name`s the lexer recorded in a string token's text,
// as the AST holds them.
func dollarRefs(tok token.Token) []ast.DollarRef {
	if len(tok.Dollars) == 0 {
		return nil
	}
	out := make([]ast.DollarRef, len(tok.Dollars))
	for i, d := range tok.Dollars {
		out[i] = ast.DollarRef{Name: d.Name, Line: d.Line, Col: d.Col}
	}
	return out
}

// parseTaggedStringInterp parses an interpolated tagged-string literal.
// Mirrors parseStringInterp but the opener is TAGGED_STRING_START or
// TAGGED_TRIPLE_STRING_START (carrying the Tag) and the result is an
// *ast.TaggedString. Subsequent PART/END tokens reuse the untagged
// STRING_PART/STRING_END (or TRIPLE_STRING_PART/TRIPLE_STRING_END)
// kinds — only the opener is tagged at the token layer.
func (p *Parser) parseTaggedStringInterp() (ast.Node, error) {
	tok := p.peek()
	triple := tok.Type == token.TAGGED_TRIPLE_STRING_START
	partKind := token.STRING_PART
	endKind := token.STRING_END
	if triple {
		partKind = token.TRIPLE_STRING_PART
		endKind = token.TRIPLE_STRING_END
	}
	p.advance() // consume START

	var parts []ast.StringPart
	if tok.Lexeme != "" {
		parts = append(parts, ast.StringText{Value: tok.Lexeme})
	}

	// Parse the first interpolated expression
	expr, err := p.parseExpr(1)
	if err != nil {
		return nil, err
	}
	parts = append(parts, ast.StringExpr{Expr: expr})

	for {
		if p.atEnd() {
			return nil, errorAt(tok.Line, tok.Col, "unterminated interpolated tagged string")
		}
		cur := p.peek()
		if cur.Type == endKind {
			p.advance()
			if cur.Lexeme != "" {
				parts = append(parts, ast.StringText{Value: cur.Lexeme})
			}
			break
		}
		if cur.Type == partKind {
			p.advance()
			if cur.Lexeme != "" {
				parts = append(parts, ast.StringText{Value: cur.Lexeme})
			}
			expr, err := p.parseExpr(1)
			if err != nil {
				return nil, err
			}
			parts = append(parts, ast.StringExpr{Expr: expr})
			continue
		}
		if cur.Problem != "" {
			return nil, errorAt(cur.Line, cur.Col, "%s", cur.Problem)
		}
		return nil, errorAt(cur.Line, cur.Col, "unexpected %s in interpolated tagged string", tokenShown(cur))
	}

	n := &ast.TaggedString{
		Tag:    tok.Tag,
		Triple: triple,
		Parts:  parts,
		Line:   tok.Line, Col: tok.Col,
	}
	if triple {
		n.BodyCol = tok.Indent + 1
	}
	return n, nil
}

// parseIf parses an if expression:
//
//	if <cond> { <block> } [else { <block> } | else if ...]
//	if <pattern> = <expr> { <block> } [else { <block> } | else if ...]
func (p *Parser) parseIf() (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume IF
	cond, condPattern, err := p.parseIfCondition()
	if err != nil {
		return nil, err
	}
	return p.parseIfBranches(tok, cond, condPattern, false)
}

// parseIfCondition parses an `if`'s condition up to its `then`: a Bool, or
// `Pattern = value`, the refutable-match form. The pattern form commits only
// when a single pattern is followed by `=`.
func (p *Parser) parseIfCondition() (cond, condPattern ast.Node, err error) {
	savedPattern := p.mark()
	if !p.atEnd() && p.canStartPattern() {
		if pat, patErr := p.parseSinglePattern(); patErr == nil && !p.atEnd() && p.peek().Type == token.EQ {
			p.advance() // consume EQ
			cond, err = p.parseExpr(1)
			if err != nil {
				return nil, nil, err
			}
			return cond, pat, nil
		}
		p.rewind(savedPattern)
	}
	cond, err = p.parseExpr(1)
	return cond, nil, err
}

// parseIfBranches parses an `if` from its `then`, its condition read. An
// `if` whose `then` ends its line is the block form: each branch runs on
// the lines below to the next `else` or to `end`, and an `else if c then`
// chain shares the one `end`, which only the first `if` of the chain
// (chained false) consumes. Anything after `then` on its line makes the
// `if` one inline expression with no `end`, whose `else` stands on the same
// line (spec §8 *`if`/`else`*).
func (p *Parser) parseIfBranches(tok token.Token, cond, condPattern ast.Node, chained bool) (*ast.If, error) {
	if p.atEnd() || p.peek().Type != token.THEN {
		at := p.peek()
		if p.atEnd() || at.Type == token.NEWLINE {
			at = p.lastReal()
		}
		return nil, errorAt(at.Line, at.Col, "expected `then` after the `if` condition")
	}
	thenTok := p.peek()
	p.advance() // consume THEN
	if !p.atLineEnd() {
		if chained {
			next := p.peek()
			return nil, errorAt(next.Line, next.Col, "an `else if` in an `if` written over several lines ends its line at `then`, with its branch below")
		}
		return p.parseInlineIf(tok, thenTok, cond, condPattern)
	}
	then, err := p.parseBody(tok, "an `if` branch", stopAtElse, false)
	if err != nil {
		return nil, err
	}
	n := &ast.If{Cond: cond, CondPattern: condPattern, Then: then, Line: tok.Line, Col: tok.Col}
	if !p.atEnd() && p.peek().Type == token.ELSE {
		elseTok := p.peek()
		p.advance() // consume ELSE
		if !p.atEnd() && p.peek().Type == token.IF && p.peek().Line == elseTok.Line {
			elseStart := p.pos
			ifTok := p.peek()
			p.advance() // consume IF
			c, cp, err := p.parseIfCondition()
			if err != nil {
				return nil, err
			}
			inner, err := p.parseIfBranches(ifTok, c, cp, true)
			if err != nil {
				return nil, err
			}
			p.recordSpan(inner, elseStart)
			n.Else = inner
		} else {
			if !p.atLineEnd() {
				next := p.peek()
				return nil, errorAt(next.Line, next.Col, "`else` ends its line in an `if` written over several lines, with its branch below; an inline `if c then a else b` stands on one line")
			}
			els, err := p.parseBody(tok, "an `else` branch", stopAtEnd, false)
			if err != nil {
				return nil, err
			}
			n.Else = els
		}
	}
	if chained {
		return n, nil
	}
	if _, err := p.expectEnd(tok, "the `if`"); err != nil {
		return nil, err
	}
	return n, nil
}

// parseInlineIf parses the inline form after its `then`: the branch, and an
// `else` on the same line whose branch extends as far right as an
// expression does, or an inline `else if`.
func (p *Parser) parseInlineIf(tok, thenTok token.Token, cond, condPattern ast.Node) (*ast.If, error) {
	node, err := p.parseInlineBranch()
	if err != nil {
		return nil, err
	}
	n := &ast.If{Cond: cond, CondPattern: condPattern, Then: inlineBlock(thenTok, node), Inline: true, Line: tok.Line, Col: tok.Col}
	line, _ := tokenEndPos(p.lastReal())
	if p.atEnd() || p.peek().Type != token.ELSE || p.peek().Line != line {
		return n, nil
	}
	elseTok := p.peek()
	p.advance() // consume ELSE
	if p.atLineEnd() {
		return nil, errorAt(elseTok.Line, elseTok.Col, "an inline `if`'s `else` is followed by its value on the same line: `if c then a else b`")
	}
	if p.peek().Type == token.IF {
		elseStart := p.pos
		ifTok := p.peek()
		p.advance() // consume IF
		c, cp, err := p.parseIfCondition()
		if err != nil {
			return nil, err
		}
		inner, err := p.parseIfBranches(ifTok, c, cp, false)
		if err != nil {
			return nil, err
		}
		if !inner.Inline {
			return nil, errorAt(ifTok.Line, ifTok.Col, "an inline `if`'s `else if` is inline too, with its value after `then` on the same line")
		}
		p.recordSpan(inner, elseStart)
		n.Else = inner
		return n, nil
	}
	els, err := p.parseInlineBranch()
	if err != nil {
		return nil, err
	}
	n.Else = inlineBlock(elseTok, els)
	return n, nil
}

// parseWith parses the statement `with Type.field = value`. The override
// lasts from here to the end of the enclosing block. A statement replaces one
// field; several fields are several `with` lines.
func (p *Parser) parseWith() (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume WITH
	if p.atEnd() || p.peek().Line != tok.Line {
		return nil, errorAt(tok.Line, tok.Col, "expected an application field override after `with`, such as `with MyApp.logger = Silent`")
	}
	start := p.peek()
	target, err := p.parseWithTarget()
	if err != nil {
		return nil, err
	}
	if p.atEnd() || p.peek().Type != token.EQ {
		return nil, errorAt(start.Line, start.Col, "expected '=' after the application field in `with`")
	}
	p.advance() // consume EQ
	p.skipNewlines()
	if p.atEnd() {
		return nil, errorAt(tok.Line, tok.Col, "expected a value after '=' in `with`")
	}
	value, err := p.parseExpr(1)
	if err != nil {
		return nil, err
	}
	if !p.atEnd() {
		switch next := p.peek(); next.Type {
		case token.COMMA:
			return nil, errorAt(next.Line, next.Col, "a `with` statement replaces one field; write one `with` line per field")
		}
	}
	return &ast.With{Target: target, Value: value, Line: tok.Line, Col: tok.Col}, nil
}

// parseWithTarget parses the application field a `with` override replaces:
// a type name, optionally file-qualified, then `.field`
// (`MyApp.logger`, `app.MyApp.logger`).
func (p *Parser) parseWithTarget() (*ast.FieldAccess, error) {
	withStart := p.pos
	first := p.peek()
	var left ast.Node
	switch first.Type {
	case token.TYPE_IDENT:
		left = &ast.TypeIdent{Name: first.Lexeme, Line: first.Line, Col: first.Col}
	case token.IDENT:
		left = &ast.Ident{Name: first.Lexeme, Line: first.Line, Col: first.Col}
	default:
		return nil, errorAt(first.Line, first.Col, "expected an application field such as `MyApp.logger` after `with`")
	}
	p.advance()
	for !p.atEnd() && p.peek().Type == token.DOT {
		dot := p.peek()
		p.advance() // consume DOT
		field := p.peek()
		if field.Type != token.IDENT && field.Type != token.TYPE_IDENT {
			return nil, errorAt(dot.Line, dot.Col, "expected field name after '.'")
		}
		p.advance()
		left = &ast.FieldAccess{Object: left, Field: &ast.Ident{Name: field.Lexeme, Line: field.Line, Col: field.Col}, Line: dot.Line, Col: dot.Col}
		p.recordSpan(left, withStart)
	}
	target, ok := left.(*ast.FieldAccess)
	if !ok {
		return nil, errorAt(first.Line, first.Col, "expected an application field such as `MyApp.logger` after `with`")
	}
	return target, nil
}

// parseDefer parses `defer call(...)`, a statement that registers a
// Unit-returning call for block-exit cleanup, and its error-only form
// `defer on error call(...)`. `on` and `error` are contextual: they open
// the form only as the two names right after `defer` on its line, where an
// expression could not hold two names in a row.
func (p *Parser) parseDefer() (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume DEFER
	onError, onLine, onCol := false, 0, 0
	if on, kw := p.peek(), p.peekAt(1); on.Type == token.IDENT && on.Lexeme == "on" && on.Line == tok.Line &&
		kw.Type == token.IDENT && kw.Lexeme == "error" && kw.Line == on.Line {
		onError, onLine, onCol = true, on.Line, on.Col
		p.advance() // consume `on`
		p.advance() // consume `error`
		if p.atEnd() || p.peek().Type == token.NEWLINE {
			return nil, p.errorOnLine(kw.Line, "expected call after `defer on error`")
		}
	}
	p.skipNewlines()

	if p.atEnd() {
		line := tok.Line
		if !p.atEnd() {
			line = p.peek().Line
		}
		return nil, p.errorOnLine(line, "expected call after `defer`")
	}
	call, err := p.parseExpr(1)
	if err != nil {
		return nil, err
	}
	return &ast.Defer{Call: call, OnError: onError, Line: tok.Line, Col: tok.Col, OnLine: onLine, OnCol: onCol}, nil
}

// parseConcurrentBlock parses `concurrent { body }` — the structured
// concurrency scope from spec §16. Called from the IDENT
// branch of parsePrimary after the caller has confirmed the current
// token's lexeme is `concurrent` and that it ends its line; this
// function consumes the contextual keyword and the body to its `end`. Body parsing
// reuses the regular block machinery; semantics (last-expression-is-
// value, lambda-scoped `return`/`?`, runtime task scoping) are
// layered on by the analyzer (analysis/checker.go) and the IR builder
// (internal/irbuild). Position info points at the `concurrent` lexeme.
func (p *Parser) parseConcurrentBlock() (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume the contextual `concurrent` IDENT

	body, err := p.parseEndBody(tok, "a `concurrent` block")
	if err != nil {
		return nil, err
	}

	return &ast.ConcurrentBlock{
		Body: body,
		Line: tok.Line,
		Col:  tok.Col,
	}, nil
}

// parseTestDecl parses:
//
//	test "name"            (body, then `end`)
//	test "name", ctx       (body, then `end`)
//	group "name"           (clock, boot and setup lines and tests, then `end`)
func (p *Parser) parseTestDecl() (ast.Node, error) {
	tok := p.peek()
	group := tok.Type != token.TEST
	p.advance() // consume `test` or the contextual `group`

	var nameTok token.Token
	var name string
	switch {
	case group && p.atLineEnd():
		// `group` alone on its line: the name is missing. The body is
		// still read as a group's, so its tests are checked and an editor
		// offers inside it what it offers inside any group. The
		// declaration has no name position, so the checker does not
		// report the name again.
		p.softError(ParseError{
			Line:    tok.Line,
			Col:     tok.Col,
			Message: "a `group` needs a name; name the group for what its tests share, such as `group \"dates\"`",
		})
	case p.atEnd() || p.peek().Type != token.STRING_LITERAL:
		if group {
			return nil, errorAt(tok.Line, tok.Col, "expected group name string after `group`")
		}
		return nil, errorAt(tok.Line, tok.Col, "expected test name string after `test`")
	default:
		nameTok = p.peek()
		name = nameTok.Lexeme
		p.advance()
	}

	var contextPattern ast.Node
	if !group && !p.atEnd() && p.peek().Type == token.COMMA {
		p.advance() // consume COMMA
		pat, err := p.parseSinglePattern()
		if err != nil {
			return nil, err
		}
		contextPattern = pat
	}

	bodyRecoveries := p.recoveries
	var boot ast.Node
	var bootLine int
	var bootCol int
	var setup ast.Node
	var setupLine int
	var setupCol int
	var clock ast.Node
	var clockLine int
	var clockCol int
	var clockLeading []ast.Trivia
	var clockTrailing []ast.Trivia
	var subtests *ast.GroupSubtests
	var body *ast.Block
	if group {
		parsed, err := p.parseGroupBody(tok)
		if err != nil {
			return nil, err
		}
		body = parsed.block
		boot = parsed.boot
		bootLine = parsed.bootLine
		bootCol = parsed.bootCol
		setup = parsed.setup
		setupLine = parsed.setupLine
		setupCol = parsed.setupCol
		clock = parsed.clock
		clockLine = parsed.clockLine
		clockCol = parsed.clockCol
		clockLeading = parsed.clockLeading
		clockTrailing = parsed.clockTrailing
		subtests = parsed.subtests
	} else {
		var err error
		body, err = p.parseEndBody(tok, "a test's body")
		if err != nil {
			return nil, err
		}
	}

	testDecl := &ast.TestDecl{
		Name:           name,
		Group:          group,
		Subtests:       subtests,
		Clock:          clock,
		ClockLine:      clockLine,
		ClockCol:       clockCol,
		ClockLeading:   clockLeading,
		ClockTrailing:  clockTrailing,
		Boot:           boot,
		Setup:          setup,
		ContextPattern: contextPattern,
		Body:           body,
		Line:           tok.Line,
		Col:            tok.Col,
		NameLine:       nameTok.Line,
		NameCol:        nameTok.Col,
		BootLine:       bootLine,
		BootCol:        bootCol,
		SetupLine:      setupLine,
		SetupCol:       setupCol,
	}
	// A repaired body is not evidence of anything: the `assert` you are
	// halfway through typing is exactly what recovery replaced with an
	// error node, so this whole-declaration requirement would discard the
	// test and take its scopes with it — the same "judging a partial node
	// as if it were complete" the recovery exists to avoid. The strict
	// parsers never repair, so they always run the check.
	if !testDeclContainsAssertion(testDecl) && p.recoveries == bodyRecoveries {
		if group {
			return nil, errorAt(tok.Line, tok.Col, "group block must contain at least one assert or refute")
		}
		return nil, errorAt(tok.Line, tok.Col, "test block must contain at least one assert or refute")
	}

	return testDecl, nil
}

func testDeclContainsAssertion(decl *ast.TestDecl) bool {
	if decl == nil || decl.Body == nil {
		return false
	}
	if !decl.Group {
		_, _, ok := firstNestedAssertion(decl.Body)
		return ok
	}
	for _, stmt := range decl.Body.Stmts {
		child, ok := stmt.(*ast.TestDecl)
		if ok && testDeclContainsAssertion(child) {
			return true
		}
	}
	return false
}

// groupBody is what a `group "…"` body yields. A struct
// rather than a return list: the list had reached nine values before
// `clock` was added, at which point every call site was positional
// guesswork.
type groupBody struct {
	block         *ast.Block
	boot          ast.Node
	bootLine      int
	bootCol       int
	setup         ast.Node
	setupLine     int
	setupCol      int
	clock         ast.Node
	clockLine     int
	clockCol      int
	clockLeading  []ast.Trivia
	clockTrailing []ast.Trivia
	subtests      *ast.GroupSubtests
}

// parseGroupBody parses a group's body: at most one `clock`, one `boot` and
// one `setup` line, and its `test` blocks, in any order, or a `subtests`
// block that holds them all. The lines run in a fixed order whatever their
// position, so position means nothing; `nomi fmt` moves them to the top.
// Groups do not nest.
func (p *Parser) parseGroupBody(open token.Token) (groupBody, error) {
	var out groupBody
	if err := p.headerEnds("a group's body"); err != nil {
		return out, err
	}
	line, col := tokenEndPos(p.lastReal())
	var children []ast.Node
	endTrivia, err := p.parseGroupItems(&out, &children, nil)
	if err != nil {
		return out, err
	}
	closeTok, err := p.expectEnd(open, "the group")
	if err != nil {
		return out, err
	}

	block := &ast.Block{
		Stmts:   children,
		Line:    line,
		Col:     col,
		EndLine: closeTok.Line,
		EndCol:  closeTok.Col,
	}
	for _, t := range endTrivia {
		block.AddTrailing(t)
	}
	out.block = block
	return out, nil
}

// groupSubtestsAloneMsg is the error at a group item beside a `subtests`
// block: the block repeats the group's items once per row, so an item
// outside it would run with no row, and a group that boots per row in one
// place and once in another reads as one group and runs as two.
const groupSubtestsAloneMsg = "a `group` with a `subtests` block holds nothing else: its clock, boot, setup and tests go inside the block, which runs them once per row"

// parseGroupItems parses a group body's items up to its `end`, which it
// leaves unconsumed, and answers the comments before the `end`.
// rows is the `subtests` block the items are inside, or nil for the
// group's own body.
func (p *Parser) parseGroupItems(out *groupBody, children *[]ast.Node, rows *ast.GroupSubtests) ([]ast.Trivia, error) {
	items := 0
	for {
		leading := p.collectLeadingTrivia()
		if p.atEnd() || p.peek().Type == token.END {
			return leading, nil
		}
		if rows == nil && out.subtests != nil {
			return nil, errorAt(p.peek().Line, p.peek().Col, groupSubtestsAloneMsg)
		}
		items++

		if p.atGroupSubtests() {
			kw := p.peek()
			if rows != nil {
				return nil, errorAt(kw.Line, kw.Col, "`subtests` in a group cannot hold another `subtests`: each row of the outer one boots the group once")
			}
			if items > 1 {
				return nil, errorAt(kw.Line, kw.Col, groupSubtestsAloneMsg)
			}
			if err := p.parseGroupSubtests(out, children, leading); err != nil {
				return nil, err
			}
			continue
		}

		// `clock Clock.Virtual` / `clock Clock.System` selects which clock the tests
		// below run under. Contextual keyword, like boot and setup.
		if p.peek().Type == token.IDENT && p.peek().Lexeme == "clock" {
			clockTok := p.peek()
			if out.clock != nil {
				return nil, errorAt(clockTok.Line, clockTok.Col, "a `group` has at most one `clock` line")
			}
			p.advance() // consume contextual clock
			if p.atEnd() || p.peek().Line != clockTok.Line || !canStartRangeOperand(p.peek().Type) {
				return nil, errorAt(clockTok.Line, clockTok.Col, "expected a clock after `clock`, such as `clock Clock.Virtual`")
			}
			clockNode, err := p.parseExpr(1)
			if err != nil {
				return nil, err
			}
			// The expected type is known here, so `.Virtual` resolves
			// without an import — the same parse-time stamp param defaults
			// use, and for the same reason: an imported module is
			// re-parsed for evaluation and that re-parse discards whatever
			// the analyzer stamped.
			stampParamDefaultEnum(clockNode, "Clock")
			out.clock = clockNode
			out.clockLine = clockTok.Line
			out.clockCol = clockTok.Col
			out.clockLeading = leading
			out.clockTrailing = p.collectTrailingComment(clockNode.LineNum())
			continue
		}

		if p.peek().Type == token.FN && p.peekAt(1).Lexeme == "boot" {
			fnTok := p.peek()
			return nil, errorAt(fnTok.Line, fnTok.Col, "a `group` does not define `fn boot`; it names an entry's boot on a `boot` line, such as `boot server.boot(startup)`")
		}

		// `boot server.boot(startup)` names the entry boot each test in
		// the group runs. Contextual keyword, like clock and setup.
		if p.peek().Type == token.IDENT && p.peek().Lexeme == "boot" && p.peekAt(1).Line == p.peek().Line {
			bootTok := p.peek()
			if out.boot != nil {
				return nil, errorAt(bootTok.Line, bootTok.Col, "a `group` has at most one `boot` line")
			}
			p.advance() // consume contextual boot
			if p.atEnd() || p.peek().Line != bootTok.Line || !canStartRangeOperand(p.peek().Type) {
				return nil, errorAt(bootTok.Line, bootTok.Col, "expected a call to an entry's boot after `boot`, such as `boot server.boot(startup)`")
			}
			bootNode, err := p.parseExpr(1)
			if err != nil {
				return nil, err
			}
			out.boot = bootNode
			out.bootLine = bootTok.Line
			out.bootCol = bootTok.Col
			trailing := p.collectTrailingComment(bootNode.LineNum())
			if carrier, ok := bootNode.(ast.HasTrivia); ok {
				attachTrivia(carrier, leading, trailing)
			}
			continue
		}

		if p.peek().Type == token.IDENT && p.peek().Lexeme == "setup" {
			setupTok := p.peek()
			if out.setup != nil {
				return nil, errorAt(setupTok.Line, setupTok.Col, "a `group` has at most one `setup` line")
			}
			p.advance() // consume contextual setup
			if p.atEnd() || p.peek().Line != setupTok.Line || !canStartRangeOperand(p.peek().Type) {
				return nil, errorAt(setupTok.Line, setupTok.Col, "expected setup expression")
			}
			setupNode, err := p.parseExpr(1)
			if err != nil {
				return nil, err
			}
			if _, ok := setupNode.(*ast.Block); !ok {
				setupNode = &ast.Block{
					Stmts: []ast.Node{
						&ast.ExprStmt{Expr: setupNode, Line: setupTok.Line, Col: setupTok.Col},
					},
					Line: setupTok.Line,
					Col:  setupTok.Col,
				}
			}
			out.setup = setupNode
			out.setupLine = setupTok.Line
			out.setupCol = setupTok.Col
			trailing := p.collectTrailingComment(setupNode.LineNum())
			if carrier, ok := setupNode.(ast.HasTrivia); ok {
				attachTrivia(carrier, leading, trailing)
			}
			continue
		}

		if p.atGroupStart() {
			nested := p.peek()
			return nil, errorAt(nested.Line, nested.Col, "a `group` cannot contain another `group`; write a sibling group instead")
		}

		if p.peek().Type != token.TEST {
			return nil, errorAt(p.peek().Line, p.peek().Col, "a group body may contain only clock, boot, setup, subtests and test declarations")
		}

		start := p.pos
		node, err := p.parseTestDecl()
		if err != nil {
			return nil, err
		}
		p.recordSpan(node, start)
		trailing := p.collectTrailingComment(node.LineNum())
		attachTrivia(node.(ast.HasTrivia), leading, trailing)
		*children = append(*children, node)
	}
}

// atGroupSubtests reports whether the cursor, at the start of a group item,
// is on a `subtests` block: the word, then after a space an expression on
// its line. Nothing else in a group body starts with a name, so the word is
// the block's keyword here before its comma is seen.
func (p *Parser) atGroupSubtests() bool {
	if p.atEnd() {
		return false
	}
	tok, next := p.peek(), p.peekAt(1)
	return tok.Type == token.IDENT && tok.Lexeme == "subtests" &&
		next.Line == tok.Line && next.Col != tok.Col+len(tok.Lexeme) && canStartRangeOperand(next.Type)
}

// parseGroupSubtests parses a group's `subtests rows, pattern, name` block,
// its items below and its `end`, with the cursor at the keyword: its header into out.subtests and
// its items into out and children. leading is the comments above it.
func (p *Parser) parseGroupSubtests(out *groupBody, children *[]ast.Node, leading []ast.Trivia) error {
	start := p.pos
	kw := p.peek()
	p.advance() // consume the contextual `subtests`
	rows, err := p.parseExpr(1)
	if err != nil {
		return err
	}
	if p.atEnd() || p.peek().Type != token.COMMA {
		return errorAt(kw.Line, kw.Col, "expected a comma and a pattern after the rows in `subtests`, such as `subtests [\"memory\", \"sqlite\"], store`")
	}
	comma := p.peek()
	p.advance() // consume COMMA
	if p.atEnd() || p.peek().Line != comma.Line || !p.canStartPattern() {
		return errorAt(kw.Line, kw.Col, "expected a pattern after the rows in `subtests`, such as `subtests [\"memory\", \"sqlite\"], store`")
	}
	pattern, err := p.parseSinglePattern()
	if err != nil {
		return err
	}
	name, err := p.parseSubtestsName(kw)
	if err != nil {
		return err
	}
	if err := p.headerEnds("a `subtests` block"); err != nil {
		return err
	}
	gs := &ast.GroupSubtests{Rows: rows, Pattern: pattern, Name: name, Line: kw.Line, Col: kw.Col}
	attachTrivia(gs, leading, nil)
	out.subtests = gs
	endTrivia, err := p.parseGroupItems(out, children, gs)
	if err != nil {
		return err
	}
	closeTok, err := p.expectEnd(kw, "the `subtests` block")
	if err != nil {
		return err
	}
	gs.EndTrivia = endTrivia
	gs.EndLine, gs.EndCol = closeTok.Line, closeTok.Col
	p.recordSpan(gs, start)
	return nil
}

func (p *Parser) parseAssertion() (ast.Node, error) {
	tok := p.peek()
	refute := tok.Type == token.REFUTE
	p.advance()
	if !refute {
		if node, ok, err := p.tryParseHeadPatternAssertion(tok); ok || err != nil {
			return node, err
		}
	}
	if p.atEnd() || p.peek().Line != tok.Line || !canStartRangeOperand(p.peek().Type) {
		return &ast.Assertion{
			Refute: refute,
			Line:   tok.Line,
			Col:    tok.Col,
		}, nil
	}
	expr, err := p.parseExpr(1)
	if err != nil {
		return nil, err
	}
	return &ast.Assertion{
		Refute: refute,
		Expr:   expr,
		Line:   tok.Line,
		Col:    tok.Col,
	}, nil
}

// atGroupStart reports whether the cursor is on the contextual keyword
// `group` that opens a test group (isGroupStart).
func (p *Parser) atGroupStart() bool {
	return !p.atEnd() && isGroupStart(p.peek(), p.peekAt(1))
}

// isGroupStart reports whether tok is the contextual keyword `group` that
// opens a test group: the word followed on its line by the group's name
// string, or alone on its line, a group whose name is missing (parseTestDecl
// reports that). No other statement puts a string right after a name, so
// anywhere else `group` is an ordinary identifier (`group = 3`, `group(x)`,
// `group.name`); in a body, a line that is `group` alone reads the name.
func isGroupStart(tok, next token.Token) bool {
	if tok.Type != token.IDENT || tok.Lexeme != "group" || next.Line != tok.Line {
		return false
	}
	// The end of the input ends the line as a newline does, so `group` as a
	// file's last word means what it means with a line break after it.
	return next.Type == token.STRING_LITERAL || next.Type == token.STRING_START ||
		next.Type == token.NEWLINE || next.Type == token.EOF
}

// tryParseSubtests parses `subtests rows, pattern`, its body and `end`, at
// the start of a block statement. `subtests` is a contextual keyword: the statement is one
// only when, after a space, an expression starts on the word's line and a
// comma follows it, which no other statement can start with. Anything else
// (`subtests = 3`, `subtests(x)`, a bare `subtests`) is restored and parsed
// as the ordinary statement it is, where `subtests` is an identifier. Once
// the comma is seen the statement is committed, and a missing pattern or
// body is an error at the keyword.
func (p *Parser) tryParseSubtests() (ast.Node, bool, error) {
	tok := p.peek()
	if p.blockDepth == 0 || tok.Type != token.IDENT || tok.Lexeme != "subtests" {
		return nil, false, nil
	}
	next := p.peekAt(1)
	if next.Line != tok.Line || next.Col == tok.Col+len(tok.Lexeme) || !canStartRangeOperand(next.Type) {
		// `subtests(x)`, with nothing between the word and what follows,
		// is a call, as tree-sitter's scanner reads it.
		return nil, false, nil
	}
	switch next.Type {
	case token.EQ, token.DOT, token.MINUS:
		// A binding, a field read or a subtraction of the name.
		return nil, false, nil
	}
	saved := p.mark()
	restore := func() (ast.Node, bool, error) {
		p.rewind(saved)
		return nil, false, nil
	}
	p.advance() // consume the contextual `subtests`
	rows, err := p.parseExpr(1)
	if err != nil || p.atEnd() || p.peek().Type != token.COMMA {
		return restore()
	}
	comma := p.peek()
	p.advance() // consume COMMA
	if p.atEnd() || p.peek().Line != comma.Line || !p.canStartPattern() {
		return nil, true, errorAt(tok.Line, tok.Col, "expected a pattern after the rows in `subtests`, such as `subtests cases, (input, expected)`")
	}
	st, err := p.parseSubtestsRest(tok, rows)
	if err != nil {
		return nil, true, err
	}
	return st, true, nil
}

// parseSubtestsRest parses what follows the rows of a `subtests`
// statement, with the cursor at its pattern: the pattern, the optional
// name and the body.
func (p *Parser) parseSubtestsRest(tok token.Token, rows ast.Node) (*ast.Subtests, error) {
	pattern, err := p.parseSinglePattern()
	if err != nil {
		return nil, err
	}
	name, err := p.parseSubtestsName(tok)
	if err != nil {
		return nil, err
	}
	body, err := p.parseEndBody(tok, "a `subtests` body")
	if err != nil {
		return nil, err
	}
	return &ast.Subtests{
		Rows:    rows,
		Pattern: pattern,
		Name:    name,
		Body:    body,
		Line:    tok.Line,
		Col:     tok.Col,
	}, nil
}

// atSubtestsStage reports whether the cursor, just after a `|>`, is at a
// `subtests` stage: the word, then after a space a pattern on its line.
// `x |> subtests(y)`, a bare `x |> subtests` and `x |> subtests % 2` stay
// ordinary stages, where `subtests` is a name.
func (p *Parser) atSubtestsStage() bool {
	if p.atEnd() {
		return false
	}
	tok, next := p.peek(), p.peekAt(1)
	if tok.Type != token.IDENT || tok.Lexeme != "subtests" {
		return false
	}
	if next.Line != tok.Line || next.Col == tok.Col+len(tok.Lexeme) {
		return false
	}
	if next.Type == token.LBRACE {
		// A struct pattern, `{a:, b:}`.
		return true
	}
	if !canStartPatternAssertion(next.Type) {
		return false
	}
	if next.Type == token.PERCENT {
		// `subtests % 2` is a remainder.
		return false
	}
	return next.Type != token.MINUS
}

// subtestsStageStatementMsg is the error at a `|> subtests` stage whose
// pipeline is not a statement of its own, and subtestsStageLastMsg at one
// a stage follows.
const (
	subtestsStageStatementMsg = "a `|> subtests` stage has no value, so its pipeline must be a statement of its own"
	subtestsStageLastMsg      = "`|> subtests` must be the last stage of its pipeline: it has no value to pass on"
)

// parseSubtestsStage parses `rows |> subtests pattern, name`, its body and `end`, the
// `subtests` statement with the pipe's source as its rows, with the cursor
// at the `subtests` word. start is the token index the pipeline starts at:
// the stage is accepted only on a pipeline that is the whole expression of
// a statement in a block (stmtExpr), and only as its last stage.
func (p *Parser) parseSubtestsStage(rows ast.Node, start int, leading []ast.Trivia) (ast.Node, error) {
	tok := p.peek()
	if p.blockDepth == 0 || p.stmtExpr != start+1 {
		return nil, errorAt(tok.Line, tok.Col, subtestsStageStatementMsg)
	}
	p.advance() // consume the contextual `subtests`
	st, err := p.parseSubtestsRest(tok, rows)
	if err != nil {
		return nil, err
	}
	st.Piped = true
	st.StageLeading = leading
	p.recordSpan(st, start)
	for i := p.pos; i < len(p.tokens); i++ {
		next := p.tokens[i]
		if next.Type == token.PIPE {
			return nil, errorAt(next.Line, next.Col, subtestsStageLastMsg)
		}
		if next.Type != token.COMMENT && next.Type != token.BLANK_LINE && next.Type != token.NEWLINE {
			break
		}
	}
	return st, nil
}

// parseSubtestsName parses the optional `, name` after a `subtests` pattern,
// and answers nil when no comma follows the pattern. The name is an
// expression that starts on its comma's line and ends with the header's
// line.
func (p *Parser) parseSubtestsName(kw token.Token) (ast.Node, error) {
	if p.atEnd() || p.peek().Type != token.COMMA {
		return nil, nil
	}
	comma := p.peek()
	p.advance() // consume COMMA
	if p.atEnd() || p.peek().Line != comma.Line || !canStartRangeOperand(p.peek().Type) {
		return nil, errorAt(kw.Line, kw.Col, "expected the row's name after the pattern in `subtests`, such as `subtests cases, (description, input), description`")
	}
	name, err := p.parseExpr(1)
	if err != nil {
		return nil, err
	}
	return name, nil
}

func (p *Parser) tryParseHeadPatternAssertion(assertTok token.Token) (ast.Node, bool, error) {
	if p.atEnd() || p.peek().Line != assertTok.Line || !p.canStartPattern() {
		return nil, false, nil
	}

	saved := p.mark()
	pat, err := p.parseSinglePattern()
	if err == nil && !p.atEnd() && p.peek().Type == token.EQ {
		p.advance() // consume EQ
		val, err := p.parseExpr(1)
		if err != nil {
			return nil, true, err
		}
		return &ast.PatternDestructure{
			Pattern:    pat,
			Value:      val,
			AssertLine: assertTok.Line,
			AssertCol:  assertTok.Col,
			Line:       assertTok.Line,
			Col:        assertTok.Col,
		}, true, nil
	}

	p.rewind(saved)
	return nil, false, nil
}

// statementEnds reports an error when another statement starts right after
// the one just parsed, with nothing between them: a name followed by a
// brace, `Point{x:}` or `Kvs{}`, would otherwise read as a name and then a
// block, and `Kvs%{...}` as a name and then a map. Statements on one line
// separated by a space or a `;` are unchanged.
func (p *Parser) statementEnds() error {
	if p.atEnd() || p.pos == 0 {
		return nil
	}
	next := p.peek()
	switch next.Type {
	case token.LBRACE, token.LBRACKET, token.LPAREN, token.HASH, token.PERCENT,
		token.IDENT, token.TYPE_IDENT, token.SELF, token.DOT, token.UNDERSCORE, token.PLACEHOLDER, token.CAPTURE,
		token.INT, token.FLOAT, token.DECIMAL, token.CODEPOINT_LITERAL,
		token.STRING_LITERAL, token.TRIPLE_STRING_LITERAL, token.RAW_STRING_LITERAL,
		token.RAW_TRIPLE_STRING_LITERAL, token.STRING_START, token.TRIPLE_STRING_START:
		// The start of an expression, which would parse as a statement of
		// its own. Anything else is left to the next statement's parse,
		// which says what is wrong with it.
	default:
		return nil
	}
	switch prev := p.tokens[p.pos-1]; prev.Type {
	case token.NEWLINE, token.SEMICOLON, token.BLANK_LINE, token.COMMENT:
		// The statement already took its terminator.
		return nil
	default:
		if line, col := tokenEndPos(prev); line != next.Line || col != next.Col {
			return nil
		}
	}
	if prev := p.tokens[p.pos-1]; prev.Type == token.IDENT && isStringStart(next.Type) {
		// `date"2026"`: a typed literal whose tag is not a type name.
		return errorAt(prev.Line, prev.Col,
			"a typed literal starts with a type name, and `%s` is not one: a type name starts with a capital letter, as in `%s\"...\"`",
			prev.Lexeme, strings.ToUpper(prev.Lexeme[:1])+prev.Lexeme[1:])
	}
	return errorAt(next.Line, next.Col, "unexpected %s right after the end of a statement", tokenShown(next))

}

// isStringStart reports whether a token of type t starts a string literal.
func isStringStart(t token.TokenType) bool {
	switch t {
	case token.STRING_LITERAL, token.TRIPLE_STRING_LITERAL, token.RAW_STRING_LITERAL,
		token.RAW_TRIPLE_STRING_LITERAL, token.STRING_START, token.TRIPLE_STRING_START:
		return true
	}
	return false
}

// parseCase parses a case expression:
//
//	case { branches }           — ad-hoc conditionals (no match value)
//	case expr { branches }      — value matching
func (p *Parser) parseCase() (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume CASE

	var value ast.Node
	hasValue := false
	// `case` alone on its line opens ad-hoc conditionals (no match value).
	if !p.atLineEnd() && !p.atEndWord() {
		var err error
		value, err = p.parseExpr(1)
		if err != nil {
			return nil, err
		}
		hasValue = true
	}
	branches, endTrivia, err := p.parseCaseBody(tok, hasValue, "case")
	if err != nil {
		return nil, err
	}
	c := &ast.Case{Value: value, Branches: branches, Line: tok.Line, Col: tok.Col}
	for _, t := range endTrivia {
		c.AddTrailing(t)
	}
	return c, nil
}

// parseCaseBody parses the arms below a `case` header and the `end` that
// closes them; `case e end` on one line has none.
func (p *Parser) parseCaseBody(tok token.Token, hasValue bool, keyword string) ([]ast.CaseBranch, []ast.Trivia, error) {
	if p.atEmptyBody() {
		p.advance() // consume END
		return nil, nil, nil
	}
	if err := p.headerEnds("a `case`'s arms"); err != nil {
		return nil, nil, err
	}
	branches, endTrivia, err := p.parseCaseArms(hasValue, keyword)
	if err != nil {
		return nil, nil, err
	}
	if _, err := p.expectEnd(tok, "the `"+keyword+"`"); err != nil {
		return nil, nil, err
	}
	return branches, endTrivia, nil
}

// parseCaseArms parses arms, one per line, up to, not including, the `end`
// that closes them. The returned trivia is what follows the last arm, which
// belongs to the node holding the arms (there is no next arm to attach to).
func (p *Parser) parseCaseArms(hasValue bool, keyword string) ([]ast.CaseBranch, []ast.Trivia, error) {
	var branches []ast.CaseBranch
	for {
		leading := p.collectLeadingTrivia()
		if p.atEnd() || p.peek().Type == token.END {
			return branches, leading, nil
		}
		if p.strayBodyMarker() {
			continue
		}
		branch, err := p.parseCaseBranch(hasValue, keyword)
		if err != nil {
			return nil, nil, err
		}
		// Attach trivia directly to the CaseBranch itself, which embeds
		// TriviaCarrier. This keeps Pattern/Body free of formatter-specific
		// trivia that isn't semantically theirs.
		var trailing []ast.Trivia
		if branch.Body != nil {
			trailing = p.collectTrailingComment(p.lastReal().Line)
		}
		attachTrivia(&branch, leading, trailing)
		branches = append(branches, branch)
		if !p.atLineEnd() && !p.atEndWord() {
			next := p.peek()
			return nil, nil, errorAt(next.Line, next.Col, "unexpected %s after a `%s` arm: each arm stands on its own line", tokenShown(next), keyword)
		}
	}
}

// parsePatternBindingElse parses the `else` after a binding's value: its
// value on the same line (`else return 0`), or below it case arms over the
// value the pattern did not match, or a body, to `end`. The lines below
// hold arms when the first of them is `pattern ->` (or `pattern when`), as
// a case's do.
func (p *Parser) parsePatternBindingElse() (*ast.BindingElse, error) {
	elseTok := p.peek()
	p.advance() // consume ELSE
	if !p.atLineEnd() && !p.atEmptyBody() {
		node, err := p.parseInlineBranch()
		if err != nil {
			return nil, err
		}
		return &ast.BindingElse{Block: inlineBlock(elseTok, node), Line: elseTok.Line, Col: elseTok.Col}, nil
	}
	if !p.bindingElseHasArms() {
		block, err := p.parseEndBody(elseTok, "a binding's `else`")
		if err != nil {
			return nil, err
		}
		return &ast.BindingElse{Block: block, Line: elseTok.Line, Col: elseTok.Col}, nil
	}
	arms, endTrivia, err := p.parseCaseArms(true, "else")
	if err != nil {
		return nil, err
	}
	closeTok, err := p.expectEnd(elseTok, "the `else`")
	if err != nil {
		return nil, err
	}
	e := &ast.BindingElse{
		Arms:    arms,
		Line:    elseTok.Line,
		Col:     elseTok.Col,
		EndLine: closeTok.Line,
		EndCol:  closeTok.Col,
	}
	for _, t := range endTrivia {
		e.AddTrailing(t)
	}
	return e, nil
}

// bindingElseHasArms reports whether the lines below an `else` hold case
// arms: the first item is a pattern followed by `->` or `when`. It always
// rewinds.
func (p *Parser) bindingElseHasArms() bool {
	saved := p.mark()
	defer p.rewind(saved)
	for !p.atEnd() {
		switch p.peek().Type {
		case token.NEWLINE, token.COMMENT, token.BLANK_LINE:
			p.advance()
			continue
		}
		break
	}
	if p.atEnd() || !p.canStartPattern() {
		return false
	}
	if _, err := p.parseSinglePattern(); err != nil || p.atEnd() {
		return false
	}
	return p.peek().Type == token.ARROW || p.peek().Type == token.WHEN
}

// atBindingElse reports whether an `else` follows a binding's value on its
// line, or, with nextLine, starts the line after it (a plain line break, not
// a blank line), and steps to it. A pattern that always matches takes no
// `else`, so only its own line's is its: an `else` starting the next line
// after `x = f()` is an enclosing `if`'s.
func (p *Parser) atBindingElse(nextLine bool) bool {
	if !p.atEnd() && p.peek().Type == token.ELSE && p.peek().Line == p.lastReal().Line {
		return true
	}
	if !nextLine || p.atEnd() || p.peek().Type != token.NEWLINE {
		return false
	}
	if next := p.peekAt(1); next.Type == token.ELSE {
		p.advance() // consume NEWLINE
		return true
	}
	return false
}

// withBindingElse finishes a destructure statement whose value was just
// parsed. Without a following `else` the statement is node. With one, the
// statement is a PatternBinding: its pattern is re-read from start, the
// statement's first token, and the value already parsed is kept.
func (p *Parser) withBindingElse(start int, node, value ast.Node, line, col int, nextLine bool) (ast.Node, error) {
	if !p.atBindingElse(nextLine) {
		return node, nil
	}
	after := p.pos
	p.pos = start
	pattern, err := p.parseSinglePattern()
	if err != nil {
		return nil, err
	}
	if p.atEnd() || p.peek().Type != token.EQ {
		// `name: T = value else { ... }`: a name always matches.
		return nil, errorAt(p.tokens[after].Line, p.tokens[after].Col, "this pattern always matches; remove the else")
	}
	p.pos = after
	els, err := p.parsePatternBindingElse()
	if err != nil {
		return nil, err
	}
	return &ast.PatternBinding{Pattern: pattern, Value: value, Else: els, Line: line, Col: col}, nil
}

// tryParsePatternBinding parses `Pattern = value [else { ... }]` for a
// pattern none of the destructure statements spells (`Ok((w, h)) = ...`,
// `[first, ..rest] = ...`). It commits only when a pattern is followed by
// `=`, and otherwise rewinds.
func (p *Parser) tryParsePatternBinding() (ast.Node, bool, error) {
	start := p.peek()
	savedPos, savedRecoveries := p.pos, p.recoveries
	pattern, err := p.parseSinglePattern()
	if err != nil || p.atEnd() || p.peek().Type != token.EQ {
		p.pos, p.recoveries = savedPos, savedRecoveries
		return nil, false, nil
	}
	p.advance() // consume EQ
	value, err := p.parseExpr(1)
	if err != nil {
		return nil, true, err
	}
	n := &ast.PatternBinding{Pattern: pattern, Value: value, Line: start.Line, Col: start.Col}
	if p.atBindingElse(true) {
		if n.Else, err = p.parsePatternBindingElse(); err != nil {
			return nil, true, err
		}
	}
	return n, true, nil
}

// parseCaseBranch parses one arm: pattern [when guard] -> body. A body on
// the `->`'s line is one expression (or `break`, `continue`, `return`); an
// `->` that ends its line takes the lines below, up to the next line that
// starts an arm or the `end` that closes the arms (spec §8 *`case`*).
// keyword names what holds the arms (`case`, `else`) in its errors.
func (p *Parser) parseCaseBranch(hasValue bool, keyword string) (ast.CaseBranch, error) {
	line := p.peek().Line
	col := p.peek().Col
	pattern, guard, err := p.parseCaseArmHead(hasValue)
	if err != nil {
		return ast.CaseBranch{}, err
	}

	// Expect ARROW (->)
	if p.atEnd() || p.peek().Type != token.ARROW {
		return ast.CaseBranch{}, errorAt(p.peek().Line, p.peek().Col, "expected '->' in case branch")
	}
	arrow := p.peek()
	p.advance() // consume ARROW

	// A leading break/continue/return is a control-flow node: it unwinds to
	// the enclosing loop/lambda just as in statement position. The parser
	// stays permissive; the checker (analysis/iter_sensitive.go) enforces
	// that break/continue only appear inside an iteration callback.
	var body ast.Node
	if p.atLineEnd() {
		block, err := p.parseBody(arrow, "a `"+keyword+"` arm's body", stopAtArm, hasValue)
		if err != nil {
			return ast.CaseBranch{}, err
		}
		if len(block.Stmts) == 0 {
			return ast.CaseBranch{}, errorAt(arrow.Line, arrow.Col, "expected the arm's body after `->`, on its line or on the lines below")
		}
		body = singleBody(block)
	} else {
		body, err = p.parseInlineBranch()
		if err != nil {
			return ast.CaseBranch{}, err
		}
	}

	endLine, endCol := tokenEndPos(p.lastReal())
	return ast.CaseBranch{Pattern: pattern, Guard: guard, Body: body, Line: line, Col: col, EndLine: endLine, EndCol: endCol}, nil
}

// startsCaseArm reports whether the tokens at i begin a case arm: a pattern,
// an optional guard, then `->`. It always rewinds.
func (p *Parser) startsCaseArm(i int, hasValue bool) bool {
	savedPos, savedRecoveries, savedErrors := p.pos, p.recoveries, len(p.errors)
	defer func() { p.pos, p.recoveries, p.errors = savedPos, savedRecoveries, p.errors[:savedErrors] }()
	p.pos = i
	if _, _, err := p.parseCaseArmHead(hasValue); err != nil {
		return false
	}
	return !p.atEnd() && p.peek().Type == token.ARROW
}

// parseCaseArmHead parses an arm's pattern and its optional `when` guard,
// up to the `->`.
func (p *Parser) parseCaseArmHead(hasValue bool) (ast.Node, ast.Node, error) {
	patternStart := p.pos
	var pattern ast.Node
	var err error

	if hasValue {
		// Matching against a value: pattern can be literal, wildcard, or ident binding
		tok := p.peek()
		switch tok.Type {
		case token.UNDERSCORE:
			p.advance()
			pattern = &ast.WildcardPattern{Line: tok.Line, Col: tok.Col}
		case token.INT:
			p.advance()
			lit, e := intLiteral(tok)
			if e != nil {
				return nil, nil, e
			}
			pattern = lit
		case token.FLOAT:
			p.advance()
			val, e := strconv.ParseFloat(tok.Lexeme, 64)
			if e != nil {
				return nil, nil, errorAt(tok.Line, tok.Col, "invalid float %q", tok.Lexeme)
			}
			pattern = &ast.FloatLit{Value: val, Lexeme: tok.Lexeme, Line: tok.Line, Col: tok.Col}
		case token.DECIMAL:
			p.advance()
			lit, e := decimalLit(tok, "", tok.Line, tok.Col)
			if e != nil {
				return nil, nil, e
			}
			pattern = lit
		case token.CODEPOINT_LITERAL:
			p.advance()
			pattern = codepointLit(tok)
		case token.MINUS:
			pattern, err = p.parseNegativeLiteralPattern()
			if err != nil {
				return nil, nil, err
			}
		case token.STRING_LITERAL:
			p.advance()
			pattern = &ast.StringLit{Value: tok.Lexeme, Line: tok.Line, Col: tok.Col}
			p.recordSpan(pattern, p.pos-1)
			if prefixed, ok, err := p.tryParseStringPrefixPattern(pattern, tok.Line, tok.Col); err != nil {
				return nil, nil, err
			} else if ok {
				pattern = prefixed
			}
		case token.TRIPLE_STRING_LITERAL:
			p.advance()
			pattern = &ast.StringLit{Value: tok.Lexeme, Triple: true, Line: tok.Line, Col: tok.Col}
			p.recordSpan(pattern, p.pos-1)
			if prefixed, ok, err := p.tryParseStringPrefixPattern(pattern, tok.Line, tok.Col); err != nil {
				return nil, nil, err
			} else if ok {
				pattern = prefixed
			}
		case token.RAW_STRING_LITERAL:
			p.advance()
			pattern = &ast.StringLit{Value: tok.Lexeme, Raw: true, Line: tok.Line, Col: tok.Col}
			p.recordSpan(pattern, p.pos-1)
			if prefixed, ok, err := p.tryParseStringPrefixPattern(pattern, tok.Line, tok.Col); err != nil {
				return nil, nil, err
			} else if ok {
				pattern = prefixed
			}
		case token.RAW_TRIPLE_STRING_LITERAL:
			p.advance()
			pattern = &ast.StringLit{Value: tok.Lexeme, Triple: true, Raw: true, Line: tok.Line, Col: tok.Col}
			p.recordSpan(pattern, p.pos-1)
			if prefixed, ok, err := p.tryParseStringPrefixPattern(pattern, tok.Line, tok.Col); err != nil {
				return nil, nil, err
			} else if ok {
				pattern = prefixed
			}
		case token.IDENT, token.PATH:
			if p.peekAt(1).Type == token.DOT && (p.peekAt(2).Type == token.TYPE_IDENT || p.peekAt(2).Type == token.IDENT) {
				p.advance()
				typeExpr, _ := p.parseDottedPatternType(tok)
				if !p.atEnd() && p.peek().Type == token.DOT {
					return nil, nil, errorAt(tok.Line, tok.Col, "expected variant name after '.'")
				}
				if pattern, err = p.parseHeadedPattern(typeExpr, tok.Line, tok.Col); err != nil {
					return nil, nil, err
				}
			} else if tok.Type == token.PATH {
				return nil, nil, filePathAlone(tok)
			} else {
				p.advance()
				pattern = &ast.IdentPattern{Name: tok.Lexeme, Line: tok.Line, Col: tok.Col}
			}
		case token.LPAREN, token.HASH, token.PERCENT, token.LBRACKET, token.LBRACE:
			// A parenthesized pattern, a pattern starting with its shape's
			// symbol (`{...}`, `Point{...}`, `[...]`,
			// `{...}`, `[...]`) or a list `[...]`: parsed as they are
			// nested in another pattern.
			if pattern, err = p.parseSinglePatternInner(); err != nil {
				return nil, nil, err
			}
		case token.SELF:
			pat, err := p.parseSelfPattern()
			if err != nil {
				return nil, nil, err
			}
			pattern = pat
		case token.DOT:
			if p.atStructOpen(0) {
				return nil, nil, dotBraceError(tok)
			}
			// Dot-leading variant pattern: `.X`, `.X(args)`, `.X[...]`.
			// The TypeExpr carrier is a
			// *ast.DotVariantType, telling the analyzer to resolve the
			// variant against the scrutinee's enum type.
			if p.peekAt(1).Type != token.TYPE_IDENT {
				return nil, nil, errorAt(tok.Line, tok.Col, "expected variant name after '.'")
			}
			p.advance() // consume DOT
			nameTok := p.peek()
			p.advance() // consume TYPE_IDENT
			dvt := &ast.DotVariantType{Name: nameTok.Lexeme, Line: tok.Line, Col: tok.Col}
			if pattern, err = p.parseHeadedPattern(dvt, tok.Line, tok.Col); err != nil {
				return nil, nil, err
			}
		case token.TYPE_IDENT:
			p.advance()
			// A dotted name (Shape.Point, Json.Arr[...]) or a dotted type
			// name in front of the variant (Probe.Reading.Steady).
			typeExpr, _ := p.parseDottedPatternType(tok)
			if !p.atEnd() && p.peek().Type == token.DOT {
				return nil, nil, errorAt(tok.Line, tok.Col, "expected variant name after '.'")
			}
			if pattern, err = p.parseHeadedPattern(typeExpr, tok.Line, tok.Col); err != nil {
				return nil, nil, err
			}
		default:
			if tok.Problem != "" {
				return nil, nil, errorAt(tok.Line, tok.Col, "%s", tok.Problem)
			}
			if err := p.doubledComma(); err != nil {
				return nil, nil, err
			}
			if err := keywordAsName(tok, "a binding"); err != nil {
				return nil, nil, err
			}
			return nil, nil, errorAt(tok.Line, tok.Col, "unexpected %s in case pattern", tokenShown(tok))
		}
	} else {
		// Ad-hoc conditionals: _ is wildcard, otherwise parse as expression
		tok := p.peek()
		if tok.Type == token.UNDERSCORE {
			p.advance()
			pattern = &ast.WildcardPattern{Line: tok.Line, Col: tok.Col}
		} else {
			pattern, err = p.parseExpr(1)
			if err != nil {
				return nil, nil, err
			}
		}
	}
	if pattern != nil && hasValue {
		if pattern, err = p.parsePatternOr(pattern, patternStart); err != nil {
			return nil, nil, err
		}
		if pattern, err = p.parsePatternAs(pattern, patternStart); err != nil {
			return nil, nil, err
		}
	}
	if pattern != nil {
		p.recordSpan(pattern, patternStart)
	}

	// Optional guard: when <expr>
	var guard ast.Node
	if !p.atEnd() && p.peek().Type == token.WHEN {
		p.advance() // consume WHEN
		guard, err = p.parseExpr(1)
		if err != nil {
			return nil, nil, err
		}
	}
	return pattern, guard, nil
}

// parseLambda parses a lambda: `fn params -> body`. Current token must be
// the `fn`. The body is a single expression; use a block expression
// (`{ ... }`) for multi-statement bodies.
func (p *Parser) parseLambda() (ast.Node, error) {
	return p.parseLambdaStop(false)
}

// parseLambdaStop is parseLambda with the body's extent chosen. A lambda's
// body runs to the end of its expression, so `fn s -> f(s) |> g()` pipes
// inside the body. Only the lambda of a `then` stage passes stopAtPipe, which
// ends its body at the next `|>` of the enclosing pipeline.
func (p *Parser) parseLambdaStop(stopAtPipe bool) (ast.Node, error) {
	startTok := p.peek()
	p.advance() // consume FN

	var params []ast.Param
	var lc listComments

	var arrow token.Token
	// Zero-parameter form: `fn -> body`.
	if !p.atEnd() && p.peek().Type == token.ARROW {
		arrow = p.peek()
		p.advance() // consume ARROW
	} else {
		lc.open(p)
		for {
			if p.atEnd() {
				return nil, errorAt(startTok.Line, startTok.Col, "unterminated lambda parameters")
			}
			// Lambda params share the same shape-parsing as function
			// definitions — bare name, wildcard, or an irrefutable
			// destructuring pattern, with optional `: Type` and `= default`.
			// parseParamPattern routes every shape through parseSinglePattern
			// and handles the trailing annotation/default (the type parser
			// takes a function type's `(T) -> R` whole); the loop below
			// handles the `,` separators and the `->` that ends the list.
			param, err := p.parseParamPattern(true)
			if err != nil {
				return nil, err
			}
			params = append(params, param)
			lc.item(fieldComments(&params[len(params)-1].Comments))
			p.listGap(&lc)

			if p.atEnd() {
				return nil, errorAt(startTok.Line, startTok.Col, "unterminated lambda parameters (missing '->')")
			}
			if p.peek().Type == token.ARROW {
				lc.close()
				arrow = p.peek()
				p.advance() // consume ARROW
				break
			}
			if p.peek().Type == token.COMMA {
				p.advance() // consume COMMA
				p.listGap(&lc)
				continue
			}
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected ',' or '->' after lambda parameter, got %s", tokenShown(p.peek()))
		}
	}

	// An `->` that ends its line takes the lines below, to `end`; `end` on
	// its line is the empty body.
	if p.atLineEnd() || p.atEmptyBody() {
		body, err := p.parseEndBody(startTok, "a lambda's body")
		if err != nil {
			return nil, err
		}
		endLine, endCol := tokenEndPos(p.lastReal())
		return &ast.Lambda{
			Params:    params,
			Body:      body,
			Line:      startTok.Line,
			Col:       startTok.Col,
			EndLine:   endLine,
			EndCol:    endCol,
			ArrowLine: arrow.Line,
			ArrowCol:  arrow.Col,
		}, nil
	}

	// Body: a single expression, to the end of the enclosing expression, or
	// for a `then` stage to the next `|>`.
	bodyStart := p.pos
	bodyExpr, err := p.parseExprWithPipeStop(1, stopAtPipe)
	if err != nil {
		if !p.resilient {
			return nil, err
		}
		// The one expression-level recovery site. `fn x -> n + ` with the
		// operand still unwritten is the shape an editor sees mid-edit:
		// the cursor is INSIDE the lambda, so keeping
		// the enclosing statement is not enough — the lambda itself has
		// to survive or its parameters never reach a scope and `x` is
		// not offered. The delimiter is unambiguous here (a lambda body
		// runs to the end of the enclosing statement), which is why this
		// site is safe and a general expression-level recovery would not
		// be.
		errNode := p.recoverStmtInBlock(bodyStart, err)
		return &ast.Lambda{
			Params:    params,
			Body:      &ast.Block{Stmts: []ast.Node{errNode}, Line: errNode.Line, Col: startTok.Col, EndLine: errNode.EndLine, EndCol: errNode.EndCol},
			Line:      startTok.Line,
			Col:       startTok.Col,
			EndLine:   errNode.EndLine,
			EndCol:    errNode.EndCol,
			ArrowLine: arrow.Line,
			ArrowCol:  arrow.Col,
		}, nil
	}

	// Normalize body into a Block so Lambda.Body is uniformly *ast.Block.
	// The one-line body's block has no EndLine.
	body := &ast.Block{
		Stmts: []ast.Node{&ast.ExprStmt{Expr: bodyExpr, Line: bodyExpr.LineNum()}},
		Line:  bodyExpr.LineNum(),
		Col:   startTok.Col,
	}

	endLine, endCol := tokenEnd(p.tokens[p.pos-1])
	lam := &ast.Lambda{
		Params:    params,
		Body:      body,
		Line:      startTok.Line,
		Col:       startTok.Col,
		EndLine:   endLine,
		EndCol:    endCol,
		ArrowLine: arrow.Line,
		ArrowCol:  arrow.Col,
	}
	return lam, nil
}

// parseUpdateSpread parses the spread that opens an update literal,
// `{..base, ...}` or `{..base, ...}`, from its `..` through the separators
// after it. opening is the trivia after the literal's `{`; the comments in
// it go above the spread, and the opening trivia answered is what is left
// to lead the first field or entry.
func (p *Parser) parseUpdateSpread(opening []ast.Trivia) (updateSpread, []ast.Trivia, error) {
	spreadTok := p.peek()
	headStart := p.pos + 1
	p.advance() // consume DOTDOT
	// A comment between `..` and the head, or ending the spread's
	// line, goes after the spread's comma: the first ends that line
	// (the head's ItemComments.Trailing), the rest go on lines of their
	// own below it.
	sameAfterDots, ownAfterDots := p.listBoundaryComments()
	afterDots := append(sameAfterDots, ownAfterDots...)
	var head ast.Node
	if p.bareSpreadEnds(token.RBRACE) || p.fieldAhead() {
		// `{.., city: "NYC"}`: no head. The value already at the
		// field or key this literal is written at is the base. A field
		// right after the `..` (`{.. city: "NYC"}`) is a bare spread
		// missing its comma, which the caller reports, since no head
		// is followed by a `:`.
		head = &ast.CurrentValue{Line: spreadTok.Line, Col: spreadTok.Col}
	} else {
		p.skipNewlines()
		var err error
		head, err = p.parseExpr(1)
		if err != nil {
			return updateSpread{}, nil, err
		}
	}
	headEnd := p.pos
	// Comments between `{` and `..` stay above the spread, the first
	// element, rather than moving below it to the first field.
	if before := commentsOnly(opening); len(before) > 0 {
		if c := nodeComments(head)(); c != nil {
			c.Before = append(before, c.Before...)
			opening = nil
		}
	}
	var spreadField ast.StructFieldVal
	if _, err := p.structLitFieldEnd(&spreadField); err != nil {
		return updateSpread{}, nil, err
	}
	sp := updateSpread{
		head:      head,
		line:      spreadTok.Line,
		col:       spreadTok.Col,
		separated: p.commaSince(headEnd),
		label:     p.spreadLabel(headStart, headEnd),
	}
	if comments := append(afterDots, spreadField.Trailing...); len(comments) > 0 {
		if c := nodeComments(head)(); c != nil {
			c.Trailing = append(c.Trailing, comments[0])
			c.After = append(c.After, comments[1:]...)
		}
	}
	return sp, opening, nil
}

// updateSpread is the spread that opens an update literal: its head (an
// *ast.CurrentValue for a bare `..`), the `..`'s position, whether a comma
// follows it, and how the error for a missing one names it.
type updateSpread struct {
	head      ast.Node
	line, col int
	separated bool
	label     string
}

// missingComma is the error at the field or entry at, which follows the
// spread with no comma between them.
func (sp updateSpread) missingComma(at token.Token) error {
	return errorAt(at.Line, at.Col, "expected `,` or `}` after %s", sp.label)
}

// nextPastTrivia answers the first token at or after the cursor that is not
// a line break, comment or blank line, without consuming anything.
func (p *Parser) nextPastTrivia() (token.Token, bool) {
	for i := p.pos; i < len(p.tokens); i++ {
		switch p.tokens[i].Type {
		case token.NEWLINE, token.COMMENT, token.BLANK_LINE, token.SEMICOLON:
			continue
		case token.EOF:
			return token.Token{}, false
		}
		return p.tokens[i], true
	}
	return token.Token{}, false
}

// fieldAhead reports whether the next tokens past line breaks and comments
// are a field name and its `:`.
func (p *Parser) fieldAhead() bool {
	for i := p.pos; i+1 < len(p.tokens); i++ {
		switch p.tokens[i].Type {
		case token.NEWLINE, token.COMMENT, token.BLANK_LINE, token.SEMICOLON:
			continue
		}
		return p.tokens[i].Type == token.IDENT && p.tokens[i+1].Type == token.COLON
	}
	return false
}

// spreadLabel names a spread whose head is the tokens from index from up to
// to: "`..base`" for a name or a field path, "`..`" for a bare spread, and
// "the spread" for any other head.
func (p *Parser) spreadLabel(from, to int) string {
	var b strings.Builder
	b.WriteString("..")
	for i := from; i < to && i < len(p.tokens); i++ {
		switch p.tokens[i].Type {
		case token.IDENT, token.TYPE_IDENT, token.DOT:
			b.WriteString(p.tokens[i].Lexeme)
		case token.NEWLINE, token.COMMENT, token.BLANK_LINE, token.SEMICOLON:
		default:
			return "the spread"
		}
	}
	return "`" + b.String() + "`"
}

// parseAnonStructLit parses a struct literal with no type name,
// `{field: value, ...}`, after its `{`; openTok is the `#`. opening is
// the trivia after the `{`, which the caller has consumed; it leads the
// first field, or is the literal's EndTrivia when it has none.
func (p *Parser) parseAnonStructLit(openTok token.Token, opening []ast.Trivia) (ast.Node, error) {
	var fields []ast.StructFieldVal
	var endTrivia []ast.Trivia
	var spread ast.Node
	spreadLine, spreadCol := 0, 0
	// Struct update by spread: `{..base, field: value}`. This mirrors the
	// list literal's spread (parseListLit, above): a bare `..` at element
	// position is unambiguous against the infix range operator, because
	// the infix form requires a left operand that would already have been
	// consumed by the enclosing parseExpr.
	//
	// THE POSITION RULE DIFFERS FROM A COLLECTION'S, on purpose. A list,
	// vector, set or map literal takes spreads anywhere, since joining
	// collections is what its spreads do. Order in a record update is pure
	// notation, and base-then-overrides is the only order under which "a
	// later field wins" is true. Hence one spread, written FIRST.
	separated := true
	var sp updateSpread
	if !p.atEnd() && p.peek().Type == token.DOTDOT {
		var err error
		sp, opening, err = p.parseUpdateSpread(opening)
		if err != nil {
			return nil, err
		}
		spread, spreadLine, spreadCol, separated = sp.head, sp.line, sp.col, sp.separated
	}
	for !p.atEnd() && p.peek().Type != token.RBRACE {
		// Collect trivia before the next field. `}` follows → EndTrivia;
		// another field → LeadingComments on the next StructFieldVal.
		var leading []ast.Trivia
		t := p.peek().Type
		if t == token.COMMENT || t == token.BLANK_LINE {
			leading = p.collectEndOfBodyTrivia()
			if !p.atEnd() && p.peek().Type == token.RBRACE {
				endTrivia = leading
				break
			}
		}
		// A `..` reached HERE is either a second spread (`{..a, ..b}`) or
		// a spread after a field (`{a: 1, ..b}`). One message for both,
		// the way parseListLit gives one message for `[1, ..xs, 2]` and
		// `[1, ..xs, ..ys]`.
		if p.peek().Type == token.DOTDOT {
			return nil, errorAt(p.peek().Line, p.peek().Col, "struct spread `..` must be the first element")
		}
		// The spread and each field are followed by a comma before the
		// next field; a line break alone does not separate them.
		if !separated && p.peek().Type == token.IDENT {
			if len(fields) == 0 {
				return nil, sp.missingComma(p.peek())
			}
			return nil, missingFieldComma(p.peek(), fields[len(fields)-1].Name)
		}
		if p.peek().Type != token.IDENT {
			if err := p.doubledComma(); err != nil {
				return nil, err
			}
			if err := keywordAsName(p.peek(), "a field"); err != nil {
				return nil, err
			}
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected field name in struct literal")
		}
		fieldTok := p.peek()
		fieldName := fieldTok.Lexeme
		p.advance()
		// A field's name is followed by its `:`; `name:` alone is
		// `name: name`.
		pun, err := p.fieldColon(fieldTok, "")
		if err != nil {
			return nil, err
		}
		if !pun {
			p.advance() // consume COLON
		}
		var val ast.Node = &ast.Ident{Name: fieldName, Line: fieldTok.Line, Col: fieldTok.Col}
		if !pun && !p.punColonEnds(token.RBRACE) {
			if val, err = p.parseExpr(1); err != nil {
				return nil, err
			}
		}
		fields = append(fields, ast.StructFieldVal{Name: fieldName, Value: val, LeadingComments: leading, Line: fieldTok.Line, Col: fieldTok.Col})
		if separated, err = p.structLitFieldEnd(&fields[len(fields)-1]); err != nil {
			return nil, err
		}
	}
	if p.atEnd() || p.peek().Type != token.RBRACE {
		return nil, errorAt(openTok.Line, openTok.Col, "expected '}' to close struct literal")
	}
	p.advance() // consume RBRACE
	if len(opening) > 0 {
		if len(fields) > 0 {
			fields[0].LeadingComments = append(opening, fields[0].LeadingComments...)
		} else {
			endTrivia = append(opening, endTrivia...)
		}
	}
	if len(fields) == 0 && spread == nil {
		return nil, errorAt(openTok.Line, openTok.Col, "%s", emptyAnonStructMessage)
	}
	return &ast.StructLit{
		TypeName:   nil,
		Fields:     fields,
		Spread:     spread,
		SpreadLine: spreadLine,
		SpreadCol:  spreadCol,
		EndTrivia:  endTrivia,
		Line:       openTok.Line,
		Col:        openTok.Col,
	}, nil
}

// parseFuncDef parses a function definition: fn name(params) [-> ReturnType],
// its body on the lines below and `end`.
func (p *Parser) parseFuncDef(public bool, allowImplQualifier bool) (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume FN

	name, nameTok, implIface, sourceQualified, err := p.parseFunctionHeaderName(tok, "fn", allowImplQualifier)
	if err != nil {
		return nil, err
	}

	// Optional type parameters: <T, U>
	typeParams, err := p.parseTypeParams()
	if err != nil {
		return nil, err
	}

	// Expect LPAREN
	if p.atEnd() || p.peek().Type != token.LPAREN {
		return nil, errorAt(tok.Line, tok.Col, "expected '(' after function name")
	}
	p.advance() // consume LPAREN

	// Parse parameters. App fields are read explicitly in the body as
	// `AppEnv.field`; they are not part of the parameter list.
	params, paramsEnd, err := p.parseFuncParamList(tok)
	if err != nil {
		return nil, err
	}

	// Expect RPAREN
	if p.atEnd() || p.peek().Type != token.RPAREN {
		return nil, errorAt(tok.Line, tok.Col, "expected ')' after parameters")
	}
	p.advance() // consume RPAREN

	// Optional return type annotation: -> Type.
	var returnTypeExpr ast.TypeExpr
	if !p.atEnd() && p.peek().Type == token.ARROW {
		p.advance() // consume ARROW
		rt, err := p.parseTypeAnnotation()
		if err != nil {
			return nil, err
		}
		returnTypeExpr = rt
	}

	whereClauses, err := p.parseOptionalWhereClauseAfterHeader()
	if err != nil {
		return nil, err
	}
	afterHeader := p.pos
	p.skipSignatureSeparators()
	if !p.atEnd() && p.peekIsContextual("go") {
		if next := p.peekAt(1); next.Type != token.IDENT || next.Line != p.peek().Line {
			return nil, errorAt(p.peek().Line, p.peek().Col, "a function has no `go { ... }` body; bind a Go function with `go alias.Symbol`, where a `gopkg` declaration introduces `alias`")
		}
		{
			foreignAlias, foreignName, aliasTok, goNameTok, err := p.parseGoSelectorBinding()
			if err != nil {
				return nil, err
			}
			return &ast.ExternFunc{
				Name:                     name,
				Public:                   public,
				TypeParams:               typeParams,
				Params:                   params,
				ParamsEndTrivia:          paramsEnd,
				ReturnTypeExpr:           returnTypeExpr,
				WhereClauses:             whereClauses,
				ImplIface:                implIface,
				ImplIfaceSourceQualified: sourceQualified,
				Line:                     nameTok.Line,
				Col:                      nameTok.Col,
				ForeignAlias:             foreignAlias,
				ForeignName:              foreignName,
				ForeignAliasLine:         aliasTok.Line,
				ForeignAliasCol:          aliasTok.Col,
				ForeignNameLine:          goNameTok.Line,
				ForeignNameCol:           goNameTok.Col,
			}, nil
		}
	}
	p.pos = afterHeader
	if !p.atLineEnd() && p.peekIsContextual("from") {
		return nil, errorAt(p.peek().Line, p.peek().Col, "Go-backed functions use `go package.Symbol` bindings")
	}

	body, err := p.parseEndBody(tok, "a function's body")
	if err != nil {
		return nil, err
	}

	return &ast.FuncDef{
		Name:                     name,
		Public:                   public,
		TypeParams:               typeParams,
		Params:                   params,
		ParamsEndTrivia:          paramsEnd,
		ReturnTypeExpr:           returnTypeExpr,
		WhereClauses:             whereClauses,
		Body:                     body,
		ImplIface:                implIface,
		ImplIfaceSourceQualified: sourceQualified,
		Line:                     tok.Line,
		Col:                      nameTok.Col,
		FnCol:                    tok.Col,
	}, nil
}

func (p *Parser) parseGoPackageDecl() (ast.Node, error) {
	goPkgTok := p.peek()
	p.advance() // consume contextual `gopkg`

	if p.atEnd() || p.peek().Type != token.STRING_LITERAL {
		return nil, errorAt(goPkgTok.Line, goPkgTok.Col, "expected Go import path string after `gopkg`")
	}
	if p.blockDepth > 0 {
		// The `go` bindings that use a handle are top-level, so a handle
		// declared in a body could serve none of them.
		p.softError(ParseError{Line: goPkgTok.Line, Col: goPkgTok.Col, Message: "a `gopkg` declaration belongs at the top level of a file, beside the `go` bindings that use it; it cannot appear inside a body"})
	}
	pathTok := p.peek()
	importPath := pathTok.Lexeme
	p.advance()

	alias := ""
	aliasLine, aliasCol := 0, 0
	if !p.atEnd() && p.peek().Type == token.AS {
		p.advance() // consume AS
		if p.atEnd() || (p.peek().Type != token.IDENT && p.peek().Type != token.UNDERSCORE) {
			return nil, errorAt(goPkgTok.Line, goPkgTok.Col, "expected Go package alias after `as`")
		}
		aliasTok := p.peek()
		alias = aliasTok.Lexeme
		aliasLine = aliasTok.Line
		aliasCol = aliasTok.Col
		p.advance()
	}

	pathCol := pathTok.Col + 1
	if alias == "" {
		alias = inferredGoImportAlias(importPath)
		aliasLine = pathTok.Line
		aliasCol = pathCol
	}

	return &ast.ExternPackage{
		ImportPath:     importPath,
		ImportPathLine: pathTok.Line,
		ImportPathCol:  pathCol,
		Alias:          alias,
		Line:           goPkgTok.Line,
		Col:            goPkgTok.Col,
		AliasLine:      aliasLine,
		AliasCol:       aliasCol,
	}, nil
}

func (p *Parser) parseGoSelectorBinding() (string, string, token.Token, token.Token, error) {
	goTok := p.peek()
	p.advance() // consume contextual `go`

	if p.atEnd() || (p.peek().Type != token.IDENT && p.peek().Type != token.UNDERSCORE) {
		return "", "", token.Token{}, token.Token{}, errorAt(goTok.Line, goTok.Col, "expected Go package alias after `go`")
	}
	aliasTok := p.peek()
	p.advance()
	if p.atEnd() || p.peek().Type != token.DOT {
		return "", "", token.Token{}, token.Token{}, errorAt(aliasTok.Line, aliasTok.Col, "expected '.' after Go package alias")
	}
	p.advance()
	if p.atEnd() || (p.peek().Type != token.IDENT && p.peek().Type != token.TYPE_IDENT) {
		return "", "", token.Token{}, token.Token{}, errorAt(aliasTok.Line, aliasTok.Col, "expected Go symbol name after '.'")
	}
	nameTok := p.peek()
	p.advance()
	return aliasTok.Lexeme, nameTok.Lexeme, aliasTok, nameTok, nil
}

func (p *Parser) parseFunctionHeaderName(tok token.Token, keyword string, allowImplQualifier bool) (string, token.Token, ast.TypeExpr, bool, error) {
	if p.atEnd() || (p.peek().Type != token.IDENT && p.peek().Type != token.TYPE_IDENT) {
		if !p.atEnd() && p.peekAt(1).Type == token.LPAREN {
			if err := keywordAsName(p.peek(), "a function"); err != nil {
				return "", token.Token{}, nil, false, err
			}
		}
		return "", token.Token{}, nil, false, errorAt(tok.Line, tok.Col, "expected function name after '%s'", keyword)
	}
	segments := []token.Token{p.peek()}
	p.advance()
	for p.peek().Type == token.DOT {
		p.advance() // consume `.`
		if p.atEnd() || (p.peek().Type != token.IDENT && p.peek().Type != token.TYPE_IDENT) {
			return "", token.Token{}, nil, false, errorAt(tok.Line, tok.Col, "expected name after '.' in %s header", keyword)
		}
		segments = append(segments, p.peek())
		p.advance()
	}
	if len(segments) == 1 {
		return segments[0].Lexeme, segments[0], nil, false, nil
	}
	methodTok := segments[len(segments)-1]
	if !allowImplQualifier {
		return "", token.Token{}, nil, false, errorAt(methodTok.Line, methodTok.Col, "qualified implementation function names are not used in source; inside an `impl ... for` block, write plain `%s %s` because the block header already names the interface", keyword, methodTok.Lexeme)
	}
	if len(segments) > 3 {
		return "", token.Token{}, nil, false, errorAt(segments[0].Line, segments[0].Col, "implementation method qualifier must be an interface type name")
	}
	iface, err := functionImplQualifierType(segments[:len(segments)-1])
	if err != nil {
		return "", token.Token{}, nil, false, err
	}
	return methodTok.Lexeme, methodTok, iface, true, nil
}

func functionImplQualifierType(parts []token.Token) (ast.TypeExpr, error) {
	if len(parts) == 0 {
		return nil, fmt.Errorf("internal: empty implementation method qualifier")
	}
	last := parts[len(parts)-1]
	if last.Type != token.TYPE_IDENT {
		return nil, errorAt(last.Line, last.Col, "implementation method qualifier must end in an interface type name")
	}
	member := &ast.SimpleType{Name: last.Lexeme, Line: last.Line, Col: last.Col}
	if len(parts) == 1 {
		return member, nil
	}
	module := parts[0]
	return &ast.QualifiedType{
		Module:     module.Lexeme,
		ModuleLine: module.Line,
		ModuleCol:  module.Col,
		Member:     member,
	}, nil
}

// parseFuncParamList parses a function's parameter list (between LPAREN and
// RPAREN; this routine assumes the LPAREN has been consumed and stops before
// the RPAREN). The list may be empty.
//
// Grammar:
//
//	params := param (',' param)* ','?
//	param  := pattern (':' type-annotation)? ('=' expr)? | type-annotation
//
// App fields are read explicitly in the body as `AppEnv.field`.
func (p *Parser) parseFuncParamList(tok token.Token) ([]ast.Param, []ast.Trivia, error) {
	return p.parseParamSection(tok)
}

// parseParamPattern parses one parameter — bare name, wildcard, or an
// irrefutable destructuring pattern — followed by an optional `: Type`
// annotation and an optional `= default`. Shared by both the function-
// definition param loop (parseParamSection) and the lambda param loop.
//
// Strategy: defer all shape parsing to parseSinglePattern, which already
// handles every pattern form (wildcard, tuple, distinct/enum, typed/anon
// struct, map, list, literals). Trivial patterns collapse to the plain
// `Param{Name}` representation so plain params (`x`, `_`) keep today's AST
// shape, and a type alone (`Request`, or a type no pattern is spelled as,
// `Vector<Int>`, typeOnlyParam) is a TypeOnly parameter of that type;
// everything else is carried in Destructure. The parser deliberately
// accepts refutable shapes too (map/list/literal/multi-variant) — the checker
// is the refutability gatekeeper, not the parser.
//
// A lambda's parameter (lambda set) is followed by the lambda's own `->`, so
// an annotation in parentheses before it reads two ways: `fn f: (Int) -> Int
// -> body` takes a function, and `fn p: (Int, Int) -> body` a tuple. It is a
// function type when what follows that type ends a parameter (`,`, `->` or
// `=`), and otherwise the parenthesized type alone.
func (p *Parser) parseParamPattern(lambda bool) (ast.Param, error) {
	if tok := p.peek(); tok.Type != token.SELF {
		if err := keywordAsName(tok, "a parameter"); err != nil {
			return ast.Param{}, err
		}
	}
	if te, ok := p.typeOnlyParam(lambda); ok {
		line, col := typeExprStart(te)
		return ast.Param{Name: "_", TypeAnnotation: te, TypeOnly: true, Line: line, Col: col}, nil
	}
	pat, err := p.parseSinglePattern()
	if err != nil {
		return ast.Param{}, err
	}

	var param ast.Param
	switch pp := pat.(type) {
	case *ast.IdentPattern:
		param = ast.Param{Name: pp.Name, Line: pp.Line, Col: pp.Col}
		// A comment in the name's parentheses, `( // why` then `x)`,
		// is the parameter's: the name keeps no node.
		param.Comments.Before = pp.DanglingBefore
		param.Comments.After = pp.DanglingAfter
	case *ast.WildcardPattern:
		param = ast.Param{Name: "_", Line: pp.Line, Col: pp.Col}
		param.Comments.Before = pp.DanglingBefore
		param.Comments.After = pp.DanglingAfter
	case *ast.EnumPattern:
		if head, ok := pp.Variant.(*ast.SimpleType); ok && pp.Payload == nil && pp.Binding == "" &&
			(p.atEnd() || p.peek().Type != token.COLON) {
			// `fn stats(Request)`: a head with nothing after it names the
			// parameter's type and binds nothing. The checker reports a head
			// that names a variant rather than a type
			// (analysis.typeOnlyParamError).
			param = ast.Param{Name: "_", TypeAnnotation: head, TypeOnly: true, Line: pp.Line, Col: pp.Col}
			param.Comments.Before = pp.DanglingBefore
			param.Comments.After = pp.DanglingAfter
			break
		}
		param = destructuringParam(pat)
	default:
		param = destructuringParam(pat)
	}

	// Optional type annotation: : Type
	if !p.atEnd() && p.peek().Type == token.COLON {
		p.advance() // consume COLON
		start := p.pos
		typeExpr, err := p.parseTypeAnnotation()
		if lambda && p.tokens[start].Type == token.LPAREN && !p.endsLambdaParam(typeExpr, err) {
			after := p.pos
			p.pos = start
			p.parenTypeNoArrow = true
			retry, retryErr := p.parseTypeAnnotation()
			p.parenTypeNoArrow = false
			if retryErr == nil && p.nextPastBreaks() == token.ARROW {
				typeExpr, err = retry, nil
			} else {
				p.pos = after
			}
		}
		if err != nil {
			return ast.Param{}, err
		}
		param.TypeAnnotation = typeExpr
	}

	// Optional default value: = expr
	if !p.atEnd() && p.peek().Type == token.EQ {
		p.advance() // consume EQ
		def, err := p.parseExpr(1)
		if err != nil {
			return ast.Param{}, err
		}
		param.Default = def
		// Dot-shorthand in a param default resolves against the param's own type
		// annotation — `name: E = .V` is exactly `E.V`, since the annotation IS
		// the expected type. Stamp the dot-variant's ResolvedEnum from the
		// annotation's base name here, at parse time, rather than leaving it to
		// the analyzer: imported modules are re-parsed for evaluation and that
		// re-parse discards the analyzer's stamp, so a parse-time resolution is
		// the one that survives. The `.V` node is kept (so the formatter
		// preserves the shorthand, like every other dot-variant site); only its
		// ResolvedEnum is filled. Covers the bare form (`.V`) and the payload
		// form (`.V(x)`, a Call wrapping the DotVariant).
		if enumName := paramAnnotationBaseName(param.TypeAnnotation); enumName != "" {
			stampParamDefaultEnum(param.Default, enumName)
		}
	}

	return param, nil
}

// typeOnlyParam reads a parameter written as its type alone in a form no
// pattern is spelled as: a generic type (`Vector<Int>`, `http.Box<Int>`), a
// module-qualified type (`http.Request`), a function type (`(Int) -> Int`),
// a tuple type (`(Int, String)`), an anonymous struct type (`{x: Int}`) or
// a conjunction. It reads the type and keeps it when the parameter ends
// right after it, at `,` or `)`, or a lambda's `->`; otherwise it reads
// nothing and the parameter is a pattern.
//
// A type name alone (`Request`) and a dotted name (`Shape.Circle`,
// `geo.Shape.Circle`) are left to the pattern reading, which makes the
// first a TypeOnly parameter itself and the others a variant's pattern. In a
// lambda a `(` type stops before an `->`, so `fn (A) -> B` stays a lambda
// taking an `A` whose body is `B`, and a function type alone is no lambda
// parameter.
func (p *Parser) typeOnlyParam(lambda bool) (ast.TypeExpr, bool) {
	if p.atEnd() {
		return nil, false
	}
	first := p.peek()
	switch first.Type {
	case token.TYPE_IDENT, token.LPAREN, token.LBRACE:
	case token.IDENT, token.PATH:
		if p.peekAt(1).Type != token.DOT {
			return nil, false
		}
	default:
		return nil, false
	}
	start := p.pos
	if lambda && first.Type == token.LPAREN {
		p.parenTypeNoArrow = true
	}
	te, err := p.parseTypeAnnotation()
	p.parenTypeNoArrow = false
	if err == nil && typeOnlyForm(te, first) {
		switch p.nextPastBreaks() {
		case token.COMMA:
			return te, true
		case token.RPAREN:
			if !lambda {
				return te, true
			}
		case token.ARROW:
			if lambda {
				return te, true
			}
		}
	}
	p.pos = start
	return nil, false
}

// typeOnlyForm reports whether te, read from a parameter starting at first,
// is a type no parameter pattern is spelled as (typeOnlyParam). A name
// that starts lowercase is a binding, not a type, so `(a, b)` is a tuple
// pattern.
func typeOnlyForm(te ast.TypeExpr, first token.Token) bool {
	named := true
	ast.Inspect(te, func(n ast.Node) bool {
		var name string
		switch t := n.(type) {
		case *ast.SimpleType:
			name = t.Name
		case *ast.GenericType:
			name = t.Name
		default:
			return named
		}
		if r, _ := utf8.DecodeRuneInString(name); !unicode.IsUpper(r) {
			named = false
		}
		return named
	})
	if !named {
		return false
	}
	switch t := te.(type) {
	case *ast.SimpleType, *ast.SelfType:
		return false
	case *ast.QualifiedType:
		if _, generic := t.Member.(*ast.GenericType); generic {
			return true
		}
		// `Shape.Circle` and `geo.Shape.Circle` read as a variant's pattern.
		member, _ := t.Member.(*ast.SimpleType)
		return first.Type != token.TYPE_IDENT && member != nil && !strings.Contains(member.Name, ".")
	}
	return true
}

// endsLambdaParam reports whether a lambda parameter's annotation, just
// parsed as te with err, stands as read: anything but a function type read
// from parentheses, or one that the end of a parameter follows
// (parseParamPattern).
func (p *Parser) endsLambdaParam(te ast.TypeExpr, err error) bool {
	if err == nil {
		ft, ok := te.(*ast.FuncType)
		if !ok || ft.Return == nil {
			return true
		}
		switch p.nextPastBreaks() {
		case token.COMMA, token.ARROW, token.EQ:
			return true
		}
	}
	return false
}

// nextPastBreaks is the type of the next token past line breaks and
// comments, which a lambda's parameter list steps over (listGap), or EOF.
func (p *Parser) nextPastBreaks() token.TokenType {
	for i := p.pos; i < len(p.tokens); i++ {
		switch t := p.tokens[i].Type; t {
		case token.NEWLINE, token.SEMICOLON, token.BLANK_LINE, token.COMMENT:
			continue
		default:
			return t
		}
	}
	return token.EOF
}

// destructuringParam is a parameter written as a destructuring pattern. The
// synthetic Name is the slot the argument value lands in before the
// pattern's inner names are bound (Param.Destructure is read keyed by this
// Name); it must be unique within the param list and never collide with a
// real name, hence the `__destr_` prefix.
func destructuringParam(pat ast.Node) ast.Param {
	return ast.Param{
		Name:        fmt.Sprintf("__destr_%d_%d", pat.LineNum(), patternCol(pat)),
		Destructure: pat,
		Line:        pat.LineNum(),
		Col:         patternCol(pat),
	}
}

// paramAnnotationBaseName returns the base type name of a param annotation when
// it's a plain or generic named type (`Direction`, `Maybe<T>`), the forms a
// dot-shorthand default can resolve against. Returns "" for other type shapes
// (function, tuple, anon-struct, module-qualified), where a dot-variant default
// has no single in-scope enum name to stamp.
func paramAnnotationBaseName(te ast.TypeExpr) string {
	switch t := te.(type) {
	case *ast.SimpleType:
		return t.Name
	case *ast.GenericType:
		return t.Name
	}
	return ""
}

// stampParamDefaultEnum fills the ResolvedEnum of a dot-variant param default
// (bare `.V` or payload `.V(x)`) from the param's annotation enum name, when
// not already set.
func stampParamDefaultEnum(def ast.Node, enumName string) {
	switch n := def.(type) {
	case *ast.DotVariant:
		if n.ResolvedEnum == "" {
			n.ResolvedEnum = enumName
		}
	case *ast.Call:
		if dv, ok := n.Func.(*ast.DotVariant); ok && dv.ResolvedEnum == "" {
			dv.ResolvedEnum = enumName
		}
	// Literal-attach forms — `.V{...}`, `.V[...]`, `.V{k => v}`. These
	// carry the variant name in a TypeName slot as a DotVariantType
	// rather than as a DotVariant expression, so stamping the node
	// itself reaches nothing. Left unstamped, the default parses and
	// analyses clean but constructs against no enum at all.
	case *ast.StructLit:
		stampDotVariantType(n.TypeName, enumName)
	case *ast.ListLit:
		stampDotVariantType(n.TypeName, enumName)
	case *ast.MapLit:
		stampDotVariantType(n.TypeName, enumName)
	}
}

func stampDotVariantType(te ast.TypeExpr, enumName string) {
	if dvt, ok := te.(*ast.DotVariantType); ok && dvt.ResolvedEnum == "" {
		dvt.ResolvedEnum = enumName
	}
}

// patternCol returns the column of a pattern node, for synthesizing the
// destructure slot name. Pattern nodes don't share a Col accessor interface,
// so switch on the concrete shapes parseSinglePattern can return. (The analyzer
// has a sibling, analysis.patternColOf, used for diagnostic positions; they
// differ only in the unmatched-node fallback — LineNum here, 0 there.)
func patternCol(n ast.Node) int {
	switch p := n.(type) {
	case *ast.TuplePattern:
		return p.Col
	case *ast.StructPattern:
		return p.Col
	case *ast.EnumPattern:
		return p.Col
	case *ast.MapPattern:
		return p.Col
	case *ast.ListPattern:
		return p.Col
	case *ast.AsPattern:
		return p.Col
	case *ast.OrPattern:
		return p.Col
	}
	return n.LineNum()
}

// parseParamSection parses a comma-separated section of function parameters,
// stopping at RPAREN. May be empty. Encountering a BAR mid-list emits a
// helpful error pointing at active app field reads.
func (p *Parser) parseParamSection(tok token.Token) (params []ast.Param, end []ast.Trivia, err error) {
	var lc listComments
	p.listGap(&lc)

	// Empty list: caller is sitting on RPAREN right away. Its comments are
	// the list's end trivia.
	if !p.atEnd() && p.peek().Type == token.RPAREN {
		return nil, lc.end(), nil
	}
	defer lc.close()
	if !p.atEnd() && p.peek().Type == token.BAR {
		return nil, nil, errorAt(p.peek().Line, p.peek().Col, "'|' separator in function params is not supported; read app fields as `AppEnv.field` in the body")
	}

	for {
		if p.atEnd() {
			return nil, nil, errorAt(p.peek().Line, p.peek().Col, "expected parameter")
		}
		param, err := p.parseParamPattern(false)
		if err != nil {
			return nil, nil, err
		}

		params = append(params, param)
		lc.item(fieldComments(&params[len(params)-1].Comments))
		p.listGap(&lc)

		if p.atEnd() {
			break
		}
		switch p.peek().Type {
		case token.COMMA:
			p.advance() // consume COMMA
			p.listGap(&lc)
			// Allow trailing comma: COMMA followed by RPAREN closes the section.
			if !p.atEnd() && p.peek().Type == token.RPAREN {
				return params, nil, nil
			}
			if !p.atEnd() && p.peek().Type == token.BAR {
				return nil, nil, errorAt(p.peek().Line, p.peek().Col, "'|' separator in function params is not supported; read app fields as `AppEnv.field` in the body")
			}
			continue
		case token.BAR:
			return nil, nil, errorAt(p.peek().Line, p.peek().Col, "'|' separator in function params is not supported; read app fields as `AppEnv.field` in the body")
		}
		break
	}

	_ = tok
	return params, nil, nil
}

// isTurbofishCallable reports whether `left` is a syntactic form that can
// carry explicit type arguments before a call: a bare name (`f`), a module/
// field path (`mod.f`), or a PascalCase identifier (`Static`, `Some`, struct
// constructor names). Other expressions never take a turbofish.
//
// TypeIdent is included so bare variant constructors and struct names can
// turbofish: `Static<Int>("hi")`, `Some<Int>(42)`. The trailing-`(` requirement
// in tryParseTurbofish gates this — `Static<Int> something_else` rolls back to
// comparison parsing — and the residual ambiguity (`expr < Type > (args)` as a
// chained Bool comparison) is virtually never a valid value-level construct.
func isTurbofishCallable(left ast.Node) bool {
	switch left.(type) {
	case *ast.Ident, *ast.FieldAccess, *ast.TypeIdent:
		return true
	}
	return false
}

// postfixBangAllowed reports whether a `!` right after prev can be the
// postfix unwrap: prev ends an operand. After an operator or an opening
// bracket a `!` is the prefix `!` parsePrefix rejects.
func postfixBangAllowed(prev token.Token) bool {
	switch prev.Type {
	case token.IDENT, token.TYPE_IDENT, token.RPAREN, token.RBRACKET, token.RBRACE, token.END, token.BANG, token.QUESTION,
		token.INT, token.FLOAT, token.DECIMAL, token.CODEPOINT_LITERAL, token.PLACEHOLDER,
		token.STRING, token.STRING_LITERAL, token.STRING_END,
		token.TRIPLE_STRING_LITERAL, token.TRIPLE_STRING_END,
		token.RAW_STRING_LITERAL, token.RAW_TRIPLE_STRING_LITERAL,
		token.TAGGED_STRING_LITERAL, token.TAGGED_TRIPLE_STRING_LITERAL,
		token.RAW_TAGGED_STRING_LITERAL, token.RAW_TAGGED_TRIPLE_STRING_LITERAL:
		return true
	}
	return false
}

// tryParseTurbofish speculatively parses a turbofish type-argument list
// `<Type, ...>` that is immediately followed by `(`. The current token must be
// `<`. On success it consumes through the closing `>` (leaving `(` current) and
// returns the type args; on any failure — the list doesn't parse as types, or
// isn't followed by a call — it restores the position and returns false, so the
// `<` falls through to the comparison operator.
func (p *Parser) tryParseTurbofish() ([]ast.TypeExpr, bool) {
	saved := p.pos
	p.advance() // consume <
	var typeArgs []ast.TypeExpr
	var lc listComments
	lc.open(p)
	for {
		ta, err := p.parseTypeAnnotation()
		if err != nil {
			p.pos = saved
			return nil, false
		}
		lc.item(nodeComments(ta))
		typeArgs = append(typeArgs, ta)
		p.listAfter(&lc)
		if p.atEnd() || p.peek().Type != token.COMMA {
			break
		}
		p.advance() // consume COMMA
		p.listAfter(&lc)
	}
	lc.close()
	p.skipBreaksBefore(token.GT)
	if p.atEnd() || p.peek().Type != token.GT {
		p.pos = saved
		return nil, false
	}
	p.advance() // consume >
	// Commit only when the type-arg list is immediately followed by a call.
	if p.atEnd() || p.peek().Type != token.LPAREN {
		p.pos = saved
		return nil, false
	}
	return typeArgs, true
}

// parseTypeParams optionally parses <T, U, ...> type parameter list.
// Returns nil if no '<' follows. Used after definition names.
func (p *Parser) parseTypeParams() ([]ast.TypeParam, error) {
	if p.atEnd() || p.peek().Type != token.LT {
		return nil, nil
	}
	p.advance() // consume <

	var params []ast.TypeParam
	var lc listComments
	lc.open(p)
	for {
		name, line, col, err := p.parseTypeParamName()
		if err != nil {
			return nil, err
		}
		if !p.atEnd() && p.peek().Type == token.COLON {
			return nil, errorAt(p.peek().Line, p.peek().Col, "inline generic bounds are not supported; declare type parameters as `<%s>` and add a `where %s: ...` clause after the signature", name, name)
		}

		// `P = Unit`: the type a use that leaves the argument out takes.
		var deflt ast.TypeExpr
		if !p.atEnd() && p.peek().Type == token.EQ {
			p.advance() // consume '='
			deflt, err = p.parseTypeAnnotation()
			if err != nil {
				return nil, err
			}
		}
		if deflt == nil && len(params) > 0 && params[len(params)-1].Default != nil {
			return nil, errorAt(line, col, "type parameter `%s` has no default, so it can't follow `%s`, which has one", name, params[len(params)-1].Name)
		}

		params = append(params, ast.TypeParam{Name: name, Default: deflt, Line: line, Col: col})
		lc.item(fieldComments(&params[len(params)-1].Comments))
		p.listAfter(&lc)

		if p.atEnd() || p.peek().Type != token.COMMA {
			break
		}
		p.advance() // consume COMMA
		p.listAfter(&lc)
	}
	lc.close()
	p.skipBreaksBefore(token.GT)

	if p.atEnd() || p.peek().Type != token.GT {
		return nil, errorAt(p.peek().Line, p.peek().Col, "expected '>' to close type parameters")
	}
	p.advance() // consume >

	return params, nil
}

func (p *Parser) parseTypeParamName() (string, int, int, error) {
	if err := p.doubledComma(); err != nil {
		return "", 0, 0, err
	}
	if p.atEnd() || (p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT) {
		line := 0
		if !p.atEnd() {
			line = p.peek().Line
		}
		return "", line, 0, p.errorOnLine(line, "expected type parameter name")
	}
	tok := p.peek()
	p.advance()
	return tok.Lexeme, tok.Line, tok.Col, nil
}

func (p *Parser) parseQualifiedTypeDeclName(keyword string) (string, token.Token, error) {
	if p.atEnd() || (p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT) {
		line := 0
		if !p.atEnd() {
			line = p.peek().Line
		}
		return "", token.Token{}, p.errorOnLine(line, "expected type name after '%s'", keyword)
	}
	nameTok := p.peek()
	parts := []string{nameTok.Lexeme}
	p.advance()
	for !p.atEnd() && p.peek().Type == token.DOT && !p.atStructOpen(0) {
		p.advance()
		if p.atEnd() || (p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT) {
			return "", nameTok, errorAt(nameTok.Line, nameTok.Col, "expected type name after '.'")
		}
		parts = append(parts, p.peek().Lexeme)
		p.advance()
	}
	return strings.Join(parts, "."), nameTok, nil
}

func (p *Parser) parseDistinctDestructureTypePrefix() (ast.TypeExpr, string, int, int, bool) {
	if p.atEnd() || (p.peek().Type != token.TYPE_IDENT && !isQualifierHead(p.peek())) {
		return nil, "", 0, 0, false
	}
	if isQualifierHead(p.peek()) && p.peekAt(1).Type != token.DOT {
		return nil, "", 0, 0, false
	}
	first := p.peek()
	p.advance()
	parts := []string{first.Lexeme}
	memberLine := 0
	memberCol := 0
	for !p.atEnd() && p.peek().Type == token.DOT {
		p.advance()
		if p.atEnd() || (p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT) {
			return nil, "", 0, 0, false
		}
		if len(parts) == 1 {
			memberLine = p.peek().Line
			memberCol = p.peek().Col
		}
		parts = append(parts, p.peek().Lexeme)
		p.advance()
	}
	name := strings.Join(parts, ".")
	if len(parts) == 1 {
		return &ast.SimpleType{Name: name, Line: first.Line, Col: first.Col}, name, first.Line, first.Col, true
	}
	member := &ast.SimpleType{Name: strings.Join(parts[1:], "."), Line: memberLine, Col: memberCol}
	return &ast.QualifiedType{
		Module:     parts[0],
		ModuleLine: first.Line,
		ModuleCol:  first.Col,
		Path:       pathSegments(first),
		Member:     member,
	}, name, first.Line, first.Col, true
}

// parseTypeAnnotation consumes a type like "Int", "Mod.Type", "Map<String, List<Int>>",
// or function types like "(T) -> U", "(T, T) -> T", "() -> Unit".
func canStartTypeAnnotation(t token.TokenType) bool {
	switch t {
	case token.TYPE_IDENT, token.IDENT, token.SELF, token.LPAREN, token.HASH, token.DOT:
		return true
	default:
		return false
	}
}

// parseTypeAnnotation parses a type in a value type's position, an
// interface conjunction `A and B` among them. A position where `and` after a
// type means something else (a `where` bound's list, a bound alias's list,
// `value as T and ...`) parses parseSingleTypeAnnotation.
func (p *Parser) parseTypeAnnotation() (ast.TypeExpr, error) {
	start := p.pos
	first, err := p.parseSingleTypeAnnotation()
	if err != nil || p.atEnd() || p.peek().Type != token.AND {
		return first, err
	}
	conj := &ast.ConjunctionType{Members: []ast.TypeExpr{first}}
	conj.Line, conj.Col = typeExprStart(first)
	for !p.atEnd() && p.peek().Type == token.AND {
		p.advance() // consume `and`
		next, err := p.parseSingleTypeAnnotation()
		if err != nil {
			return nil, err
		}
		conj.Members = append(conj.Members, next)
	}
	p.recordSpan(conj, start)
	return conj, nil
}

// typeExprStart is the line and column a type expression starts at.
func typeExprStart(te ast.TypeExpr) (int, int) {
	switch n := te.(type) {
	case *ast.SimpleType:
		return n.Line, n.Col
	case *ast.GenericType:
		return n.Line, n.Col
	case *ast.QualifiedType:
		return n.ModuleLine, n.ModuleCol
	case *ast.FuncType:
		return n.Line, n.Col
	case *ast.AnonStructType:
		return n.Line, n.Col
	case *ast.SelfType:
		return n.Line, n.Col
	case *ast.ConjunctionType:
		return n.Line, n.Col
	}
	return te.LineNum(), 0
}

func (p *Parser) parseSingleTypeAnnotation() (te ast.TypeExpr, err error) {
	if err := p.enterNested(); err != nil {
		return nil, err
	}
	defer p.leaveNested()
	start := p.pos
	if !p.atEnd() && p.peek().Type == token.LPAREN {
		// The inner type of a grouping `(T)` keeps its own span, so a
		// rename or a hover on it covers the name and not the parentheses.
		te, grouped, err := p.parseFuncTypeAnnotation()
		if err == nil && !grouped {
			p.recordSpan(te, start)
		}
		return te, err
	}
	defer func() {
		if err == nil && te != nil {
			p.recordSpan(te, start)
		}
	}()
	if p.atStructOpen(0) {
		return nil, dotBraceError(p.peek())
	}
	if !p.atEnd() && p.peek().Type == token.LBRACE {
		return p.parseAnonStructType()
	}
	if !p.atEnd() && p.peek().Type == token.HASH {
		switch p.peekAt(1).Type {
		case token.LPAREN:
			return nil, hashTupleError(p.peek())
		case token.LBRACE:
			tok := p.peek()
			return nil, ParseError{Line: tok.Line, Col: tok.Col,
				Message: "an anonymous struct type is written without `#`: `{name: Type}`",
				Fix:     Replace("Drop the `#`", tok.Line, tok.Col, tok.Line, tok.Col+1, "")}
		}
	}
	return p.parseTypeAnnotationInner()
}

func (p *Parser) parseTypeAnnotationInner() (ast.TypeExpr, error) {
	if p.atEnd() {
		return nil, fmt.Errorf("expected type annotation")
	}

	// A type opening with `(` (function, tuple, grouping) or `#`
	// (anonymous struct) is parseTypeAnnotation's, which keeps a grouped
	// type's own span.

	tok := p.peek()
	// `self` is a reserved keyword in type position — denotes the
	// implementing/receiver type inside interface bodies and impl method
	// signatures. Lowercase across the language: it joins the
	// uniformly-lowercase keyword space (cf. `fn`, `pub`, `loop`, ...)
	// and lives in type position the way every other Nomi type does.
	if tok.Type == token.SELF {
		p.advance()
		return &ast.SelfType{Line: tok.Line, Col: tok.Col}, nil
	}
	if tok.Type != token.TYPE_IDENT && !isQualifierHead(tok) {
		if err := p.doubledComma(); err != nil {
			return nil, err
		}
		if tok.Type == token.COLONCOLON {
			return nil, strayPathError(tok)
		}
		return nil, errorAt(tok.Line, tok.Col, "expected type name, got %s", tokenShown(tok))
	}

	name := tok.Lexeme
	nameLine := tok.Line
	nameCol := tok.Col
	p.advance()
	if tok.Type == token.PATH && p.peek().Type != token.DOT {
		return nil, filePathAlone(tok)
	}

	// Handle Mod.Type / Type.Nested.Member — qualified type reference.
	if !p.atEnd() && p.peek().Type == token.DOT && !p.atStructOpen(0) {
		var memberParts []string
		var memberTok token.Token
		for !p.atEnd() && p.peek().Type == token.DOT && !p.atStructOpen(0) {
			p.advance() // consume DOT
			if p.atEnd() || (p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT) {
				return nil, errorAt(tok.Line, tok.Col, "expected type name after '.'")
			}
			if len(memberParts) == 0 {
				memberTok = p.peek()
			}
			memberParts = append(memberParts, p.peek().Lexeme)
			p.advance()
		}
		memberName := strings.Join(memberParts, ".")

		// Check for generic params on the final member: Mod.Type<A, B>
		if !p.atEnd() && p.peek().Type == token.LT {
			p.advance() // consume <
			params, err := p.parseTypeArgs()
			if err != nil {
				return nil, err
			}
			if p.atEnd() || p.peek().Type != token.GT {
				return nil, errorAt(tok.Line, tok.Col, "expected '>' to close type parameters")
			}
			p.advance() // consume >
			return &ast.QualifiedType{
				Module:     name,
				ModuleLine: nameLine,
				ModuleCol:  nameCol,
				Path:       pathSegments(tok),
				Member:     &ast.GenericType{Name: memberName, Params: params, Line: memberTok.Line, Col: memberTok.Col},
			}, nil
		}

		return &ast.QualifiedType{
			Module:     name,
			ModuleLine: nameLine,
			ModuleCol:  nameCol,
			Path:       pathSegments(tok),
			Member:     &ast.SimpleType{Name: memberName, Line: memberTok.Line, Col: memberTok.Col},
		}, nil
	}

	// Handle generic type parameters: Type<A, B, ...>
	if !p.atEnd() && p.peek().Type == token.LT {
		p.advance() // consume <

		params, err := p.parseTypeArgs()
		if err != nil {
			return nil, err
		}

		if p.atEnd() || p.peek().Type != token.GT {
			return nil, errorAt(tok.Line, tok.Col, "expected '>' to close type parameters")
		}
		p.advance() // consume >

		return &ast.GenericType{Name: name, Params: params, Line: tok.Line, Col: tok.Col}, nil
	}

	return &ast.SimpleType{Name: name, Line: tok.Line, Col: tok.Col}, nil
}

// parseFuncTypeAnnotation parses a type that opens with `(`: a function
// type, `(T, U) -> R`, when `->` follows the `)`; otherwise a tuple type,
// `(T, U)`, or a type in grouping parentheses, `(T)`. One type with no arrow
// after the `)` is that type itself, and grouped is true; a comment inside
// those parentheses stays on T as its item comments. So `((T, U)) -> R`
// takes one tuple. A tuple type is a FuncType with no Return.
//
// With p.parenTypeNoArrow set (a lambda parameter's annotation that does not
// read as a function type, parseParamPattern), the `->` after the `)` is
// left for the lambda.
func (p *Parser) parseFuncTypeAnnotation() (_ ast.TypeExpr, grouped bool, _ error) {
	tok := p.peek()
	p.advance() // consume LPAREN
	noArrow := p.parenTypeNoArrow
	p.parenTypeNoArrow = false

	// Parse inner types
	var params []ast.TypeExpr
	var lc listComments
	lc.open(p)
	first := true
	for !p.atEnd() && p.peek().Type != token.RPAREN {
		if !first {
			if p.peek().Type != token.COMMA {
				return nil, false, errorAt(p.peek().Line, p.peek().Col, "expected ',' or ')' in type")
			}
			p.advance()
			p.listAfter(&lc)
			if len(params) == 1 && !p.atEnd() && p.peek().Type == token.RPAREN {
				return nil, false, errorAt(tok.Line, tok.Col, "a tuple type has at least two elements; `(T)` is grouping. Use a struct or distinct type if you need a wrapper")
			}
		}
		paramType, err := p.parseTypeAnnotation()
		if err != nil {
			return nil, false, err
		}
		lc.item(nodeComments(paramType))
		params = append(params, paramType)
		p.listAfter(&lc)
		first = false
	}
	// With no parameter, the comments are the list's own: `( // why` then
	// `) -> R`.
	var end []ast.Trivia
	if len(params) == 0 {
		end = lc.end()
	} else {
		lc.close()
	}

	if p.atEnd() || p.peek().Type != token.RPAREN {
		return nil, false, errorAt(p.peek().Line, p.peek().Col, "expected ')' in type")
	}
	p.advance() // consume RPAREN

	// If followed by -> and a result on its line, it's a function type. An
	// `->` that ends its line is a lambda's, whose body follows below.
	var retType ast.TypeExpr
	if !noArrow && !p.atEnd() && p.peek().Type == token.ARROW && p.peekAt(1).Line == p.peek().Line &&
		p.peekAt(1).Type != token.NEWLINE && p.peekAt(1).Type != token.COMMENT && p.peekAt(1).Type != token.END {
		p.advance()
		var err error
		retType, err = p.parseTypeAnnotation()
		if err != nil {
			return nil, false, err
		}
	}

	if retType == nil {
		switch len(params) {
		case 0:
			return nil, false, ParseError{Line: p.peek().Line, Col: p.peek().Col,
				Message: "expected '->' after `()`: `() -> T` is a function of no parameters",
				Hints:   []string{"there is no empty tuple; the type with one value is `Unit`"}}
		case 1:
			return params[0], true, nil
		}
		return &ast.FuncType{Params: params, Line: tok.Line, Col: tok.Col}, false, nil
	}
	return &ast.FuncType{Params: params, Return: retType, EndTrivia: end, Line: tok.Line, Col: tok.Col}, false, nil
}

// parseAnonStructType parses an anonymous struct type expression like
// `{name: String, age: Int}`. The cursor is on the `#`.
// Field names are snake_case identifiers; types are full type expressions.
// Defaults (`=`) are not allowed — a default would be runtime data, not a
// type. Adjacent fields must be separated by a comma or a newline (or
// both); run-on fields like `{a: Int b: Int}` are rejected. Trailing
// commas are permitted. Empty `[]` is permitted.
//
// Spec §4: "Anonymous structs are structurally typed — the type is its
// shape." Two anon struct types unify iff they have the same field names
// in the same order with the same field types (see TypesEqual on
// *analysis.AnonStructType).
func (p *Parser) parseAnonStructType() (ast.TypeExpr, error) {
	tok := p.peek()
	p.advance() // consume LBRACE
	// Skip plain NEWLINE / SEMICOLON only — COMMENT / BLANK_LINE is
	// captured below so a trailing comment before `}` can land in
	// EndTrivia.
	for !p.atEnd() {
		t := p.peek().Type
		if t == token.NEWLINE || t == token.SEMICOLON {
			p.advance()
		} else {
			break
		}
	}

	var fields []ast.StructField
	var endTrivia []ast.Trivia
	for !p.atEnd() && p.peek().Type != token.RBRACE {
		// Collect trivia before the next field. If `}` follows, it's
		// EndTrivia; otherwise it becomes the next field's LeadingComments.
		var leading []ast.Trivia
		t := p.peek().Type
		if t == token.COMMENT || t == token.BLANK_LINE {
			leading = p.collectEndOfBodyTrivia()
			if !p.atEnd() && p.peek().Type == token.RBRACE {
				endTrivia = leading
				break
			}
		}
		// Field name
		if p.peek().Type != token.IDENT {
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected field name in anonymous struct type, got %s", tokenShown(p.peek()))
		}
		nameTok := p.peek()
		p.advance()

		// Colon
		if p.atEnd() || p.peek().Type != token.COLON {
			return nil, errorAt(nameTok.Line, nameTok.Col, "expected ':' after field name in anonymous struct type")
		}
		p.advance()

		// Field type
		typeExpr, err := p.parseTypeAnnotation()
		if err != nil {
			return nil, err
		}

		// Reject defaults: `=` is not allowed in type position.
		if !p.atEnd() && p.peek().Type == token.EQ {
			return nil, errorAt(p.peek().Line, p.peek().Col, "anonymous struct types cannot have field defaults — defaults are runtime data, attached to nominal struct declarations only")
		}

		fields = append(fields, ast.StructField{
			Name:            nameTok.Lexeme,
			TypeAnnotation:  typeExpr,
			Default:         nil,
			LeadingComments: leading,
			Line:            nameTok.Line,
			Col:             nameTok.Col,
		})

		// Consume any sequence of separators (commas + newline-equivalent
		// trivia). At least one is required between adjacent fields; the
		// inner loop tolerates any mix and order. A comment on the field's
		// own line, before or after its comma, is the field's Trailing;
		// any other COMMENT / BLANK_LINE is left for the next iteration
		// (LeadingComments or EndTrivia).
		endLine := p.prevLine()
		trailing := p.collectCommentOnLine(endLine)
		sawSeparator := len(trailing) > 0
		for !p.atEnd() {
			switch p.peek().Type {
			case token.COMMA, token.NEWLINE, token.SEMICOLON:
				p.advance()
				sawSeparator = true
			case token.COMMENT:
				if trailing != nil {
					goto endSeparators
				}
				if trailing = p.collectCommentOnLine(endLine); trailing == nil {
					goto endSeparators
				}
			default:
				goto endSeparators
			}
		}
	endSeparators:
		fields[len(fields)-1].Trailing = trailing
		if !p.atEnd() && p.peek().Type != token.RBRACE && p.peek().Type != token.COMMENT && p.peek().Type != token.BLANK_LINE && !sawSeparator {
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected ',' or newline between fields in anonymous struct type, got %s", tokenShown(p.peek()))
		}
	}

	if p.atEnd() || p.peek().Type != token.RBRACE {
		return nil, errorAt(tok.Line, tok.Col, "expected '}' to close anonymous struct type")
	}
	p.advance() // consume RBRACE
	if len(fields) == 0 {
		return nil, errorAt(tok.Line, tok.Col, "%s", emptyAnonStructMessage)
	}

	return &ast.AnonStructType{
		Fields:    fields,
		EndTrivia: endTrivia,
		Line:      tok.Line,
		Col:       tok.Col,
	}, nil
}

// parseEnumBody parses the brace body of an enum declaration —
// newline-separated variants:
//
//	enum Name {
//	  Variant1
//	  Variant2 Type
//	  Variant3 (T1, T2)
//	  Variant4 {field: Type}
//	  embeds Other
//	}
//
// The ENUM keyword, name, and any type params have already been consumed;
// the LBRACE is the next token. Field-shaped `name: Type` items are rejected
// (structs only).
// At least one variant is required. Returns *ast.EnumDef.
//
// Variant payload syntax mirrors distinct-type declarations: after the
// variant name, an optional type expression provides the payload type
// (`Foo Int`, `Foo (Int, Int)`, `Foo Maybe<Int>`, `Foo (Int) -> Int`).
// Struct-shaped payloads use `{...}` (with a leading space). The
// paren-wrapped form `Foo(Int)` also parses because its tokens are
// indistinguishable from the parenthesized type expression `(Int)` —
// which, per the no-1-tuples rule, collapses to `Int`.
func (p *Parser) parseEnumBody(public bool, opaque bool, name string, typeParams []ast.TypeParam, whereClauses []ast.WhereConstraint, line, col int) (ast.Node, error) {
	open := token.Token{Line: line, Col: col}
	if p.atEmptyBody() {
		return nil, p.errorOnLine(line, "enum `%s` must have at least one variant", name)
	}
	if err := p.headerEnds("an enum's variants"); err != nil {
		return nil, err
	}
	// Plain separators only — preserve COMMENT / BLANK_LINE so the first
	// variant can capture them as LeadingComments (or, if `end` follows,
	// the EnumDef captures them as EndTrivia).
	p.skipSeparatorsOnly()
	var variants []ast.EnumVariant
	var items []ast.Node
	var endTrivia []ast.Trivia

	for !p.atEnd() && p.peek().Type != token.END {
		// Trivia before the next item: `end` follows → EnumDef.EndTrivia;
		// another item follows → that item's leading slot.
		var leading []ast.Trivia
		if t := p.peek().Type; t == token.COMMENT || t == token.BLANK_LINE {
			leading = p.collectEndOfBodyTrivia()
			if !p.atEnd() && p.peek().Type == token.END {
				endTrivia = leading
				break
			}
		}

		doc := p.collectDocComments()
		if err := p.rejectDecorator(); err != nil {
			return nil, err
		}
		attachedTests, attachedDoc, attachedLeading, err := p.parseAttachedTestPromptsAndDoc()
		if err != nil {
			return nil, err
		}
		doc = mergeDocComments(doc, attachedDoc)
		leading = append(leading, attachedLeading...)

		tk := p.peek()
		switch {
		case tk.Type == token.FN || tk.Type == token.PUB || p.startsHostDecl() || tk.Type == token.ONCE:
			if _, err := p.parseTypeBodyItem(); err != nil {
				return nil, err
			}
			return nil, errorAt(tk.Line, tk.Col, "enum bodies hold only variants")
		case tk.Type == token.IDENT && tk.Lexeme == "embeds" || tk.Type == token.TYPE_IDENT:
			if err := rejectAttachedTestsOnNonDeclaration(attachedTests, "an enum variant"); err != nil {
				return nil, err
			}
			v, err := p.parseEnumVariant(name)
			if err != nil {
				return nil, err
			}
			v.LeadingComments = leading
			v.Trailing = p.collectCommentOnLine(p.prevLine())
			v.Doc = doc
			variants = append(variants, v)
			if !p.atEnd() {
				next := p.peek()
				if next.Line == v.Line && next.Type == token.EQ {
					return nil, enumVariantDefaultError(next, &v)
				}
				if next.Line == v.Line && next.Type != token.END && next.Type != token.NEWLINE && next.Type != token.SEMICOLON && next.Type != token.COMMA {
					return nil, errorAt(next.Line, next.Col, "enum variants are newline- or semicolon-separated")
				}
			}
		case tk.Type == token.IDENT && p.peekAt(1).Type == token.COLON:
			return nil, errorAt(tk.Line, tk.Col, "fields are not allowed in an enum body — fields belong in a struct body")
		case tk.Type == token.TEST || p.atGroupStart() || p.startsConformanceLine():
			if _, err := p.parseTypeBodyItem(); err != nil {
				return nil, err
			}
			return nil, errorAt(tk.Line, tk.Col, "enum bodies hold only variants")
		default:
			return nil, errorAt(tk.Line, tk.Col, "expected variant name or 'embeds' in enum `%s` body, got %s", name, tokenShown(tk))
		}

		p.skipEnumVariantTrailingSeparators()
	}

	if _, err := p.expectEnd(open, "the enum"); err != nil {
		return nil, err
	}

	if len(variants) == 0 {
		return nil, p.errorOnLine(line, "enum `%s` must have at least one variant", name)
	}

	return &ast.EnumDef{Name: name, Public: public, Opaque: opaque, TypeParams: typeParams, WhereClauses: whereClauses, Variants: variants, Items: items, EndTrivia: endTrivia, Line: line, Col: col}, nil
}

// parseEnumVariant parses a single enum variant. enumName is the parent
// enum's name, used only for error messages.
func (p *Parser) parseEnumVariant(enumName string) (v ast.EnumVariant, err error) {
	start := p.pos
	defer func() { v.Span = p.spanSince(start) }()
	// Embedded variant: `embeds TypeName`
	if p.peek().Type == token.IDENT && p.peek().Lexeme == "embeds" {
		p.advance() // consume "embeds"
		if p.atEnd() || p.peek().Type != token.TYPE_IDENT {
			return ast.EnumVariant{}, errorAt(p.peek().Line, p.peek().Col, "expected type name after 'embeds'")
		}
		embTok := p.peek()
		embeddedName := embTok.Lexeme
		p.advance() // consume TYPE_IDENT
		return ast.EnumVariant{
			Name:             embeddedName,
			Kind:             "embedded",
			EmbeddedTypeExpr: &ast.SimpleType{Name: embeddedName, Line: embTok.Line, Col: embTok.Col},
			Line:             embTok.Line,
			Col:              embTok.Col,
		}, nil
	}

	// Expect variant name (TYPE_IDENT)
	if p.peek().Type != token.TYPE_IDENT {
		return ast.EnumVariant{}, errorAt(p.peek().Line, p.peek().Col, "expected variant name in enum `%s`", enumName)
	}
	variantTok := p.peek()
	variantName := variantTok.Lexeme
	p.advance() // consume TYPE_IDENT

	kind := "bare"
	var dataTypeExpr ast.TypeExpr
	var fields []ast.StructField
	var endTrivia []ast.Trivia

	// Decide payload shape by the next token.
	//   {           → struct payload (anon-struct shape, leading space optional)
	//   }, EOF,     → bare variant (no payload)
	//   NEWLINE, ;,
	//   COMMENT
	//   anything    → type-expression payload (TYPE_IDENT, IDENT, LPAREN, …)
	//   else
	// The paren-wrapped form `Foo(Type)` parses as the type expression
	// `(Type)`, which per the no-1-tuples rule is `Type` itself
	// (parseFuncTypeAnnotation). `Foo(T1, T2)` parses as a tuple type.
	//
	// A trailing COMMA also terminates a bare variant here (rather than
	// starting a payload) so the stray-comma error fires at the top of
	// the next item loop with a clear message, not as a mangled
	// payload-type parse.
	isPayloadStart := false
	if !p.atEnd() {
		t := p.peek().Type
		switch t {
		case token.RBRACE, token.NEWLINE, token.SEMICOLON, token.COMMA, token.COMMENT:
			// bare (a same-line comment ends the variant as a newline does)
		case token.EQ:
			// `North = 1`: a bare variant given a value. The separator check
			// after the variant names the mistake.
		case token.LBRACE:
			// struct payload — handled in the `else if` below
		default:
			// LPAREN, TYPE_IDENT, IDENT, …  → type expression
			isPayloadStart = true
		}
	}

	if isPayloadStart {
		kind = "positional"
		typeExpr, err := p.parseTypeAnnotation()
		if err != nil {
			return ast.EnumVariant{}, err
		}
		dataTypeExpr = typeExpr
	} else if !p.atEnd() && p.peek().Type == token.LBRACE {
		// Struct variant: Rectangle{width: Float, height: Float}
		kind = "struct"
		p.advance() // consume LBRACE
		// Plain separators only — preserve trivia for LeadingComments /
		// EndTrivia capture below.
		p.skipSeparatorsOnly()
		for !p.atEnd() && p.peek().Type != token.RBRACE {
			// Collect trivia before the next field: `}` follows →
			// EndTrivia, real field follows → LeadingComments on the
			// next StructField.
			var leading []ast.Trivia
			t := p.peek().Type
			if t == token.COMMENT || t == token.BLANK_LINE {
				leading = p.collectEndOfBodyTrivia()
				if !p.atEnd() && p.peek().Type == token.RBRACE {
					endTrivia = leading
					break
				}
			}
			if p.peek().Type != token.IDENT {
				if err := keywordAsName(p.peek(), "a field"); err != nil {
					return ast.EnumVariant{}, err
				}
				return ast.EnumVariant{}, errorAt(p.peek().Line, p.peek().Col, "expected field name in struct variant")
			}
			fieldTok := p.peek()
			fieldName := fieldTok.Lexeme
			p.advance() // consume field name

			// `name: Type`, `name: Type = default`, or `name = default`.
			var fieldTypeExpr ast.TypeExpr
			var err error
			switch {
			case !p.atEnd() && p.peek().Type == token.COLON:
				p.advance() // consume COLON
				fieldTypeExpr, err = p.parseTypeAnnotation()
				if err != nil {
					return ast.EnumVariant{}, err
				}
			case !p.atEnd() && p.peek().Type == token.EQ:
			default:
				return ast.EnumVariant{}, errorAt(p.peek().Line, p.peek().Col, "expected ':' after field name '%s'", fieldName)
			}

			// Optional default value: = expr
			var defaultExpr ast.Node
			if !p.atEnd() && p.peek().Type == token.EQ {
				p.advance() // consume '='
				defaultExpr, err = p.parseExpr(1)
				if err != nil {
					return ast.EnumVariant{}, err
				}
			}

			fields = append(fields, ast.StructField{Name: fieldName, TypeAnnotation: fieldTypeExpr, Default: defaultExpr, LeadingComments: leading, Line: fieldTok.Line, Col: fieldTok.Col})

			// Skip separators. A comment on the field's own line, before
			// or after its comma, is the field's Trailing; other trivia is
			// left for the next iteration.
			endLine := p.prevLine()
			trailing := p.collectCommentOnLine(endLine)
			for !p.atEnd() {
				t := p.peek().Type
				if t == token.COMMA || t == token.NEWLINE || t == token.SEMICOLON {
					p.advance()
				} else if t == token.COMMENT && trailing == nil {
					if trailing = p.collectCommentOnLine(endLine); trailing == nil {
						break
					}
				} else {
					break
				}
			}
			fields[len(fields)-1].Trailing = trailing
		}
		if p.atEnd() || p.peek().Type != token.RBRACE {
			return ast.EnumVariant{}, errorAt(p.peek().Line, p.peek().Col, "expected '}' to close struct variant")
		}
		p.advance() // consume RBRACE
	}

	return ast.EnumVariant{
		Name:         variantName,
		Kind:         kind,
		DataTypeExpr: dataTypeExpr,
		Fields:       fields,
		EndTrivia:    endTrivia,
		Line:         variantTok.Line,
		Col:          variantTok.Col,
	}, nil
}

// skipEnumVariantTrailingSeparators consumes whitespace separators (newline,
// semicolon) that may follow a variant body. Commas are intentionally NOT
// consumed here so the next-variant loop can flag stray `,` as an error.
func (p *Parser) skipEnumVariantTrailingSeparators() {
	for !p.atEnd() {
		t := p.peek().Type
		if t == token.NEWLINE || t == token.SEMICOLON {
			p.advance()
		} else {
			break
		}
	}
}

// parseImportStmt parses an import statement:
//
//	import math                       → ModulePath=[Ident"math"], Names=[]
//	import math as m                  → ModulePath=[Ident"math"], ModuleAlias=Ident"m"
//	import models.User                → ModulePath=[Ident"models"], Names=[TypeIdent"User"]
//	import std::io.print               → ModulePath=[Ident"std", Ident"io"], Names=[Ident"print"]
//	import std::iter.{self, Iter}  → ModulePath=[Ident"std", Ident"iter"], Names=[TypeIdent"Iter"], IncludeParent=true
//	import models.{A, B}              → ModulePath=[Ident"models"], Names=[TypeIdent"A", TypeIdent"B"]
//	import models.{A as X, B}         → ModulePath=[Ident"models"], Names=[A, B], Aliases=[X, nil]
//	import (math, models.User below, then end) → ImportBlock with two entries
//	pub import models.{A, B}          → as above, with Pub set (a re-export)
//
// pubTok is the `pub` before `import`, nil when there is none.
func (p *Parser) parseImportStmt(pubTok *token.Token) (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume IMPORT

	var node ast.Node
	var err error
	// Block form: `import` alone on its line, one entry per line below,
	// then `end`, bundles multiple imports. Each entry is parsed with the
	// same logic as a standalone import.
	if p.atLineEnd() || (!p.atEnd() && p.peek().Type == token.END) {
		// `import end` is the block with no entries, written on one line as
		// every empty body is.
		node, err = p.parseImportBlock(tok)
	} else {
		node, err = p.parseImportEntry(tok)
	}
	if err != nil {
		return nil, err
	}
	if pubTok == nil {
		return node, nil
	}
	var entries []*ast.ImportStmt
	switch v := node.(type) {
	case *ast.ImportStmt:
		entries = []*ast.ImportStmt{v}
	case *ast.ImportBlock:
		v.Pub = true
		entries = v.Entries
	}
	for _, entry := range entries {
		if err := fileReExportError(entry, *pubTok); err != nil {
			return nil, err
		}
		entry.Pub = true
	}
	return node, nil
}

// parseImportEntry parses the body of an import — everything after the
// `import` keyword (or after a comma inside a block). Used both for
// standalone imports and for entries inside an import block. tok is the
// position of the leading `import` keyword (for error messages and
// stmt position); the entry's own Line/Col are taken from its first segment.
func (p *Parser) parseImportEntry(tok token.Token) (ast.Node, error) {
	if p.peek().Type == token.EXTERN {
		return nil, errorAt(p.peek().Line, p.peek().Col, "runtime-provided declarations use `host`, not `extern`")
	}
	if p.peek().Type == token.IDENT && p.peek().Lexeme == "go" &&
		(p.peekAt(1).Type == token.STRING_LITERAL ||
			p.peekAt(1).Type == token.IDENT ||
			p.peekAt(1).Type == token.UNDERSCORE ||
			p.peekAt(1).Type == token.LBRACE) {
		return nil, errorAt(p.peek().Line, p.peek().Col, "Go package handles use `gopkg \"import/path\"`")
	}

	// Expect at least one import path segment. Keywords are allowed here:
	// path segments are file names, so `std::defer` stays valid even
	// though `defer` is a statement keyword. A path of several segments
	// arrives as one PATH token (joinPaths).
	if p.peek().Type != token.PATH && !isImportPathSegment(p.peek()) {
		if p.peek().Type == token.COLONCOLON {
			return nil, strayPathError(p.peek())
		}
		return nil, errorAt(tok.Line, tok.Col, "expected import path after 'import'")
	}

	// Use the entry's first segment for its position.
	entryTok := p.peek()
	tok = token.Token{Type: tok.Type, Lexeme: tok.Lexeme, Line: entryTok.Line, Col: entryTok.Col}

	// Collect the path's segments as positioned nodes.
	var segments []ast.Node
	if entryTok.Type == token.PATH {
		for _, seg := range pathSegments(entryTok) {
			segments = append(segments, p.makeImportNode(token.Token{Type: pathSegmentType(seg.Name), Lexeme: seg.Name, Line: seg.Line, Col: seg.Col}))
		}
	} else {
		segments = append(segments, p.makeImportNode(entryTok))
	}
	p.advance() // consume the path
	if p.peek().Type == token.COLONCOLON {
		if p.peekAt(1).Type == token.LBRACE {
			p.advance() // consume `::`
			return nil, p.groupedImportPathError(segments)
		}
		return nil, strayPathError(p.peek())
	}

	// listPrefix and listOpen are the path before the selector list being
	// read and the token index of its `{`, for the nested-list error.
	var listPrefix string
	var listOpen int
	parseImportNameChain := func() (ast.Node, error) {
		if err := p.doubledComma(); err != nil {
			return nil, err
		}
		if p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT {
			return nil, errorAt(tok.Line, tok.Col, "expected name in import list")
		}
		first := p.peek()
		last := first
		parts := []string{first.Lexeme}
		p.advance() // consume first name segment
		for !p.atEnd() && p.peek().Type == token.DOT {
			p.advance() // consume DOT
			if p.peek().Type == token.LBRACE {
				return nil, p.nestedImportListError(listPrefix, listOpen)
			}
			if p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT {
				return nil, errorAt(tok.Line, tok.Col, "expected import name after '.'")
			}
			last = p.peek()
			parts = append(parts, p.peek().Lexeme)
			p.advance() // consume selector segment
		}
		name := strings.Join(parts, ".")
		if first.Type == token.TYPE_IDENT {
			return &ast.TypeIdent{Name: name, Line: last.Line, Col: last.Col}, nil
		}
		return &ast.Ident{Name: name, Line: last.Line, Col: last.Col}, nil
	}
	// parseBraceList reads a selector list after its `{`; prefix is the
	// path before it, as an import entry writes it.
	parseBraceList := func(prefix string) (names []ast.Node, aliases []ast.Node, includeParent bool, selfLine int, selfCol int, err error) {
		listPrefix, listOpen = prefix, p.pos-1
		var lc listComments
		lc.open(p)
		for {
			p.skipSeparatorsOnly()
			p.listAfter(&lc)
			p.skipSeparatorsOnly()
			if p.peek().Type == token.RBRACE {
				if len(names) == 0 && !includeParent {
					err = errorAt(tok.Line, tok.Col, "expected name in import list")
					return
				}
				break
			}
			if p.peek().Type == token.SELF {
				if includeParent {
					err = errorAt(p.peek().Line, p.peek().Col, "duplicate `self` in import list")
					return
				}
				includeParent = true
				selfLine = p.peek().Line
				selfCol = p.peek().Col
				p.advance() // consume SELF
				if p.peek().Type == token.AS {
					err = errorAt(p.peek().Line, p.peek().Col, "`self` in an import list is a marker, not a name; it cannot be aliased")
					return
				}
				p.listAfter(&lc)
				if p.peek().Type == token.COMMA {
					p.advance() // consume COMMA
					p.skipSeparatorsOnly()
					continue
				}
				break
			}
			nameNode, parseErr := parseImportNameChain()
			if parseErr != nil {
				err = parseErr
				return
			}
			names = append(names, nameNode)

			// Optional `as Alias` after the name
			var aliasNode ast.Node
			if !p.atEnd() && p.peek().Type == token.AS {
				p.advance() // consume AS
				if p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT {
					err = errorAt(tok.Line, tok.Col, "expected alias name after 'as'")
					return
				}
				aliasNode = p.makeImportNode(p.peek())
				p.advance() // consume alias
			}
			aliases = append(aliases, aliasNode)

			lc.item(nodeComments(nameNode))
			p.listAfter(&lc)

			if p.peek().Type == token.COMMA {
				p.advance() // consume COMMA
				p.skipSeparatorsOnly()
			} else {
				break
			}
		}
		p.skipSeparatorsOnly()
		p.listAfter(&lc)
		p.skipSeparatorsOnly()
		lc.close()
		if p.peek().Type != token.RBRACE {
			err = errorAt(tok.Line, tok.Col, "expected '}' after import list")
			return
		}
		p.advance() // consume RBRACE
		return
	}
	parseSelectorClause := func() (*ast.ImportStmt, error) {
		if p.peek().Type == token.LBRACE {
			p.advance() // consume LBRACE
			names, aliases, includeParent, selfLine, selfCol, err := parseBraceList(importPathText(segments, len(segments)))
			if err != nil {
				return nil, err
			}
			return &ast.ImportStmt{ModulePath: segments, FileSegments: len(segments), Names: names, Aliases: aliases, Braced: true, IncludeParent: includeParent, SelfLine: selfLine, SelfCol: selfCol, Line: tok.Line, Col: tok.Col}, nil
		}
		if p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT {
			return nil, errorAt(tok.Line, tok.Col, "expected import name after ':'")
		}
		var selector []ast.Node
		selector = append(selector, p.makeImportNode(p.peek()))
		p.advance() // consume first selector segment
		for !p.atEnd() && p.peek().Type == token.DOT {
			p.advance() // consume DOT
			if p.peek().Type == token.LBRACE {
				p.advance() // consume LBRACE
				path := append(append([]ast.Node(nil), segments...), selector...)
				names, aliases, includeParent, selfLine, selfCol, err := parseBraceList(importPathText(path, len(segments)))
				if err != nil {
					return nil, err
				}
				return &ast.ImportStmt{ModulePath: path, FileSegments: importFileSegments(path, len(segments)), Names: names, Aliases: aliases, Braced: true, IncludeParent: includeParent, SelfLine: selfLine, SelfCol: selfCol, Line: tok.Line, Col: tok.Col}, nil
			}
			if p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT {
				return nil, errorAt(tok.Line, tok.Col, "expected import owner or name after '.'")
			}
			selector = append(selector, p.makeImportNode(p.peek()))
			p.advance() // consume selector segment
		}
		path := append(append([]ast.Node(nil), segments...), selector[:len(selector)-1]...)
		names := selector[len(selector)-1:]
		aliases := make([]ast.Node, len(names))
		if !p.atEnd() && p.peek().Type == token.AS {
			p.advance() // consume AS
			if p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT {
				return nil, errorAt(tok.Line, tok.Col, "expected alias name after 'as'")
			}
			aliases[0] = p.makeImportNode(p.peek())
			p.advance() // consume alias
		}
		return &ast.ImportStmt{ModulePath: path, FileSegments: importFileSegments(path, len(segments)), Names: names, Aliases: aliases, Line: tok.Line, Col: tok.Col}, nil
	}
	sameImportPath := func(a, b *ast.ImportStmt) bool {
		if len(a.ModulePath) != len(b.ModulePath) {
			return false
		}
		for i := range a.ModulePath {
			if ast.ImportNodeName(a.ModulePath[i]) != ast.ImportNodeName(b.ModulePath[i]) {
				return false
			}
		}
		return true
	}
	mergeSelectorEntries := func(entries []*ast.ImportStmt) []*ast.ImportStmt {
		var out []*ast.ImportStmt
		for _, entry := range entries {
			if len(out) == 0 || entry.IncludeParent || out[len(out)-1].IncludeParent || !sameImportPath(out[len(out)-1], entry) {
				out = append(out, entry)
				continue
			}
			prev := out[len(out)-1]
			prev.Names = append(prev.Names, entry.Names...)
			prev.Aliases = append(prev.Aliases, entry.Aliases...)
		}
		return out
	}

	var result *ast.ImportStmt
loop:
	for p.peek().Type == token.DOT || p.peek().Type == token.SLASH {
		sep := p.peek().Type
		p.advance() // consume separator

		// Check for selective import/member access. Only valid after `.`:
		// `::` joins path segments, `.` is the member-access boundary.
		if sep == token.DOT && p.peek().Type == token.LBRACE {
			p.advance() // consume LBRACE
			// includeParent tracks whether the brace list carries the
			// `self` marker — `std/foo.{self, X, Y}` lifts X and Y AND
			// also binds `foo` (or for the drill-through form
			// `std/foo.Bar.{self, X}` binds `Bar`). `self` is not added
			// to Names; it's a flag on the ImportStmt. selfLine/selfCol
			// pin the marker's source position so the analyzer can
			// register a hover/go-to-def target at it.
			names, aliases, includeParent, selfLine, selfCol, err := parseBraceList(importPathText(segments, len(segments)))
			if err != nil {
				return nil, err
			}
			result = &ast.ImportStmt{ModulePath: segments, FileSegments: len(segments), Names: names, Aliases: aliases, Braced: true, IncludeParent: includeParent, SelfLine: selfLine, SelfCol: selfCol, Line: tok.Line, Col: tok.Col}
			break loop
		}
		if sep == token.DOT {
			var err error
			result, err = parseSelectorClause()
			if err != nil {
				return nil, err
			}
			break loop
		}

		// A `/` between segments is the old spelling of `::`.
		return nil, p.slashImportPathError(segments)
	}

	if result == nil {
		if !p.atEnd() && p.peek().Type == token.COLON {
			p.advance() // consume COLON
			var entries []*ast.ImportStmt
			for {
				entry, err := parseSelectorClause()
				if err != nil {
					return nil, err
				}
				entries = append(entries, entry)
				if p.atEnd() || p.peek().Type != token.COMMA {
					break
				}
				p.advance() // consume selector-list COMMA
			}
			entries = mergeSelectorEntries(entries)
			if len(entries) == 1 {
				return entries[0], nil
			}
			return &ast.ImportBlock{Entries: entries, Line: tok.Line, Col: tok.Col}, nil
		}
	}

	if result == nil {
		// No selector was seen. This is a module import, optionally aliased:
		// `import std::io` binds `io`; `import std::io as console` binds
		// `console`.
		var moduleAlias ast.Node
		if !p.atEnd() && p.peek().Type == token.AS {
			p.advance() // consume AS
			if p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT {
				return nil, errorAt(tok.Line, tok.Col, "expected alias name after 'as'")
			}
			moduleAlias = p.makeImportNode(p.peek())
			p.advance() // consume alias
		}

		result = &ast.ImportStmt{ModulePath: segments, FileSegments: len(segments), ModuleAlias: moduleAlias, Line: tok.Line, Col: tok.Col}
	}

	return result, nil
}

// importFileSegments returns how many leading segments of an import's path
// name the file. The first slashSegments are the `/`-joined path. A segment
// written after a `.` is an owner only when it and every segment after it are
// PascalCase: an owner is a type, and a type's name is PascalCase. A
// lowercase segment after a dot is a path step, so `std.io.print` is
// `std/io.print` and `api.http.Header.{self}` is `api/http.Header.{self}`.
func importFileSegments(path []ast.Node, slashSegments int) int {
	n := len(path)
	for n > slashSegments {
		if _, isType := path[n-1].(*ast.TypeIdent); !isType {
			break
		}
		n--
	}
	return n
}

// fileReExportError reports a re-export of an import that binds a file:
// `pub import leaf`, `pub import leaf as lf`, or a brace list whose `self` is
// the file (`pub import std::io.{self, Error}`). A facade publishes the items
// it lists, never a whole file. The parser can tell these apart from an item
// re-export because the `/`-joined segments always name the file and
// everything after the first `.` is an item or owner: `self` after an owner
// (`pub import bool.Bool.{self, True}`) is the type, and stays valid. at is
// the token the error points at, the `pub`.
func fileReExportError(entry *ast.ImportStmt, at token.Token) error {
	if entry == nil || len(entry.ModulePath) == 0 {
		return nil
	}
	bindsFile := len(entry.Names) == 0 && !entry.IncludeParent
	selfIsFile := entry.IncludeParent && len(entry.ModulePath) == entry.FileSegments
	if !bindsFile && !selfIsFile {
		return nil
	}
	parts := make([]string, len(entry.ModulePath))
	for i, seg := range entry.ModulePath {
		parts[i] = ast.ImportNodeName(seg)
	}
	path := strings.Join(parts, ast.PathSeparator)
	if entry.FileSegments > 0 {
		path = importPathText(entry.ModulePath, entry.FileSegments)
	}
	hint := fmt.Sprintf("list the items to re-export, as in `pub import %s.{name, Type}`, or have importers import `%s` directly", path, path)
	if selfIsFile {
		hint = fmt.Sprintf("remove `self` to re-export only the listed items, or have importers import `%s` directly", path)
	}
	return ParseError{
		Line:    at.Line,
		Col:     at.Col,
		Message: fmt.Sprintf("`%s` is a file, and a file cannot be re-exported", parts[len(parts)-1]),
		Hints:   []string{hint},
	}
}

func inferredGoImportAlias(importPath string) string {
	importPath = strings.TrimSuffix(importPath, "/")
	if importPath == "" {
		return ""
	}
	if idx := strings.LastIndex(importPath, "/"); idx >= 0 {
		return importPath[idx+1:]
	}
	return importPath
}

// makeImportNode creates an *Ident or *TypeIdent from a token, preserving position.
func (p *Parser) makeImportNode(t token.Token) ast.Node {
	if t.Type == token.DOTDOT {
		return &ast.Ident{Name: t.Lexeme, Line: t.Line, Col: t.Col}
	}
	if t.Type == token.TYPE_IDENT {
		return &ast.TypeIdent{Name: t.Lexeme, Line: t.Line, Col: t.Col}
	}
	return &ast.Ident{Name: t.Lexeme, Line: t.Line, Col: t.Col}
}

func isImportPathSegment(t token.Token) bool {
	if t.Type == token.IDENT || t.Type == token.TYPE_IDENT || t.Type == token.DOTDOT {
		return true
	}
	// A comment is never a segment, whatever its text: `import///A` has
	// no path.
	switch t.Type {
	case token.COMMENT, token.DOC_COMMENT, token.TEST_PROMPT:
		return false
	}
	lex := t.Lexeme
	if lex == "" {
		return false
	}
	for i := 0; i < len(lex); i++ {
		ch := lex[i]
		ok := ch == '_' || ch >= 'a' && ch <= 'z' || ch >= 'A' && ch <= 'Z' || i > 0 && ch >= '0' && ch <= '9'
		if !ok {
			return false
		}
	}
	first := lex[0]
	return first == '_' || first >= 'a' && first <= 'z' || first >= 'A' && first <= 'Z'
}

// parseImportBlock parses the brace block form:
//
//	import {
//	  entry1
//	  entry2
//	}
//
// Entries are separated by newlines and terminated by `}` — one entry per
// line, no commas (the analog of Go's `import ( ... )`). Each entry has the
// same shape as a standalone import (path, optional alias, optional selective
// names). The opening `import` keyword has already been consumed by the caller
// (parseImportStmt).
//
// A comma between entries is rejected with a helpful message: commas belong to
// the per-import selective list (`mod.{a, b}` — selecting names out of a
// module), not to listing modules in a block.
func (p *Parser) parseImportBlock(importTok token.Token) (ast.Node, error) {
	var entries []*ast.ImportStmt
	var endTrivia []ast.Trivia
	for {
		// Leading comments/blanks above the next entry (also consumes the
		// newline separators the old skipNewlines handled).
		leading := p.collectLeadingTrivia()
		if p.atEnd() || p.peek().Type == token.END {
			// Trivia sitting between the last entry and the `end` has no
			// entry to attach to — stash it on the block so it survives.
			endTrivia = leading
			break
		}
		entry, err := p.parseImportEntry(importTok)
		if err != nil {
			return nil, err
		}
		var parsedEntries []*ast.ImportStmt
		switch v := entry.(type) {
		case *ast.ImportStmt:
			parsedEntries = []*ast.ImportStmt{v}
		case *ast.ImportBlock:
			parsedEntries = v.Entries
		default:
			return nil, errorAt(importTok.Line, importTok.Col, "unexpected node in import block")
		}
		if len(parsedEntries) == 0 {
			return nil, errorAt(importTok.Line, importTok.Col, "empty import entry")
		}
		trailing := p.collectTrailingComment(parsedEntries[len(parsedEntries)-1].LineNum())
		attachTrivia(parsedEntries[0], leading, nil)
		parsedEntries[len(parsedEntries)-1].Trailing = append(parsedEntries[len(parsedEntries)-1].Trailing, trailing...)
		entries = append(entries, parsedEntries...)
		if !p.atEnd() && p.peek().Type == token.COMMA {
			return nil, errorAt(p.peek().Line, p.peek().Col, "import blocks are newline-separated, not comma-separated — put each entry on its own line")
		}
	}

	if _, err := p.expectEnd(importTok, "the import block"); err != nil {
		return nil, err
	}

	return &ast.ImportBlock{
		Entries:   entries,
		EndTrivia: endTrivia,
		Line:      importTok.Line,
		Col:       importTok.Col,
	}, nil
}

// parseTypeDef parses a distinct-type wrapper or zero-sized marker:
//
//	type Foo Inner   → distinct over Inner
//	type Foo (A, B)  → tuple-distinct
//	type Foo         → zero-sized
//
// Struct (`{ name: T, ... }`) and enum (`{ A | B }`) shapes have their own
// top-level keywords (`struct`, `enum`) and entry points; encountering a
// brace body here is a parse error with a hint pointing at those keywords.
//
// `opaque` is true when the declaration was prefixed with `opaque`
// (`pub opaque type Foo Int`). The flag is preserved on the TypeDef node;
// the analyzer rejects opaque-on-zero-sized at the declaration site.
func (p *Parser) parseTypeDef(public bool, opaque bool) (ast.Node, error) {
	tok := p.peek()
	subtype := tok.Type == token.SUBTYPE
	keyword := "type"
	if subtype {
		keyword = "subtype"
	}
	p.advance() // consume TYPE or SUBTYPE

	name, nameTok, err := p.parseQualifiedTypeDeclName(keyword)
	if err != nil {
		return nil, err
	}

	// `type Tagged<T> (String, T)`: the inner type may name the
	// parameters.
	typeParams, err := p.parseTypeParams()
	if err != nil {
		return nil, err
	}

	// `type X = T`, as other languages write an alias or a newtype: say so
	// at the `=` rather than report it as unexpected.
	if !p.atEnd() && p.peek().Type == token.EQ && p.peek().Line == p.tokens[p.pos-1].Line {
		eq := p.peek()
		return nil, errorAt(eq.Line, eq.Col, "a type has no `=`: write `type X T`")
	}

	// Check for optional inner type, on the line the name ends on. The
	// name may be on a line after `type` (`type` then `Meters Int`), and
	// the formatter joins them.
	var innerTypeExpr ast.TypeExpr
	if !p.atEnd() && p.peek().Type == token.LBRACE && p.peek().Line == p.tokens[p.pos-1].Line && p.braceOpensStruct(0) {
		return nil, errorAt(p.peek().Line, p.peek().Col, "a type over an anonymous struct is a struct: write `struct %s` with one field per line and `end`", name)
	}
	if !p.atEnd() && (p.peek().Type == token.TYPE_IDENT || p.peek().Type == token.IDENT || p.peek().Type == token.LPAREN || p.peek().Type == token.HASH) &&
		p.peek().Line == p.tokens[p.pos-1].Line {
		typeExpr, err := p.parseTypeAnnotation()
		if err != nil {
			return nil, err
		}
		innerTypeExpr = typeExpr
	}

	var items []ast.Node
	var endTrivia []ast.Trivia
	var closeTok token.Token
	hasBody := false
	if !p.atEnd() && p.peek().Type == token.LBRACE && p.pos > 0 && p.peek().Line == p.tokens[p.pos-1].Line {
		return nil, errorAt(p.peek().Line, p.peek().Col, "distinct `type` declarations do not take bodies; put constructors and helpers beside the type")
	}

	if subtype && innerTypeExpr == nil {
		return nil, errorAt(nameTok.Line, nameTok.Col, "`subtype %s` names the type it narrows: `subtype %s Int when fn n -> n > 0`", name, name)
	}
	if innerTypeExpr == nil && len(typeParams) > 0 {
		return nil, errorAt(typeParams[0].Line, typeParams[0].Col, "zero-sized `type %s` takes no type parameters: it has no value for them to describe", name)
	}

	// `subtype Sorted<T> List<T> where T: Comparable when ...`: bounds on the
	// type parameters, on the line the inner type ends on, before a rule.
	var whereClauses []ast.WhereConstraint
	if !p.atEnd() && p.peek().Type == token.WHERE && innerTypeExpr != nil && p.peek().Line == p.tokens[p.pos-1].Line {
		if len(typeParams) == 0 {
			return nil, errorAt(p.peek().Line, p.peek().Col, "`where` bounds a type parameter, and `%s %s` declares none", keyword, name)
		}
		whereClauses, err = p.parseWhereClause()
		if err != nil {
			return nil, err
		}
	}

	rule, ruleTok, err := p.parseRefinementRule()
	if err != nil {
		return nil, err
	}
	if rule != nil && innerTypeExpr == nil {
		return nil, errorAt(ruleTok.Line, ruleTok.Col, "zero-sized `type %s` has no value for a `when` rule to check: a validated type names the type it wraps, `type %s String when ...`", name, name)
	}
	// `subtype PositiveInt NonNegativeInt and NonZeroInt when ...`: a
	// subtype's parents, the first its inner type. A `type` over `A and B`
	// wraps the intersection, which is its inner type.
	var moreParents []ast.TypeExpr
	if conj, isConj := innerTypeExpr.(*ast.ConjunctionType); isConj && subtype {
		innerTypeExpr, moreParents = conj.Members[0], conj.Members[1:]
	}

	return &ast.TypeDef{
		Subtype:       subtype,
		Rule:          rule,
		RuleLine:      ruleTok.Line,
		RuleCol:       ruleTok.Col,
		Name:          name,
		Public:        public,
		Opaque:        opaque,
		TypeParams:    typeParams,
		InnerTypeExpr: innerTypeExpr,
		MoreParents:   moreParents,
		WhereClauses:  whereClauses,
		HasBody:       hasBody,
		Items:         items,
		EndTrivia:     endTrivia,
		Line:          tok.Line,
		Col:           nameTok.Col,
		EndLine:       closeTok.Line,
		EndCol:        closeTok.Col,
	}, nil
}

func (p *Parser) parseTypeDefOrForeignBinding(public bool, opaque bool) (ast.Node, error) {
	save := p.pos
	typeTok := p.peek()
	p.advance() // consume TYPE
	name, localTok, err := p.parseQualifiedTypeDeclName("type")
	if err != nil {
		return nil, err
	}
	p.skipSignatureSeparators()
	if p.peekIsContextual("go") {
		if p.peekAt(1).Type != token.LBRACE {
			foreignAlias, foreignName, aliasTok, goNameTok, err := p.parseGoSelectorBinding()
			if err != nil {
				return nil, err
			}
			return &ast.ExternType{
				Name:             name,
				Public:           public,
				Opaque:           opaque,
				Line:             typeTok.Line,
				Col:              localTok.Col,
				ForeignAlias:     foreignAlias,
				ForeignName:      foreignName,
				ForeignAliasLine: aliasTok.Line,
				ForeignAliasCol:  aliasTok.Col,
				ForeignNameLine:  goNameTok.Line,
				ForeignNameCol:   goNameTok.Col,
			}, nil
		}
		return nil, errorAt(p.peek().Line, p.peek().Col, "a type has no `go { ... }` body; bind a Go type with `opaque type Name go alias.Symbol`, where a `gopkg` declaration introduces `alias`")
	}
	if p.peekIsContextual("from") {
		return nil, errorAt(p.peek().Line, p.peek().Col, "Go-backed types use `go package.Type` bindings")
	}
	p.pos = save
	return p.parseTypeDef(public, opaque)
}

// parseStructDef parses: [pub ][opaque ]struct Name[<TypeParams>], its fields
// on the lines below and `end`. The STRUCT token has not been consumed yet;
// this function advances past it and delegates the body to parseStructBody.
func (p *Parser) parseStructDef(public bool, opaque bool) (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume STRUCT

	name, nameTok, err := p.parseQualifiedTypeDeclName("struct")
	if err != nil {
		return nil, err
	}

	var typeParams []ast.TypeParam
	if !p.atEnd() && p.peek().Type == token.LT {
		params, err := p.parseTypeParams()
		if err != nil {
			return nil, err
		}
		typeParams = params
	}

	whereClauses, err := p.parseOptionalWhereClauseAfterHeader()
	if err != nil {
		return nil, err
	}

	return p.parseStructBody(public, opaque, name, typeParams, whereClauses, tok.Line, nameTok.Col)
}

// parseEnumDef parses: [pub ][opaque ]enum Name[<TypeParams>], its variants
// on the lines below and `end`. The ENUM token has not been consumed yet;
// this function advances past it and delegates the body to parseEnumBody.
func (p *Parser) parseEnumDef(public bool, opaque bool) (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume ENUM

	name, nameTok, err := p.parseQualifiedTypeDeclName("enum")
	if err != nil {
		return nil, err
	}

	var typeParams []ast.TypeParam
	if !p.atEnd() && p.peek().Type == token.LT {
		params, err := p.parseTypeParams()
		if err != nil {
			return nil, err
		}
		typeParams = params
	}

	whereClauses, err := p.parseOptionalWhereClauseAfterHeader()
	if err != nil {
		return nil, err
	}

	return p.parseEnumBody(public, opaque, name, typeParams, whereClauses, tok.Line, nameTok.Col)
}

// parseStructBody parses the brace body of a struct declaration —
// newline-separated items:
//
//   - field: name: Type [= default]
//   - after every field, at most one refinement rule: when <rule>
//
// The keyword and name (and any type params) have already been consumed;
// the LBRACE is the next token. Returns *ast.StructDef. `opaque`
// propagates the `opaque` qualifier so the analyzer can reject
// opaque-on-struct at the declaration site (plan A.9). Enum variant-shaped
// items are rejected — they belong in enums.
func (p *Parser) parseStructBody(public bool, opaque bool, name string, typeParams []ast.TypeParam, whereClauses []ast.WhereConstraint, line, col int) (ast.Node, error) {
	open := token.Token{Line: line, Col: col}
	if p.atEmptyBody() {
		p.advance() // consume END
		if err := p.rejectRuleAfterStructEnd(); err != nil {
			return nil, err
		}
		return &ast.StructDef{Name: name, Public: public, Opaque: opaque, TypeParams: typeParams, WhereClauses: whereClauses, Line: line, Col: col}, nil
	}
	if err := p.headerEnds("a struct's fields"); err != nil {
		return nil, err
	}
	// Plain separators only — preserve COMMENT / BLANK_LINE so the first
	// field can capture them as LeadingComments (or the StructDef as
	// EndTrivia if the body is comment-only).
	p.skipSeparatorsOnly()

	var fields []ast.StructField
	var items []ast.Node
	var endTrivia []ast.Trivia
	var rule ast.Node
	var ruleTok token.Token
	var ruleLeading, ruleTrailing []ast.Trivia
	for !p.atEnd() && p.peek().Type != token.END {
		// Collect any COMMENT / BLANK_LINE trivia sitting before the
		// next member. If `end` follows, the trivia belongs to
		// StructDef.EndTrivia (trailing in-body); otherwise it becomes
		// the next member's LeadingComments (inter-field comment).
		var leading []ast.Trivia
		t := p.peek().Type
		if t == token.COMMENT || t == token.BLANK_LINE {
			leading = p.collectEndOfBodyTrivia()
			if !p.atEnd() && p.peek().Type == token.END {
				endTrivia = leading
				break
			}
		}

		// Doc comments belong to the next member.
		doc := p.collectDocComments()
		if err := p.rejectDecorator(); err != nil {
			return nil, err
		}
		attachedTests, attachedDoc, attachedLeading, err := p.parseAttachedTestPromptsAndDoc()
		if err != nil {
			return nil, err
		}
		doc = mergeDocComments(doc, attachedDoc)
		leading = append(leading, attachedLeading...)

		tk := p.peek()
		if rule != nil {
			// The rule is the body's last item: a field or a second rule
			// below it is out of place.
			if tk.Type == token.WHEN {
				return nil, errorAt(tk.Line, tk.Col, "a struct has one `when` rule")
			}
			return nil, errorAt(ruleTok.Line, ruleTok.Col, "a struct's `when` rule comes after every field")
		}
		if tk.Type == token.WHEN && p.peekAt(1).Type == token.COLON {
			// `when:` is a field named by the keyword, not the rule.
			return nil, keywordAsName(tk, "a field")
		}
		if tk.Type == token.WHEN {
			if doc != "" {
				return nil, errorAt(tk.Line, tk.Col, "a struct's `when` rule takes no doc comment: document the struct")
			}
			if err := rejectAttachedTestsOnNonDeclaration(attachedTests, "a struct's `when` rule"); err != nil {
				return nil, err
			}
			rule, ruleTok, err = p.parseWhenRule()
			if err != nil {
				return nil, err
			}
			ruleLeading = leading
			ruleTrailing = p.collectCommentOnLine(p.prevLine())
			if next := p.peek(); !p.atEnd() && next.Line == p.prevLine() && next.Type != token.END && next.Type != token.NEWLINE && next.Type != token.SEMICOLON {
				return nil, errorAt(next.Line, next.Col, "a struct's `when` rule ends its line")
			}
			p.skipEnumVariantTrailingSeparators()
			continue
		}
		switch {
		case tk.Type == token.FN || tk.Type == token.PUB || p.startsHostDecl() || tk.Type == token.ONCE:
			if _, err := p.parseTypeBodyItem(); err != nil {
				return nil, err
			}
			return nil, errorAt(tk.Line, tk.Col, "struct bodies hold only fields")
		case tk.Type == token.TEST || p.atGroupStart() || p.startsConformanceLine():
			if _, err := p.parseTypeBodyItem(); err != nil {
				return nil, err
			}
			return nil, errorAt(tk.Line, tk.Col, "struct bodies hold only fields")
		case tk.Type == token.TYPE_IDENT:
			return nil, errorAt(tk.Line, tk.Col, "variants are not allowed in a struct body — variants belong in an enum body")
		case tk.Type == token.IDENT:
			// Bare field — parsed below.
		default:
			if p.peekAt(1).Type == token.COLON {
				if err := keywordAsName(tk, "a field"); err != nil {
					return nil, err
				}
			}
			return nil, errorAt(tk.Line, tk.Col, "expected field name in struct `%s` body, got %s", name, tokenShown(tk))
		}

		if err := rejectAttachedTestsOnNonDeclaration(attachedTests, "a struct field"); err != nil {
			return nil, err
		}

		// Expect field name (IDENT)
		if p.atEnd() || p.peek().Type != token.IDENT {
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected field name in struct definition")
		}
		fieldStart := p.pos
		fieldTok := p.peek()
		fieldName := fieldTok.Lexeme
		p.advance() // consume IDENT

		// `name: Type`, `name: Type = default`, or `name = default`, whose
		// type the checker takes from the default (spec §4 *Structs*).
		var fieldTypeExpr ast.TypeExpr
		switch {
		case !p.atEnd() && p.peek().Type == token.COLON:
			p.advance() // consume COLON
			fieldTypeExpr, err = p.parseTypeAnnotation()
			if err != nil {
				return nil, err
			}
		case !p.atEnd() && p.peek().Type == token.EQ:
		default:
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected ':' after field name '%s'", fieldName)
		}

		// Optional default value: = expr
		var defaultExpr ast.Node
		if !p.atEnd() && p.peek().Type == token.EQ {
			p.advance() // consume '='
			defaultExpr, err = p.parseExpr(1)
			if err != nil {
				return nil, err
			}
		}

		fieldSpan := p.spanSince(fieldStart)
		trailing := p.collectCommentOnLine(p.prevLine())
		fields = append(fields, ast.StructField{SpanCarrier: ast.SpanCarrier{Span: fieldSpan}, Name: fieldName, TypeAnnotation: fieldTypeExpr, Default: defaultExpr, LeadingComments: leading, Trailing: trailing, Doc: doc, Line: fieldTok.Line, Col: fieldTok.Col})

		// A struct body is a newline-separated list of fields (spec §4):
		// anything but a separator or `end` after a field on its line is a
		// second item on that line. A comma keeps its own error at the top
		// of the next iteration.
		if next := p.peek(); !p.atEnd() && next.Line == p.prevLine() && next.Type != token.END && next.Type != token.NEWLINE && next.Type != token.SEMICOLON && next.Type != token.COMMA {
			return nil, errorAt(next.Line, next.Col, "struct fields are newline- or semicolon-separated")
		}

		// Skip newline/semicolon separators only — items are
		// newline-separated, so a stray comma errors at the top of the
		// next iteration. Trivia (COMMENT/BLANK_LINE) after the
		// separators is handled at the top of the next iteration too.
		p.skipEnumVariantTrailingSeparators()
	}

	if _, err := p.expectEnd(open, "the struct"); err != nil {
		return nil, err
	}
	if err := p.rejectRuleAfterStructEnd(); err != nil {
		return nil, err
	}

	return &ast.StructDef{Name: name, Public: public, Opaque: opaque, TypeParams: typeParams, WhereClauses: whereClauses, Fields: fields, Items: items, EndTrivia: endTrivia, Rule: rule, RuleLine: ruleTok.Line, RuleCol: ruleTok.Col, RuleLeading: ruleLeading, RuleTrailing: ruleTrailing, Line: line, Col: col}, nil
}

// rejectRuleAfterStructEnd refuses a `when` on the line a struct's `end`
// ends on: a struct's rule is its body's last item (spec §4 *Subtypes*).
func (p *Parser) rejectRuleAfterStructEnd() error {
	if p.atEnd() || p.peek().Type != token.WHEN || p.pos == 0 || p.peek().Line != p.tokens[p.pos-1].Line {
		return nil
	}
	when := p.peek()
	return errorAt(when.Line, when.Col, "a struct's `when` rule goes inside its body, after its fields")
}

// parseRefinementRule parses a `type`'s refinement rule, on the line its
// header ends on (parseWhenRule). It answers nil and a zero token when no
// `when` follows on that line.
func (p *Parser) parseRefinementRule() (ast.Node, token.Token, error) {
	if p.atEnd() || p.peek().Type != token.WHEN || p.pos == 0 || p.peek().Line != p.tokens[p.pos-1].Line {
		return nil, token.Token{}, nil
	}
	return p.parseWhenRule()
}

// parseWhenRule parses a refinement's rule at its `when`: the keyword and
// the function the rule is, a lambda or a function's name (spec §4
// *Subtypes*). A `type` writes it after its header, a struct as
// its body's last item.
func (p *Parser) parseWhenRule() (ast.Node, token.Token, error) {
	when := p.peek()
	p.advance() // consume WHEN
	if p.atEnd() || p.peek().Line != when.Line || p.peek().Type == token.NEWLINE || p.peek().Type == token.SEMICOLON || p.peek().Type == token.EOF {
		return nil, token.Token{}, errorAt(when.Line, when.Col, "`when` on a type declaration takes the rule its values satisfy, a function to Bool: `when fn x -> x > 0` or `when is_valid`")
	}
	rule, err := p.parseExpr(1)
	if err != nil {
		return nil, token.Token{}, err
	}
	return rule, when, nil
}

// parseTypeAlias parses a type alias: typealias Name Target
func (p *Parser) parseTypeAlias(public bool) (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume TYPEALIAS

	name, nameTok, err := p.parseQualifiedTypeDeclName("typealias")
	if err != nil {
		return nil, err
	}

	// `typealias Pair<T> (T, T)`: the target may name the parameters.
	typeParams, err := p.parseTypeParams()
	if err != nil {
		return nil, err
	}
	// `typealias X = T`, as other languages write it: say so at the `=`
	// rather than report it as a missing type name.
	if !p.atEnd() && p.peek().Type == token.EQ {
		eq := p.peek()
		return nil, errorAt(eq.Line, eq.Col, "a typealias has no `=`: write `typealias X T`")
	}

	// Expect target type directly after the name (no `=` separator —
	// typealias declarations mirror `type Name Inner`). Two shapes:
	//   - single type: `typealias Foo Bar`        → TargetTypeExpr
	//   - bound list:  `typealias Foo A and B`    → Bounds
	first, err := p.parseSingleTypeAnnotation()
	if err != nil {
		return nil, err
	}

	// `and` after the first type means this is a bound alias — collect the
	// rest of the chain. The single-type form leaves Bounds empty.
	if !p.atEnd() && p.peek().Type == token.AND {
		bounds := []ast.TypeExpr{first}
		for !p.atEnd() && p.peek().Type == token.AND {
			p.advance() // consume AND
			next, err := p.parseSingleTypeAnnotation()
			if err != nil {
				return nil, err
			}
			bounds = append(bounds, next)
		}
		var targetText []string
		for _, b := range bounds {
			targetText = append(targetText, b.TypeString())
		}
		where, err := p.parseAliasTail(name, typeParams, strings.Join(targetText, " and "))
		if err != nil {
			return nil, err
		}
		return &ast.TypeAlias{
			Name:         name,
			Public:       public,
			Bounds:       bounds,
			TypeParams:   typeParams,
			WhereClauses: where,
			Line:         tok.Line,
			Col:          nameTok.Col,
		}, nil
	}

	where, err := p.parseAliasTail(name, typeParams, first.TypeString())
	if err != nil {
		return nil, err
	}
	return &ast.TypeAlias{
		Name:           name,
		Public:         public,
		TargetTypeExpr: first,
		TypeParams:     typeParams,
		WhereClauses:   where,
		Line:           tok.Line,
		Col:            nameTok.Col,
	}, nil
}

// parseAliasTail parses what may follow a typealias's target on its line:
// a `where` clause over its type parameters. A `when` there is an error:
// an alias is its target, and a rule makes a subtype.
func (p *Parser) parseAliasTail(name string, typeParams []ast.TypeParam, target string) ([]ast.WhereConstraint, error) {
	var where []ast.WhereConstraint
	if !p.atEnd() && p.peek().Type == token.WHERE && p.peek().Line == p.tokens[p.pos-1].Line {
		if len(typeParams) == 0 {
			return nil, errorAt(p.peek().Line, p.peek().Col, "`where` bounds a type parameter, and `typealias %s` declares none", name)
		}
		var err error
		if where, err = p.parseWhereClause(); err != nil {
			return nil, err
		}
	}
	if !p.atEnd() && p.peek().Type == token.WHEN && p.peek().Line == p.tokens[p.pos-1].Line {
		when := p.peek()
		return nil, errorAt(when.Line, when.Col, "a typealias has no rule, since it is its target under another name: for the values of %s that satisfy a rule, declare `subtype %s %s when ...`", target, name, target)
	}
	return where, nil
}

// parseStructLit parses a struct literal that names its type or variant,
// `Point{field: value, ...}`, `Shape.Circle{...}`, `.Circle{...}`, after
// the `#` and the name have been consumed; line and col are the `#`.
func (p *Parser) parseStructLit(typeName ast.TypeExpr, line, col int) (ast.Node, error) {
	p.advance() // consume LBRACE
	// Use plain separator-skip (no COMMENT / BLANK_LINE) so a leading
	// trivia run before the first field can land in EndTrivia.
	for !p.atEnd() {
		t := p.peek().Type
		if t == token.NEWLINE || t == token.SEMICOLON {
			p.advance()
		} else {
			break
		}
	}

	var fields, positional []ast.StructFieldVal
	var endTrivia []ast.Trivia
	separated, lastPositional := true, false
	for !p.atEnd() && p.peek().Type != token.RBRACE {
		// Collect trivia before the next field. If `}` follows, it's
		// the literal's EndTrivia; otherwise it becomes the next field's
		// LeadingComments (inter-field comment).
		var leading []ast.Trivia
		t := p.peek().Type
		if t == token.COMMENT || t == token.BLANK_LINE {
			leading = p.collectEndOfBodyTrivia()
			if !p.atEnd() && p.peek().Type == token.RBRACE {
				endTrivia = leading
				break
			}
		}
		// Struct update by spread has NO named form: the spread head
		// already carries the result type, so `Cfg{..base}` would repeat
		// what the compiler knows. Say that rather than "expected field
		// name", which is what a bare `..` used to get here.
		if p.peek().Type == token.DOTDOT {
			return nil, errorAt(p.peek().Line, p.peek().Col, "struct spread `..` has no named form; write `{..base, field: value}` — the spread head carries the type")
		}
		positionalNext := p.positionalStructElement()
		if !separated && (p.peek().Type == token.IDENT || positionalNext) {
			if lastPositional {
				return nil, errorAt(p.peek().Line, p.peek().Col, "expected `,` or `}` after the value")
			}
			return nil, missingFieldComma(p.peek(), fields[len(fields)-1].Name)
		}
		if positionalNext {
			// `Student{&1.first, &1.second}`: a value with no field name.
			// The checker reports it with the named form, which only it
			// can write, since it knows the fields.
			if err := p.doubledComma(); err != nil {
				return nil, err
			}
			start, at := p.pos, p.peek()
			if p.peekAt(1).Type == token.COLON {
				if err := keywordAsName(at, "a field"); err != nil {
					return nil, err
				}
			}
			errs := len(p.errors)
			val, err := p.parseExpr(1)
			if err != nil {
				p.pos, p.errors = start, p.errors[:errs]
				return nil, errorAt(at.Line, at.Col, "expected field name in struct literal")
			}
			positional = append(positional, ast.StructFieldVal{Value: val, LeadingComments: leading,
				Source: p.tokensText(start, p.pos, ""), Line: at.Line, Col: at.Col})
			if separated, err = p.structLitFieldEnd(&positional[len(positional)-1]); err != nil {
				return nil, err
			}
			lastPositional = true
			continue
		}
		lastPositional = false
		fieldTok := p.peek()
		fieldName := fieldTok.Lexeme
		p.advance() // consume IDENT

		// A field's name is followed by its `:`; `name:` alone is
		// `name: name`.
		pun, err := p.fieldColon(fieldTok, typeHead(typeName))
		if err != nil {
			return nil, err
		}
		if !pun {
			p.advance() // consume COLON
		}

		// Parse value expression; `name:` alone is `name: name`.
		var val ast.Node = &ast.Ident{Name: fieldName, Line: fieldTok.Line, Col: fieldTok.Col}
		if !pun && !p.punColonEnds(token.RBRACE) {
			if val, err = p.parseExpr(1); err != nil {
				return nil, err
			}
		}

		fields = append(fields, ast.StructFieldVal{Name: fieldName, Value: val, LeadingComments: leading, Line: fieldTok.Line, Col: fieldTok.Col})
		if separated, err = p.structLitFieldEnd(&fields[len(fields)-1]); err != nil {
			return nil, err
		}
	}

	if p.atEnd() || p.peek().Type != token.RBRACE {
		return nil, p.errorOnLine(line, "expected '}' to close struct literal")
	}
	p.advance() // consume RBRACE

	return &ast.StructLit{TypeName: typeName, Fields: fields, Positional: positional, EndTrivia: endTrivia, Line: line, Col: col}, nil
}

// positionalStructElement reports whether the next element of a named
// struct literal is a value with no field name (`Student{&1.first}`,
// `Point{a.x, 2}`) rather than a field: anything but a name, or a name an
// expression goes on from. A name before `:`, a separator or the closing
// brace is a field, and one before `=` or another name is a field written
// wrong, which the field path reports.
func (p *Parser) positionalStructElement() bool {
	if p.peek().Type != token.IDENT {
		return true
	}
	switch p.peekAt(1).Type {
	case token.COLON, token.COMMA, token.RBRACE, token.NEWLINE, token.SEMICOLON, token.COMMENT,
		token.BLANK_LINE, token.EOF, token.EQ, token.IDENT, token.TYPE_IDENT:
		return false
	}
	return true
}

// atOperandEnd reports whether a `return`, `break` or `continue` has no
// operand: the next token ends the statement. A same-line comment ends it as
// a newline does, so `return // done` is a bare return, and so does the
// bracket or comma that closes an inline branch, as in
// `f((if done then break), x)`.
func (p *Parser) atOperandEnd() bool {
	if p.atEnd() {
		return true
	}
	switch p.peek().Type {
	case token.NEWLINE, token.SEMICOLON, token.RBRACE, token.COMMENT, token.BLANK_LINE, token.END, token.ELSE,
		token.RPAREN, token.RBRACKET, token.COMMA:
		return true
	}
	return false
}

// parseReturn parses a return statement: return [expr]
func (p *Parser) parseReturn() (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume RETURN

	// Bare return if next token is a statement terminator
	if p.atOperandEnd() {
		return &ast.Return{Value: nil, Line: tok.Line, Col: tok.Col}, nil
	}

	value, err := p.parseExpr(1)
	if err != nil {
		return nil, err
	}
	return &ast.Return{Value: value, Line: tok.Line, Col: tok.Col}, nil
}

// parseBreak parses a break statement: break [expr]
func (p *Parser) parseBreak() (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume BREAK

	// Bare break if next token is a statement terminator
	if p.atOperandEnd() {
		return &ast.Break{Value: nil, Line: tok.Line, Col: tok.Col}, nil
	}

	val, err := p.parseExpr(1)
	if err != nil {
		return nil, err
	}
	return &ast.Break{Value: val, Line: tok.Line, Col: tok.Col}, nil
}

// parseContinue parses a continue statement: continue. An expression written
// after it on the same line is kept as Continue.Value for the checker to
// reject; see ast.Continue.
func (p *Parser) parseContinue() (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume CONTINUE
	if p.atOperandEnd() {
		return &ast.Continue{Line: tok.Line, Col: tok.Col}, nil
	}
	val, err := p.parseExpr(1)
	if err != nil {
		return nil, err
	}
	return &ast.Continue{Value: val, Line: tok.Line, Col: tok.Col}, nil
}

// parseEnumPatternPayload parses `(` ... `)` after a variant name in a pattern context.
// Handles simple fast paths (ident binding, wildcard) and the general case of a
// recursive nested pattern (literal, tuple destructure, nested variant).
// Assumes the current token is LPAREN; consumes through the matching RPAREN.
func (p *Parser) parseEnumPatternPayload(variant ast.TypeExpr, line, col int) (ast.Node, error) {
	lparen := p.peek()
	p.advance() // consume LPAREN

	// Fast paths: Variant(ident) / Variant(_) — a single IDENT or UNDERSCORE
	// immediately followed by RPAREN. Populates Binding directly (no recursion).
	if !p.atEnd() && p.peek().Type == token.IDENT && p.peekAt(1).Type == token.RPAREN {
		bindTok := p.peek()
		p.advance() // consume IDENT
		p.advance() // consume RPAREN
		return &ast.EnumPattern{
			Variant:    variant,
			Binding:    bindTok.Lexeme,
			BindingCol: bindTok.Col,
			Line:       line,
			Col:        col,
		}, nil
	}
	if !p.atEnd() && p.peek().Type == token.UNDERSCORE && p.peekAt(1).Type == token.RPAREN {
		wcTok := p.peek()
		p.advance() // consume UNDERSCORE
		p.advance() // consume RPAREN
		// Keep an explicit WildcardPattern Payload so downstream code can
		// distinguish `Variant(_)` (data-carrying, ignored) from bare
		// `Variant` (no-data variant). Without it the AST would be
		// indistinguishable from a bare-variant pattern.
		return &ast.EnumPattern{
			Variant: variant,
			Payload: &ast.WildcardPattern{Line: wcTok.Line, Col: wcTok.Col},
			Line:    line,
			Col:     col,
		}, nil
	}

	// General case: recursively parse a full pattern for the payload. A
	// variant takes one value (`Rect((w, h))`, `Some(x)`, `Err(_)`), and
	// a variant whose payload is a tuple may be taken apart flat,
	// `.Pos(a, b)`, as it is built flat: the comma-separated patterns are
	// packed into a Flat TuplePattern over the payload. The checker refuses
	// the flat shape over a non-tuple payload ("tuple pattern requires a
	// tuple type, got X") and over a distinct type, whose tuple is taken
	// apart by `Pair(a, b)`.
	var lc listComments
	lc.open(p)
	payload, err := p.parseSinglePattern()
	if err != nil {
		return nil, err
	}
	lc.item(nodeComments(payload))
	p.listAfter(&lc)
	if !p.atEnd() && p.peek().Type == token.COMMA {
		patterns := []ast.Node{payload}
		for !p.atEnd() && p.peek().Type == token.COMMA {
			p.advance() // consume COMMA
			p.listAfter(&lc)
			next, err := p.parseSinglePattern()
			if err != nil {
				return nil, err
			}
			lc.item(nodeComments(next))
			patterns = append(patterns, next)
			p.listAfter(&lc)
		}
		lc.close()
		payload = &ast.TuplePattern{
			Patterns: patterns,
			Flat:     true,
			Line:     lparen.Line,
			Col:      lparen.Col,
		}
	}
	if p.atEnd() || p.peek().Type != token.RPAREN {
		return nil, errorAt(lparen.Line, lparen.Col, "expected ')' in enum pattern")
	}
	if tp, ok := payload.(*ast.TuplePattern); !ok || !tp.Flat {
		// The one payload keeps its comments as the payload list's item,
		// which the formatter writes inside the parentheses.
		lc.close()
	}
	p.advance() // consume RPAREN
	return &ast.EnumPattern{
		Variant: variant,
		Payload: payload,
		Line:    line,
		Col:     col,
	}, nil
}

// parseSelfPattern parses `self(p)`: the implementing type's destructuring
// inside an interface default bounded by `where self: Distinct<T>`, binding
// the wrapped value to p. Its head is the `self` type, so the pattern is the
// variant-shaped one a distinct type's own `Celsius(n)` is. `self` with no
// payload names no value to match.
func (p *Parser) parseSelfPattern() (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume SELF
	if p.atEnd() || p.peek().Type != token.LPAREN {
		return nil, errorAt(tok.Line, tok.Col, "`self` in a pattern takes the wrapped value apart: write `self(x)`")
	}
	return p.parseEnumPatternPayload(&ast.SelfType{Line: tok.Line, Col: tok.Col}, tok.Line, tok.Col)
}

func canStartPatternAssertion(t token.TokenType) bool {
	switch t {
	case token.IDENT, token.UNDERSCORE, token.SELF,
		token.LBRACKET, token.LPAREN, token.HASH, token.PERCENT, token.TYPE_IDENT, token.DOT,
		token.INT, token.FLOAT, token.DECIMAL, token.CODEPOINT_LITERAL, token.MINUS,
		token.STRING_LITERAL, token.TRIPLE_STRING_LITERAL,
		token.RAW_STRING_LITERAL, token.RAW_TRIPLE_STRING_LITERAL:
		return true
	default:
		return false
	}
}

// parseNegativeLiteralPattern parses a negative numeric literal pattern: a
// leading MINUS followed by an INT, FLOAT, or DECIMAL. The current token must
// be the MINUS. Mirrors the negation handling in struct-field patterns so a
// leading '-' is accepted in every pattern position the grammar allows —
// top-level case arms, tuple/list elements, and map values.
func (p *Parser) parseNegativeLiteralPattern() (ast.Node, error) {
	minusTok := p.peek()
	p.advance() // consume MINUS
	next := p.peek()
	switch next.Type {
	case token.INT:
		p.advance()
		lit, err := intLiteral(next)
		if err != nil {
			return nil, err
		}
		return lit.Negated(minusTok.Line, minusTok.Col), nil
	case token.FLOAT:
		p.advance()
		val, err := strconv.ParseFloat(next.Lexeme, 64)
		if err != nil {
			return nil, errorAt(next.Line, next.Col, "invalid float %q", next.Lexeme)
		}
		return &ast.FloatLit{Value: -val, Lexeme: "-" + next.Lexeme, Line: minusTok.Line, Col: minusTok.Col}, nil
	case token.DECIMAL:
		p.advance()
		return decimalLit(next, "-", minusTok.Line, minusTok.Col)
	default:
		return nil, errorAt(minusTok.Line, minusTok.Col, "expected number after '-' in pattern")
	}
}

// parseSinglePattern parses a single pattern element for use in compound patterns (tuples, lists, etc.).
func (p *Parser) parseSinglePattern() (node ast.Node, err error) {
	if err := p.enterNested(); err != nil {
		return nil, err
	}
	defer p.leaveNested()
	start := p.pos
	defer func() {
		if err == nil {
			p.recordSpan(node, start)
		}
	}()
	node, err = p.parseSinglePatternInner()
	if err != nil {
		return nil, err
	}
	if node, err = p.parsePatternOr(node, start); err != nil {
		return nil, err
	}
	return p.parsePatternAs(node, start)
}

// parsePatternOr gathers first, whose tokens began at start, and each `or`
// alternative after it into an OrPattern: `.Circle{r:} or .Square{r:}`. `or`
// binds looser than every pattern construct but `as`. An alternative that is
// itself a parenthesized `or` is spliced in, so `(A or B) or C` is the
// pattern `A or B or C`. Comments after an `or` are the next alternative's
// leading comments.
func (p *Parser) parsePatternOr(first ast.Node, start int) (ast.Node, error) {
	if p.atEnd() || p.peek().Type != token.OR {
		return first, nil
	}
	p.recordSpan(first, start)
	var alts []ast.Node
	add := func(alt ast.Node) {
		if or, ok := alt.(*ast.OrPattern); ok {
			alts = append(alts, or.Alternatives...)
			return
		}
		alts = append(alts, alt)
	}
	add(first)
	for !p.atEnd() && p.peek().Type == token.OR {
		orTok := p.peek()
		p.advance() // consume OR
		var comments []ast.Trivia
		for !p.atEnd() && p.peek().Type == token.COMMENT {
			c := p.peek()
			comments = append(comments, ast.Trivia{Kind: ast.TriviaComment, Text: c.Lexeme, Line: c.Line, Col: c.Col})
			p.advance()
		}
		if p.atEnd() || !p.canStartPattern() {
			return nil, errorAt(orTok.Line, orTok.Col, "expected a pattern after `or`; `A or B` matches a value either pattern matches")
		}
		if err := p.enterNested(); err != nil {
			return nil, err
		}
		altStart := p.pos
		alt, err := p.parseSinglePatternInner()
		p.leaveNested()
		if err != nil {
			return nil, err
		}
		p.recordSpan(alt, altStart)
		if len(comments) > 0 {
			if h, ok := alt.(ast.HasTrivia); ok {
				for _, c := range comments {
					h.AddLeading(c)
				}
			}
		}
		add(alt)
	}
	first0 := p.tokens[start]
	or := &ast.OrPattern{Alternatives: alts, Line: first0.Line, Col: first0.Col}
	p.recordSpan(or, start)
	return or, nil
}

// parsePatternAs wraps pattern, whose tokens began at start, in an AsPattern
// for each `as name` that follows it: `Ok(t) as r`. `as` binds looser than
// every other pattern construct, so it applies to the whole pattern parsed so
// far in this position. A chained `P as a as b` parses, and the checker
// reports it, since both names bind the same value.
func (p *Parser) parsePatternAs(pattern ast.Node, start int) (ast.Node, error) {
	for !p.atEnd() && p.peek().Type == token.AS {
		p.recordSpan(pattern, start)
		asTok := p.peek()
		p.advance() // consume AS
		nameTok := p.peek()
		if p.atEnd() || nameTok.Type != token.IDENT {
			got := "end of input"
			if !p.atEnd() {
				got = fmt.Sprintf("%q", nameTok.Lexeme)
				if nameTok.Type == token.NEWLINE || nameTok.Type == token.BLANK_LINE {
					got = "end of line"
				}
			}
			return nil, errorAt(asTok.Line, asTok.Col, "expected a binding name after `as` in a pattern, got %s; `P as name` binds the whole matched value to name", got)
		}
		p.advance() // consume IDENT
		first := p.tokens[start]
		pattern = &ast.AsPattern{
			Pattern:  pattern,
			Name:     nameTok.Lexeme,
			NameLine: nameTok.Line,
			NameCol:  nameTok.Col,
			Line:     first.Line,
			Col:      first.Col,
		}
		if !p.atEnd() && p.peek().Type == token.OR {
			orTok := p.peek()
			return nil, errorAt(orTok.Line, orTok.Col, "an `as` names the whole `or` pattern, so it goes after the last alternative; to name one alternative, parenthesize it: `(P as %s) or ...`", nameTok.Lexeme)
		}
	}
	return pattern, nil
}

func (p *Parser) parseSinglePatternInner() (ast.Node, error) {
	tok := p.peek()
	switch tok.Type {
	case token.UNDERSCORE:
		p.advance()
		return &ast.WildcardPattern{Line: tok.Line, Col: tok.Col}, nil
	case token.LPAREN:
		// A tuple pattern `(a, b)`, or one pattern in grouping
		// parentheses.
		p.advance() // consume LPAREN
		patterns, err := p.parsePatternList(tok, true)
		if err != nil {
			return nil, err
		}
		if len(patterns) == 1 {
			return patterns[0], nil
		}
		return &ast.TuplePattern{Patterns: patterns, Line: tok.Line, Col: tok.Col}, nil
	case token.HASH, token.PERCENT:
		return nil, p.sigilError(true)
	case token.INT:
		p.advance()
		return intLiteral(tok)
	case token.FLOAT:
		p.advance()
		val, err := strconv.ParseFloat(tok.Lexeme, 64)
		if err != nil {
			return nil, errorAt(tok.Line, tok.Col, "invalid float %q", tok.Lexeme)
		}
		return &ast.FloatLit{Value: val, Lexeme: tok.Lexeme, Line: tok.Line, Col: tok.Col}, nil
	case token.DECIMAL:
		p.advance()
		return decimalLit(tok, "", tok.Line, tok.Col)
	case token.CODEPOINT_LITERAL:
		p.advance()
		return codepointLit(tok), nil
	case token.MINUS:
		return p.parseNegativeLiteralPattern()
	case token.STRING_LITERAL:
		p.advance()
		pat := &ast.StringLit{Value: tok.Lexeme, Line: tok.Line, Col: tok.Col}
		p.recordSpan(pat, p.pos-1)
		if prefixed, ok, err := p.tryParseStringPrefixPattern(pat, tok.Line, tok.Col); err != nil {
			return nil, err
		} else if ok {
			return prefixed, nil
		}
		return pat, nil
	case token.TRIPLE_STRING_LITERAL:
		p.advance()
		pat := &ast.StringLit{Value: tok.Lexeme, Triple: true, Line: tok.Line, Col: tok.Col}
		p.recordSpan(pat, p.pos-1)
		if prefixed, ok, err := p.tryParseStringPrefixPattern(pat, tok.Line, tok.Col); err != nil {
			return nil, err
		} else if ok {
			return prefixed, nil
		}
		return pat, nil
	case token.RAW_STRING_LITERAL:
		p.advance()
		pat := &ast.StringLit{Value: tok.Lexeme, Raw: true, Line: tok.Line, Col: tok.Col}
		p.recordSpan(pat, p.pos-1)
		if prefixed, ok, err := p.tryParseStringPrefixPattern(pat, tok.Line, tok.Col); err != nil {
			return nil, err
		} else if ok {
			return prefixed, nil
		}
		return pat, nil
	case token.RAW_TRIPLE_STRING_LITERAL:
		p.advance()
		pat := &ast.StringLit{Value: tok.Lexeme, Triple: true, Raw: true, Line: tok.Line, Col: tok.Col}
		p.recordSpan(pat, p.pos-1)
		if prefixed, ok, err := p.tryParseStringPrefixPattern(pat, tok.Line, tok.Col); err != nil {
			return nil, err
		} else if ok {
			return prefixed, nil
		}
		return pat, nil
	case token.IDENT, token.PATH:
		if p.peekAt(1).Type == token.DOT && (p.peekAt(2).Type == token.TYPE_IDENT || p.peekAt(2).Type == token.IDENT) {
			p.advance()
			typeExpr, _ := p.parseDottedPatternType(tok)
			return p.parseHeadedPattern(typeExpr, tok.Line, tok.Col)
		}
		if tok.Type == token.PATH {
			return nil, filePathAlone(tok)
		}
		p.advance()
		return &ast.IdentPattern{Name: tok.Lexeme, Line: tok.Line, Col: tok.Col}, nil
	case token.LBRACE:
		// A map pattern, `{"k" => v}` or `{}`, or a struct pattern whose
		// name the position gives, `{x:, y:}`: the first entry says which.
		if p.braceOpensMap(0) {
			return p.parseMapPattern(nil, tok.Line, tok.Col)
		}
		return p.parseStructPatternBody(nil, tok.Line, tok.Col)
	case token.DOT:
		if p.atStructOpen(0) {
			return nil, dotBraceError(tok)
		}
		// Dot-leading variant pattern in nested position (e.g. `Ok(.Obj{...})`).
		if p.peekAt(1).Type != token.TYPE_IDENT {
			return nil, errorAt(tok.Line, tok.Col, "expected variant name after '.'")
		}
		p.advance() // consume DOT
		nameTok := p.peek()
		p.advance() // consume TYPE_IDENT
		dvt := &ast.DotVariantType{Name: nameTok.Lexeme, Line: tok.Line, Col: tok.Col}
		return p.parseHeadedPattern(dvt, tok.Line, tok.Col)
	case token.TYPE_IDENT:
		p.advance()
		// Check for dotted name: Shape.Point, Error.Timeout, or a dotted type
		// name in front of the variant (Probe.Reading.Steady).
		typeExpr, _ := p.parseDottedPatternType(tok)
		return p.parseHeadedPattern(typeExpr, tok.Line, tok.Col)
	case token.LBRACKET:
		return p.parseListPatternBody(nil, tok.Line, tok.Col)
	case token.SELF:
		return p.parseSelfPattern()
	default:
		if tok.Problem != "" {
			return nil, errorAt(tok.Line, tok.Col, "%s", tok.Problem)
		}
		if err := p.doubledComma(); err != nil {
			return nil, err
		}
		if err := keywordAsName(tok, "a binding"); err != nil {
			return nil, err
		}
		return nil, errorAt(tok.Line, tok.Col, "unexpected %s in pattern", tokenShown(tok))
	}
}

func (p *Parser) tryParseStringPrefixPattern(left ast.Node, line, col int) (ast.Node, bool, error) {
	if p.atEnd() || p.peek().Type != token.PLUS {
		return nil, false, nil
	}
	plusTok := p.peek()
	if p.peekAt(1).Type != token.IDENT {
		return nil, false, nil
	}
	p.advance()
	nameTok := p.peek()
	p.advance()
	return &ast.Binary{
		Left:  left,
		Op:    plusTok.Lexeme,
		Right: &ast.IdentPattern{Name: nameTok.Lexeme, Line: nameTok.Line, Col: nameTok.Col},
		Line:  line,
		Col:   col,
	}, true, nil
}

// --- helpers ---

func (p *Parser) peek() token.Token {
	return p.tokens[p.pos]
}

// parseDottedPatternType consumes a pattern's type prefix, which may carry a
// dotted type name in front of the variant: `Steady`, `Reading.Steady`,
// `Probe.Reading.Steady`.
//
// Everything before the last segment names the owner, because a dotted type
// name is one name whose spelling contains a dot — the owner of
// `Probe.Reading.Steady` is `Probe.Reading`, not `Probe` with `Reading` looked
// up inside it. The analyzer resolves that owner by the whole name, so the
// parser's job is only to keep the segments together.
//
// Segments are consumed only while a dot is actually followed by another
// identifier segment, so a dangling dot is left for the caller to report.
//
// Returns the type expression and the final segment's token, whose position is
// the variant's own.
func (p *Parser) parseDottedPatternType(first token.Token) (ast.TypeExpr, token.Token) {
	segments := []token.Token{first}
	for !p.atEnd() && p.peek().Type == token.DOT && (p.peekAt(1).Type == token.TYPE_IDENT || p.peekAt(1).Type == token.IDENT) {
		p.advance() // consume DOT
		segments = append(segments, p.peek())
		p.advance() // consume the segment
	}
	last := segments[len(segments)-1]
	if len(segments) == 1 {
		return &ast.SimpleType{Name: first.Lexeme, Line: first.Line, Col: first.Col}, last
	}
	owner := make([]string, 0, len(segments)-1)
	for _, seg := range segments[:len(segments)-1] {
		owner = append(owner, seg.Lexeme)
	}
	return &ast.QualifiedType{
		Module:     strings.Join(owner, "."),
		ModuleLine: first.Line,
		ModuleCol:  first.Col,
		Path:       pathSegments(first),
		Member:     &ast.SimpleType{Name: last.Lexeme, Line: last.Line, Col: last.Col},
	}, last
}

func (p *Parser) peekAt(offset int) token.Token {
	idx := p.pos + offset
	if idx >= len(p.tokens) {
		return token.Token{Type: token.EOF}
	}
	return p.tokens[idx]
}

func (p *Parser) peekIsContextual(lexeme string) bool {
	return !p.atEnd() && p.peek().Type == token.IDENT && p.peek().Lexeme == lexeme
}

func (p *Parser) advance() {
	p.pos++
}

// tokenEnd returns the position one past the last column of a single-line
// token — its exclusive end. Used to span scope-anchoring constructs whose end
// is the last token of a body rather than a closing delimiter (lambdas,
// case-branch bodies). Multi-line tokens (triple-quoted strings) fall back to
// the token's start: a conservative under-extension that never yields a wrong
// containment (you don't autocomplete inside string content anyway). The real
// fix for that edge — end positions on string tokens — lives in the lexer and
// is not done here.
func tokenEnd(t token.Token) (line, col int) {
	if strings.ContainsRune(t.Lexeme, '\n') {
		return t.Line, t.Col
	}
	return t.Line, t.Col + len(t.Lexeme)
}

func (p *Parser) atEnd() bool {
	return p.pos >= len(p.tokens) || p.tokens[p.pos].Type == token.EOF
}

// skipNewlines steps over NEWLINE, COMMENT, and BLANK_LINE tokens. It is used
// in non-attachment contexts where trivia would otherwise disrupt parsing.
// Attachment-site code must NOT use skipNewlines before trivia collection —
// use collectLeadingTrivia() instead.
func (p *Parser) skipNewlines() {
	for !p.atEnd() {
		switch p.tokens[p.pos].Type {
		case token.NEWLINE, token.SEMICOLON, token.BLANK_LINE:
			p.pos++
		case token.COMMENT:
			if isAttachedCommentTestStart(p.tokens[p.pos]) || isAttachedCommentTestEnd(p.tokens[p.pos]) {
				return
			}
			p.pos++
		default:
			return
		}
	}
}

// parseMapLit parses a map literal, `{key => value, ...}`, or one with
// spreads, `{..base, key => value, ...}`, `{"a" => 1, ..m, ..n}`. pct is
// the `%`, consumed; the cursor is on the `{`.
func (p *Parser) parseMapLit(pct token.Token) (ast.Node, error) {
	p.advance() // consume LBRACE
	opening := p.collectLeadingTrivia()
	lit := &ast.MapLit{Line: pct.Line, Col: pct.Col}
	if !p.atEnd() && p.peek().Type == token.DOTDOT {
		sp, rest, err := p.parseUpdateSpread(opening)
		if err != nil {
			return nil, err
		}
		opening = rest
		lit.Spreads = []ast.Spread{{Head: sp.head, Line: sp.line, Col: sp.col}}
		if !sp.separated {
			if next, ok := p.nextPastTrivia(); ok && next.Type != token.RBRACE {
				return nil, sp.missingComma(next)
			}
		}
	}
	entries, spreads, endTrivia, err := p.parseMapLitEntries(pct.Line, opening, lit.Spreads)
	if err != nil {
		return nil, err
	}
	lit.Entries, lit.Spreads, lit.EndTrivia = entries, spreads, endTrivia
	return lit, nil
}

// parseHeadedPattern parses what follows a pattern's type or variant name,
// already consumed: a payload `(p)`, a list `[...]`, or nothing, which is
// the bare variant. line and col are the name's. A struct, map, set, vector
// or named tuple pattern starts with its shape's symbol (parseHashPattern,
// parsePercentPattern), except a named struct's, `Point{x:, y:}`, which is the
// name and a `{` on its line.
func (p *Parser) parseHeadedPattern(typeExpr ast.TypeExpr, line, col int) (ast.Node, error) {
	if !p.atEnd() && p.peek().Type == token.LBRACE && p.peek().Line == p.tokens[p.pos-1].Line {
		if p.braceOpensMap(0) && p.peekAt(1).Type != token.RBRACE {
			return p.parseMapPattern(typeExpr, line, col)
		}
		return p.parseStructPatternBody(typeExpr, line, col)
	}
	switch {
	case !p.atEnd() && p.peek().Type == token.LPAREN:
		return p.parseEnumPatternPayload(typeExpr, line, col)
	case !p.atEnd() && p.peek().Type == token.LBRACKET:
		return p.parseTypePrefixedListPattern(typeExpr, line, col)
	}
	return &ast.EnumPattern{Variant: typeExpr, Line: line, Col: col}, nil
}

// vectorRestMessage is the error for something other than a name or
// nothing after a vector or set pattern's `..`.
const vectorRestMessage = "the rest of a %s pattern is a name or nothing: `..rest` or `..`"

// discardedRest is the error for a `_` right after a pattern's `..`, or
// nil. A bare `..` already ignores the rest; `.._name` stays, a labeled
// discard as `_name` is. what names the pattern.
func (p *Parser) discardedRest(what string) error {
	if t := p.peek(); !p.atEnd() && t.Type == token.UNDERSCORE {
		return errorAt(t.Line, t.Col, "write `..` to ignore the rest of a %s pattern, not `.._`", what)
	}
	return nil
}

// parseSpreadRest parses what follows a vector or set pattern's `..`
// (consumed): a name, or nothing before a comma or close. what names the
// pattern for the error.
func (p *Parser) parseSpreadRest(spreadTok token.Token, close token.TokenType, what string) (ast.Node, error) {
	if p.bareSpreadEnds(close) {
		return nil, nil
	}
	p.skipNewlines()
	if err := p.discardedRest(what); err != nil {
		return nil, err
	}
	if t := p.peek(); t.Type == token.IDENT {
		p.advance()
		return &ast.IdentPattern{Name: t.Lexeme, Line: t.Line, Col: t.Col}, nil
	}
	return nil, errorAt(spreadTok.Line, spreadTok.Col, vectorRestMessage, what)
}

// parseMapPattern parses a map pattern's braces, `{key => pat, ...}`, after
// `%` (typeName nil) or `%Kvs` (typeName Kvs). The cursor is on the `{`;
// line and col are the pattern's start, the `%`. The key is an arbitrary expression,
// parsed as a map literal's key is.
func (p *Parser) parseMapPattern(typeName ast.TypeExpr, line, col int) (*ast.MapPattern, error) {
	p.advance() // consume LBRACE
	var lc listComments
	lc.open(p)
	p.skipSeparatorsOnly()
	var entries []ast.MapPatternEntry
	for !p.atEnd() && p.peek().Type != token.RBRACE {
		keyNode, err := p.parseExpr(1)
		if err != nil {
			return nil, err
		}
		lc.item(nodeComments(keyNode))
		if p.atEnd() || p.peek().Type != token.FAT_ARROW {
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected '=>' in map pattern")
		}
		p.advance() // consume FAT_ARROW
		valPat, err := p.parseSinglePattern()
		if err != nil {
			return nil, err
		}
		entries = append(entries, ast.MapPatternEntry{Key: keyNode, Pattern: valPat})
		end := p.pos
		if err := p.listSeparators(&lc); err != nil {
			return nil, err
		}
		if !p.commaSince(end) && !p.atEnd() && p.peek().Type != token.RBRACE {
			return nil, missingEntryComma(p.peek())
		}
	}
	if p.atEnd() || p.peek().Type != token.RBRACE {
		return nil, p.errorOnLine(line, "expected '}' in map pattern")
	}
	p.advance() // consume RBRACE
	return &ast.MapPattern{TypeName: typeName, Entries: entries, EndTrivia: lc.end(), Line: line, Col: col}, nil
}

// parseStructPatternBody parses a struct pattern's braces, `{field [: pat],
// ...}`, with the parser on the `{`. typeName is the name before it, or nil
// for an anonymous struct pattern; line and col are the pattern's start.
func (p *Parser) parseStructPatternBody(typeName ast.TypeExpr, line, col int) (ast.Node, error) {
	lbraceLine := p.peek().Line
	p.advance() // consume LBRACE
	var lc listComments
	lc.open(p)
	p.skipSeparatorsOnly()
	var fields []ast.StructPatternField
	separated := true
	for !p.atEnd() && p.peek().Type != token.RBRACE {
		if !separated && p.peek().Type == token.IDENT {
			return nil, missingFieldComma(p.peek(), fields[len(fields)-1].Name)
		}
		if p.peek().Type != token.IDENT {
			if err := p.doubledComma(); err != nil {
				return nil, err
			}
			if err := keywordAsName(p.peek(), "a field"); err != nil {
				return nil, err
			}
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected field name in struct pattern")
		}
		fieldTok := p.peek()
		fieldName := fieldTok.Lexeme
		p.advance()
		spf := ast.StructPatternField{Name: fieldName, NameLine: fieldTok.Line, NameCol: fieldTok.Col, Binding: fieldName, BindingLine: fieldTok.Line, BindingCol: fieldTok.Col}
		pun, err := p.fieldColon(fieldTok, typeHead(typeName))
		if err != nil {
			return nil, err
		}
		if !pun {
			p.advance() // consume COLON
		}
		if !pun && !p.punColonEnds(token.RBRACE) {
			if err := p.parseStructFieldValue(&spf); err != nil {
				return nil, err
			}
		}
		fields = append(fields, spf)
		lc.item(fieldComments(&fields[len(fields)-1].Comments))
		end := p.pos
		if err := p.listSeparators(&lc); err != nil {
			return nil, err
		}
		separated = p.commaSince(end)
	}
	if p.atEnd() || p.peek().Type != token.RBRACE {
		return nil, p.errorOnLine(lbraceLine, "expected '}' in struct pattern")
	}
	if typeName == nil && len(fields) == 0 {
		return nil, errorAt(line, col, "%s", emptyAnonStructMessage)
	}
	lc.close()
	p.advance() // consume RBRACE
	return &ast.StructPattern{TypeName: typeName, Fields: fields, Line: line, Col: col}, nil
}

// parseTypePrefixedMapLit parses a map literal that names a type built on a
// map, `Kvs{key => value, ...}` or `.Obj{...}`, after the name. The cursor
// is on the `{`; line and col are the `%`.
//
// The type name stays attached to the map literal in the AST so the type
// checker can validate K/V against the named type's inner Map<K, V>.
func (p *Parser) parseTypePrefixedMapLit(typeName ast.TypeExpr, line, col int) (ast.Node, error) {
	p.advance() // consume LBRACE
	p.skipSeparatorsOnly()
	entries, spreads, endTrivia, err := p.parseMapLitEntries(line, nil, nil)
	if err != nil {
		return nil, err
	}
	if len(spreads) > 0 {
		return nil, errorAt(spreads[0].Line, spreads[0].Col, "map spread `..` has no named form; write `{..base, key => value}` — the spread head carries the type")
	}
	return &ast.MapLit{TypeName: typeName, Entries: entries, EndTrivia: endTrivia, Line: line, Col: col}, nil
}

// parseTypePrefixedListPattern parses a type-prefixed list pattern:
// TypeName[pat, pat, ..rest]. The LBRACKET is the current token.
//
// Mirrors parseTypePrefixedListLit on the construction side — the
// type name stays attached to the list pattern so the checker can
// route destructuring through a list-payload variant or list-distinct
// type. The body parsing reuses parseListPatternBody, which is also
// the entry point for anonymous list patterns and for nested list
// patterns inside another pattern context.
func (p *Parser) parseTypePrefixedListPattern(typeName ast.TypeExpr, line, col int) (ast.Node, error) {
	return p.parseListPatternBody(typeName, line, col)
}

// parseStructFieldValue parses a struct-pattern field's value (the part after
// `field:`) and stores it on spf. A bare identifier is a rename binding
// (`{x: y}` binds field x to local y); anything else is a full nested pattern
// parsed via parseSinglePattern, so struct / enum / tuple / literal / wildcard
// patterns nest arbitrarily in field position (`{inner: Inner{v: vv}}`). An
// identifier followed by `or` starts an or-pattern, and one followed by `.`
// names a file, as in the variant `{err: sql.Error.Closed}`. The
// COLON has already been consumed. Shared by the typed-struct pattern parser
// (parseTypePrefixedBracePattern) and the case-branch anonymous-struct parser.
func (p *Parser) parseStructFieldValue(spf *ast.StructPatternField) error {
	if !p.atEnd() && p.peek().Type == token.IDENT && p.peekAt(1).Type != token.OR && p.peekAt(1).Type != token.DOT {
		valTok := p.peek()
		p.advance()
		spf.Binding = valTok.Lexeme
		spf.BindingLine = valTok.Line
		spf.BindingCol = valTok.Col
		spf.Pattern = nil
		return nil
	}
	pat, err := p.parseSinglePattern()
	if err != nil {
		return err
	}
	spf.Binding = ""
	spf.BindingLine = 0
	spf.BindingCol = 0
	spf.Pattern = pat
	return nil
}

// parseListPatternBody parses the contents of a list pattern starting
// from the LBRACKET token (which is the current token on entry). The
// typeName argument is nil for anonymous list patterns (`[a, b]`) and
// non-nil for the type-prefixed form (`Arr[a, b]`).
func (p *Parser) parseListPatternBody(typeName ast.TypeExpr, line, col int) (ast.Node, error) {
	openTok := p.peek()
	p.advance() // consume LBRACKET
	var lc listComments
	lc.open(p)
	p.skipListBreaks()
	var heads []ast.Node
	if !p.atEnd() && p.peek().Type == token.RBRACKET {
		p.advance()
		return &ast.ListPattern{TypeName: typeName, Heads: heads, TailSpread: nil, EndTrivia: lc.end(), Line: line, Col: col}, nil
	}
	for {
		p.skipListBreaks()
		p.listAfter(&lc)
		p.skipListBreaks()
		// The comments before `]` are the pattern's EndTrivia.
		if !p.atEnd() && p.peek().Type == token.RBRACKET && (len(heads) > 0 || len(lc.pending) > 0) {
			p.advance()
			return &ast.ListPattern{TypeName: typeName, Heads: heads, TailSpread: nil, EndTrivia: lc.end(), Line: line, Col: col}, nil
		}
		// The spread: `..pat` with no preceding element. Patterns don't
		// have a range operator, so DOTDOT here unambiguously starts it.
		// Elements may follow it (`[first, ..mid, last]`), and then the
		// rest is a name, `_` or nothing.
		if !p.atEnd() && p.peek().Type == token.DOTDOT {
			spreadTok := p.peek()
			p.advance() // consume DOTDOT
			p.skipNewlines()
			var rest ast.Node
			bare := !p.atEnd() && (p.peek().Type == token.RBRACKET || p.peek().Type == token.COMMA)
			if bare {
				// `[first, ..]` or `[first, .., last]`: the rest is
				// ignored.
				rest = &ast.WildcardPattern{Line: spreadTok.Line, Col: spreadTok.Col}
			} else {
				if err := p.discardedRest("list"); err != nil {
					return nil, err
				}
				tail, err := p.parseSinglePattern()
				if err != nil {
					return nil, err
				}
				lc.item(nodeComments(tail))
				rest = tail
			}
			p.listAfter(&lc)
			p.skipListBreaks()
			if !p.atEnd() && p.peek().Type == token.RBRACKET {
				lc.close()
				p.advance()
				return &ast.ListPattern{TypeName: typeName, Heads: heads, TailSpread: rest, BareRest: bare, SpreadLine: spreadTok.Line, SpreadCol: spreadTok.Col, Line: line, Col: col}, nil
			}
			if p.atEnd() || p.peek().Type != token.COMMA {
				return nil, errorAt(openTok.Line, openTok.Col, "expected ']' in list pattern")
			}
			switch rest.(type) {
			case *ast.IdentPattern, *ast.WildcardPattern:
			default:
				return nil, errorAt(spreadTok.Line, spreadTok.Col, "a list pattern's `..` takes a name or nothing when elements follow it")
			}
			return p.parseListPatternTails(&ast.ListPattern{TypeName: typeName, Heads: heads, TailSpread: rest, BareRest: bare, SpreadLine: spreadTok.Line, SpreadCol: spreadTok.Col, Line: line, Col: col}, openTok, &lc)
		}
		pat, err := p.parseSinglePattern()
		if err != nil {
			return nil, err
		}
		lc.item(nodeComments(pat))
		heads = append(heads, pat)
		p.listAfter(&lc)
		p.skipListBreaks()
		if p.atEnd() {
			return nil, errorAt(openTok.Line, openTok.Col, "expected ']' in list pattern")
		}
		if p.peek().Type == token.RBRACKET {
			p.advance()
			return &ast.ListPattern{TypeName: typeName, Heads: heads, TailSpread: nil, EndTrivia: lc.end(), Line: line, Col: col}, nil
		}
		if p.peek().Type != token.COMMA {
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected ',' or ']' in list pattern")
		}
		p.advance()
	}
}

// parseListPatternTails parses the elements after a list pattern's `..`,
// `[first, ..mid, last]`, with the parser on the comma after the rest. They
// are pat's Tails; the comments before `]` are its EndTrivia.
func (p *Parser) parseListPatternTails(pat *ast.ListPattern, openTok token.Token, lc *listComments) (ast.Node, error) {
	for {
		if p.atEnd() {
			return nil, errorAt(openTok.Line, openTok.Col, "expected ']' in list pattern")
		}
		if p.peek().Type == token.RBRACKET {
			pat.EndTrivia = lc.end()
			p.advance()
			return pat, nil
		}
		if p.peek().Type != token.COMMA {
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected ',' or ']' in list pattern")
		}
		p.advance() // consume COMMA
		p.skipListBreaks()
		p.listAfter(lc)
		p.skipListBreaks()
		if !p.atEnd() && p.peek().Type == token.RBRACKET {
			pat.EndTrivia = lc.end()
			p.advance()
			return pat, nil
		}
		if !p.atEnd() && p.peek().Type == token.DOTDOT {
			return nil, errorAt(p.peek().Line, p.peek().Col, "a list pattern takes one `..`")
		}
		elem, err := p.parseSinglePattern()
		if err != nil {
			return nil, err
		}
		lc.item(nodeComments(elem))
		pat.Tails = append(pat.Tails, elem)
		p.listAfter(lc)
		p.skipListBreaks()
	}
}

// parseTypePrefixedListLit parses a type-prefixed list literal:
// TypeName[item, item, ...]. The LBRACKET is the current token.
//
// Mirrors parseTypePrefixedMapLit — the type name stays attached to
// the list literal so the type checker can route construction to a
// list-payload variant or a list-distinct type. List-spread is not
// supported in the type-prefixed form (the inner literal carries the
// full sequence; spread inside a wrapper rarely makes sense).
func (p *Parser) parseTypePrefixedListLit(typeName ast.TypeExpr, line, col int) (ast.Node, error) {
	openTok := p.peek()
	p.advance() // consume LBRACKET
	refuse := "spread `..` has no named form; write `[..base, item]` — the spread head carries the type"
	if st, ok := typeName.(*ast.SimpleType); ok && (st.Name == "List" || st.Name == "Vector" || st.Name == "Set") {
		// `Vector[..v, x]` names the std collection, which a spread
		// does not fix where nothing else does.
		refuse = spreadsAnywhere
	}
	items, endTrivia, spreads, err := p.parseCollectionItems(openTok, token.RBRACKET, "list literal", refuse)
	if err != nil {
		return nil, err
	}
	return &ast.ListLit{TypeName: typeName, Items: items, Spreads: spreads, EndTrivia: endTrivia, Line: line, Col: col}, nil
}

// parseMapLitEntries parses `key => value, ...` entries and `..m` spreads
// up to and including the closing RBRACE, after spreads, those the caller
// parsed already. Caller has already consumed LBRACE and the leading
// whitespace/newlines; opening is the comments it took there. Returns the
// comments that sit between the last entry and `}` as endTrivia, for
// MapLit.EndTrivia. An entry's other comments are its key's ItemComments,
// and a spread's its head's.
func (p *Parser) parseMapLitEntries(line int, opening []ast.Trivia, spreads []ast.Spread) ([]ast.MapEntry, []ast.Spread, []ast.Trivia, error) {
	var entries []ast.MapEntry
	bare := ast.UpdateHole(&ast.MapLit{Spreads: spreads}) != nil
	lc := listComments{pending: commentsOnly(opening)}
	lc.open(p)
	for !p.atEnd() && p.peek().Type != token.RBRACE {
		end := p.pos
		if p.peek().Type == token.DOTDOT {
			// A spread: `..m`, or the bare `..` at a field or key of an
			// update.
			spreadTok := p.peek()
			p.advance() // consume DOTDOT
			head, err := p.spreadHead(spreadTok, token.RBRACE)
			if err != nil {
				return nil, nil, nil, err
			}
			if _, ok := head.(*ast.CurrentValue); ok {
				if bare {
					return nil, nil, nil, errorAt(spreadTok.Line, spreadTok.Col, "map literal takes one bare `..`")
				}
				bare = true
			}
			lc.item(nodeComments(head))
			spreads = append(spreads, ast.Spread{Head: head, At: len(entries), Line: spreadTok.Line, Col: spreadTok.Col})
			end = p.pos
		} else {
			key, err := p.parseExpr(1)
			if err != nil {
				return nil, nil, nil, err
			}
			lc.item(nodeComments(key))
			if p.atEnd() || p.peek().Type != token.FAT_ARROW {
				return nil, nil, nil, errorAt(p.peek().Line, p.peek().Col, "expected '=>' in map literal")
			}
			p.advance() // consume FAT_ARROW
			val, err := p.parseExpr(1)
			if err != nil {
				return nil, nil, nil, err
			}
			entries = append(entries, ast.MapEntry{Key: key, Value: val})
			end = p.pos
		}
		if err := p.listSeparators(&lc); err != nil {
			return nil, nil, nil, err
		}
		if !p.commaSince(end) && !p.atEnd() && p.peek().Type != token.RBRACE {
			return nil, nil, nil, missingEntryComma(p.peek())
		}
	}
	if p.atEnd() || p.peek().Type != token.RBRACE {
		return nil, nil, nil, p.errorOnLine(line, "expected '}' to close map literal")
	}
	p.advance() // consume RBRACE
	return entries, spreads, lc.end(), nil
}

func (p *Parser) parseInterfaceDef(public bool) (ast.Node, error) {
	tok := p.peek()
	p.advance() // consume INTERFACE

	if p.atEnd() || (p.peek().Type != token.TYPE_IDENT && p.peek().Type != token.IDENT) {
		return nil, errorAt(tok.Line, tok.Col, "expected interface name after 'interface'")
	}
	nameTok := p.peek()
	name := nameTok.Lexeme
	p.advance()

	// Optional type parameters: <T, U>
	typeParams, err := p.parseTypeParams()
	if err != nil {
		return nil, err
	}

	whereClauses, err := p.parseOptionalWhereClauseAfterHeader()
	if err != nil {
		return nil, err
	}

	if p.atEmptyBody() {
		closeTok := p.peek()
		p.advance() // consume END
		return &ast.InterfaceDef{Name: name, Public: public, TypeParams: typeParams, WhereClauses: whereClauses, Line: tok.Line, Col: nameTok.Col, EndLine: closeTok.Line, EndCol: closeTok.Col}, nil
	}
	if err := p.headerEnds("an interface's functions"); err != nil {
		return nil, err
	}
	// Use plain separator-skip (no COMMENT/BLANK_LINE consumption) so a
	// trivia-only leading run gets a chance to land in EndTrivia at the
	// top of the loop. The previous `skipNewlines()` here would silently
	// swallow comments before the first member.
	for !p.atEnd() {
		t := p.peek().Type
		if t == token.NEWLINE || t == token.SEMICOLON {
			p.advance()
		} else {
			break
		}
	}

	var methods []ast.InterfaceMethod
	var endTrivia []ast.Trivia
	for !p.atEnd() && p.peek().Type != token.END {
		// Collect trivia before the next member. `end` follows →
		// EndTrivia on the InterfaceDef; another member follows → that
		// method's leading trivia (its embedded TriviaCarrier).
		var leading []ast.Trivia
		t := p.peek().Type
		if t == token.COMMENT || t == token.BLANK_LINE {
			leading = p.collectEndOfBodyTrivia()
			if !p.atEnd() && p.peek().Type == token.END {
				endTrivia = leading
				break
			}
		}
		// Doc comments belong to the next member's Doc slot.
		doc := p.collectDocComments()
		// `open` is a contextual keyword: an IDENT-lexeme match inside
		// the interface body, so it doesn't conflict with identifiers
		// anywhere else. `field` is matched the same way only to explain
		// that an interface declares no fields.
		switch {
		case p.peek().Type == token.IDENT && p.peek().Lexeme == "field":
			return nil, p.interfaceFieldError()
		case p.peek().Type == token.IDENT && p.peek().Lexeme == "open":
			method, err := p.parseInterfaceMethod()
			if err != nil {
				return nil, err
			}
			for _, tr := range leading {
				method.AddLeading(tr)
			}
			method.Trailing = p.collectCommentOnLine(p.prevLine())
			method.Doc = doc
			methods = append(methods, method)
		case p.peek().Type == token.FN:
			// Plain `fn` — a contract member: signature-only = required
			// method; with a body = final default method. `pub fn` /
			// `host fn` below are the inherent-item forms. This is the
			// permanent four-way classification (spec §12).
			method, err := p.parseInterfaceMethod()
			if err != nil {
				return nil, err
			}
			for _, tr := range leading {
				method.AddLeading(tr)
			}
			method.Trailing = p.collectCommentOnLine(p.prevLine())
			method.Doc = doc
			methods = append(methods, method)
		case p.startsHostFuncDecl():
			// Host-backed default: `host fn name(...) -> T` — a contract
			// method whose body the host supplies. (`open host fn` enters
			// via the `open` case above.)
			method, err := p.parseInterfaceMethod()
			if err != nil {
				return nil, err
			}
			for _, tr := range leading {
				method.AddLeading(tr)
			}
			method.Trailing = p.collectCommentOnLine(p.prevLine())
			method.Doc = doc
			methods = append(methods, method)
		case p.peek().Type == token.PUB:
			// `pub` is not an interface-item modifier: a method's visibility is
			// the interface's. (The old inherent-op category `pub` marked is
			// gone — ops are defaults; host-backed defaults are `host fn`.)
			return nil, errorAt(p.peek().Line, p.peek().Col, "'pub' is not allowed on interface methods — a method's visibility is the interface's; drop 'pub' (it becomes a default), or use 'host fn' for a host-backed default")
		default:
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected 'fn', 'open fn' or 'host fn' inside interface body, got %s", tokenShown(p.peek()))
		}
		// An interface body is newline-separated, as every type body is: a
		// second function on a member's last line is an error.
		if next := p.peek(); !p.atEnd() && next.Line == p.prevLine() && next.Type != token.END && next.Type != token.NEWLINE && next.Type != token.SEMICOLON {
			return nil, errorAt(next.Line, next.Col, "interface functions are newline- or semicolon-separated")
		}
		// Consume separators between members but preserve COMMENT /
		// BLANK_LINE so they can be captured at the top of the next
		// iteration (either as EndTrivia if `end` follows, or as the
		// next member's LeadingComments if a member follows).
		for !p.atEnd() {
			t := p.peek().Type
			if t == token.NEWLINE || t == token.SEMICOLON {
				p.advance()
			} else {
				break
			}
		}
	}

	closeTok, err := p.expectEnd(tok, "the interface")
	if err != nil {
		return nil, err
	}

	return &ast.InterfaceDef{Name: name, Public: public, TypeParams: typeParams, WhereClauses: whereClauses, Methods: methods, EndTrivia: endTrivia, Line: tok.Line, Col: nameTok.Col, EndLine: closeTok.Line, EndCol: closeTok.Col}, nil
}

// parseImplBlock parses a top-level `impl` block:
//
//	impl Display for Money          (its functions below, then `end`)
//	impl Iter for Box<T>            (its functions below, then `end`)
//	impl Display for Conn end       (a marker or default-only interface)
//
// Interface implementations name the interface before `for` and the receiver
// after `for`. An optional `<...>` receiver type contributes its generic
// parameters; an optional `where` clause after the receiver narrows the
// implementation. An impl with nothing to write is the one-line empty body,
// `impl Marker for P end`, useful for marker and default-only interfaces.
// Interface implementation bodies hold `fn` / `host fn` items and inherit
// visibility from the interface.
// The cursor is at the IMPL token on entry.
func (p *Parser) parseImplBlock() (ast.Node, error) {
	implTok := p.peek()
	p.advance() // consume IMPL

	// Optional implementation-local generics header: `impl<T, U> ...`.
	generics, err := p.parseTypeParams()
	if err != nil {
		return nil, err
	}

	head, err := p.parseSingleTypeAnnotation()
	if err != nil {
		return nil, err
	}

	if !p.atEnd() && p.peek().Type == token.FOR {
		p.advance() // consume FOR
		receiver, err := p.parseSingleTypeAnnotation()
		if err != nil {
			return nil, err
		}

		whereClauses, err := p.parseOptionalWhereClauseAfterHeader()
		if err != nil {
			return nil, err
		}

		items, endTrivia, closeTok, err := p.parseImplBlockBody("`impl Iface for Type` block", false)
		if err != nil {
			return nil, err
		}

		return &ast.ImplBlock{
			Interface:    head,
			Receiver:     receiver,
			Generics:     generics,
			WhereClauses: whereClauses,
			Items:        items,
			EndTrivia:    endTrivia,
			Line:         implTok.Line,
			Col:          implTok.Col,
			EndLine:      closeTok.Line,
			EndCol:       closeTok.Col,
		}, nil
	}

	if !p.atLineEnd() && !p.atEmptyBody() {
		return nil, errorAt(implTok.Line, implTok.Col, "expected `for Type` in an interface impl declaration, or the end of the line for an inherent impl block")
	}
	items, endTrivia, closeTok, err := p.parseImplBlockBody("`impl Type` block", true)
	if err != nil {
		return nil, err
	}
	return &ast.ImplBlock{
		Receiver:  head,
		Generics:  generics,
		Items:     items,
		EndTrivia: endTrivia,
		Line:      implTok.Line,
		Col:       implTok.Col,
		EndLine:   closeTok.Line,
		EndCol:    closeTok.Col,
	}, nil
}

// parseImplBlockBody parses the `{ ... }` body of an impl block. The cursor is
// positioned at the LBRACE on entry; on success it is left just past the
// closing RBRACE, which is returned for end-position tracking.
func (p *Parser) parseImplBlockBody(blockNoun string, allowPub bool) ([]ast.Node, []ast.Trivia, token.Token, error) {
	var closeTok token.Token
	openTok := p.lastReal()
	if p.atEmptyBody() {
		closeTok = p.peek()
		p.advance() // consume END
		return nil, nil, closeTok, nil
	}
	if err := p.headerEnds("an " + blockNoun + "'s body"); err != nil {
		return nil, nil, closeTok, err
	}
	p.skipSeparatorsOnly()

	var items []ast.Node
	var endTrivia []ast.Trivia
	for !p.atEnd() && p.peek().Type != token.END {
		// Trivia before the next item: `end` follows → EndTrivia; another
		// item follows → that item's leading slot.
		var leading []ast.Trivia
		if t := p.peek().Type; t == token.COMMENT || t == token.BLANK_LINE {
			leading = p.collectEndOfBodyTrivia()
			if !p.atEnd() && p.peek().Type == token.END {
				endTrivia = leading
				break
			}
		}

		doc := p.collectDocComments()

		// The header names the single interface, so removed decorator syntax
		// inside the body is rejected with a targeted message.
		if p.peek().Type == token.AT && p.peekAt(1).Type == token.IMPL {
			return nil, nil, closeTok, errorAt(p.peek().Line, p.peek().Col, "methods inside an %s are plain `fn` items — the block header names the interface, so no `@impl` tag", blockNoun)
		}

		if err := p.rejectDecorator(); err != nil {
			return nil, nil, closeTok, err
		}
		attachedTests, attachedDoc, attachedLeading, err := p.parseAttachedTestPromptsAndDoc()
		if err != nil {
			return nil, nil, closeTok, err
		}
		doc = mergeDocComments(doc, attachedDoc)
		leading = append(leading, attachedLeading...)

		tk := p.peek()
		switch {
		case tk.Type == token.IDENT && tk.Lexeme == "field":
			return nil, nil, closeTok, errorAt(tk.Line, tk.Col, "`field` items are not allowed in an %s", blockNoun)
		case p.startsConformanceLine():
			return nil, nil, closeTok, errorAt(tk.Line, tk.Col, "an %s holds no nested conformance line", blockNoun)
		case tk.Type == token.TEST || p.atGroupStart():
			return nil, nil, closeTok, errorAt(tk.Line, tk.Col, "tests are declarations outside impl blocks")
		case tk.Type == token.ONCE || (tk.Type == token.PUB && p.peekAt(1).Type == token.ONCE):
			if !allowPub {
				return nil, nil, closeTok, errorAt(tk.Line, tk.Col, "interface impl blocks hold only `fn` / `host fn` implementation items; write `once` as a file or inherent impl declaration")
			}
			public := false
			if tk.Type == token.PUB {
				public = true
				p.advance() // consume PUB
			}
			item, err := p.parseOnceBinding(public)
			if err != nil {
				return nil, nil, closeTok, err
			}
			if err := attachTypeBodyItemMeta(item, doc, attachedTests, leading); err != nil {
				return nil, nil, closeTok, err
			}
			if ht, ok := item.(ast.HasTrivia); ok {
				for _, tr := range p.collectCommentOnLine(p.prevLine()) {
					ht.AddTrailing(tr)
				}
			}
			items = append(items, item)
		case tk.Type == token.EXPORT:
			return nil, nil, closeTok, errorAt(tk.Line, tk.Col, "a function in an %s cannot be exported: `export fn` declares a top-level function", blockNoun)
		case tk.Type == token.FN || tk.Type == token.PUB || p.startsHostFuncDecl():
			item, err := p.parseImplBlockItem(allowPub, false, blockNoun)
			if err != nil {
				return nil, nil, closeTok, err
			}
			if err := attachTypeBodyItemMeta(item, doc, attachedTests, leading); err != nil {
				return nil, nil, closeTok, err
			}
			// A comment after the item's last token, on its line, stays
			// with it, as in an interface body.
			if ht, ok := item.(ast.HasTrivia); ok {
				for _, tr := range p.collectCommentOnLine(p.prevLine()) {
					ht.AddTrailing(tr)
				}
			}
			items = append(items, item)
		default:
			return nil, nil, closeTok, errorAt(tk.Line, tk.Col, "an %s body holds only `fn` / `host fn` implementation items, got %s", blockNoun, tokenShown(tk))
		}

		p.skipEnumVariantTrailingSeparators()
	}

	closeTok, err := p.expectEnd(openTok, "the "+blockNoun)
	if err != nil {
		return nil, nil, closeTok, err
	}
	return items, endTrivia, closeTok, nil
}

// startsConformanceLine reports whether the cursor is at the head of removed
// body-level conformance syntax or a current `derive` entry. Removed old
// spellings are still *recognized* here — not to parse them, but so
// parseTypeBodyItem can route them to a targeted error pointing at the current
// syntax (rather than the generic body-loop default).
func (p *Parser) startsConformanceLine() bool {
	tk := p.peek()
	switch {
	case tk.Type == token.IMPL:
		return true
	case tk.Type == token.IDENT && tk.Lexeme == "implements":
		return true
	case tk.Type == token.IDENT && tk.Lexeme == "derive":
		return true
	case tk.Type == token.IDENT && tk.Lexeme == "derives":
		return true
	}
	return false
}

// parseTypeBodyItem rejects declaration forms that used to be admitted inside
// type bodies, with targeted current-syntax diagnostics.
func (p *Parser) parseTypeBodyItem() ([]ast.Node, error) {
	tk := p.peek()
	// `derives Iface` is a plain IDENT sequence. Give it a targeted error.
	if tk.Type == token.IDENT && tk.Lexeme == "derives" {
		return nil, errorAt(tk.Line, tk.Col, "a derived interface conformance is `derive Iface for Type`; `derives` is not a conformance keyword")
	}
	if tk.Type == token.IDENT && tk.Lexeme == "implements" {
		return nil, errorAt(tk.Line, tk.Col, "interface conformance uses `impl`, not `implements`")
	}
	if tk.Type == token.IMPL {
		return nil, errorAt(tk.Line, tk.Col, "interface implementations are written as `impl Iface for Type` blocks outside the type body")
	}
	if tk.Type == token.IDENT && tk.Lexeme == "derive" {
		if p.peekAt(1).Type == token.IMPL {
			return nil, errorAt(tk.Line, tk.Col, "a derived interface conformance is `derive Iface for Type`; `derive impl` is not a conformance keyword")
		}
		return nil, errorAt(tk.Line, tk.Col, "derive declarations are written outside the type body as `derive Iface for Type`")
	}
	if tk.Type == token.PUB && p.peekAt(1).Type == token.IMPL {
		return nil, errorAt(tk.Line, tk.Col, "implementation functions do not take `pub` — visibility comes from the implemented interface")
	}
	if tk.Type == token.TEST || p.atGroupStart() {
		return nil, errorAt(tk.Line, tk.Col, "tests are declarations outside type bodies")
	}
	if tk.Type == token.ONCE || (tk.Type == token.PUB && p.peekAt(1).Type == token.ONCE) {
		return nil, errorAt(tk.Line, tk.Col, "once bindings are declarations outside type bodies")
	}
	if tk.Type == token.FN || p.startsHostDecl() || tk.Type == token.PUB {
		return nil, errorAt(tk.Line, tk.Col, "functions are declarations outside type bodies")
	}
	return nil, errorAt(tk.Line, tk.Col, "type bodies hold only shape items")
}

func (p *Parser) parseDeriveDecl() (ast.Node, error) {
	kwTok := p.peek()
	p.advance() // consume derive

	var generics []ast.TypeParam
	if !p.atEnd() && p.peek().Type == token.LT {
		params, err := p.parseTypeParams()
		if err != nil {
			return nil, err
		}
		generics = params
	}

	ifaces, err := p.parseDeriveInterfaceList(kwTok)
	if err != nil {
		return nil, err
	}
	if p.atEnd() || p.peek().Type != token.FOR {
		return nil, errorAt(kwTok.Line, kwTok.Col, "expected `for` and a receiver type in derive declaration (`derive %s for Type`)", ifaces[0].TypeString())
	}
	p.advance() // consume for
	if p.atEnd() || !canStartTypeAnnotation(p.peek().Type) {
		return nil, errorAt(kwTok.Line, kwTok.Col, "expected receiver type after `for` in derive declaration")
	}
	receiver, err := p.parseSingleTypeAnnotation()
	if err != nil {
		return nil, err
	}
	var options ast.Node
	if !p.atEnd() && p.peek().Type == token.WITH {
		p.advance() // consume with
		if p.atEnd() {
			return nil, errorAt(kwTok.Line, kwTok.Col, "expected derive options expression after `with`")
		}
		options, err = p.parseExpr(1)
		if err != nil {
			return nil, err
		}
	}
	whereClauses, err := p.parseOptionalWhereClauseAfterHeader()
	if err != nil {
		return nil, err
	}
	if !p.atEnd() && p.peek().Type == token.LBRACE {
		return nil, errorAt(p.peek().Line, p.peek().Col, "a `derive` declaration has no body — the impl is synthesized structurally")
	}
	return &ast.ImplConformance{
		Interface:    ifaces[0],
		Interfaces:   ifaces,
		Receiver:     receiver,
		Options:      options,
		Generics:     generics,
		WhereClauses: whereClauses,
		Derive:       true,
		Line:         kwTok.Line,
		Col:          kwTok.Col,
	}, nil
}

func (p *Parser) parseDeriveInterfaceList(kwTok token.Token) ([]ast.TypeExpr, error) {
	if p.atEnd() || !canStartTypeAnnotation(p.peek().Type) {
		return nil, errorAt(kwTok.Line, kwTok.Col, "expected interface name after `derive`")
	}
	ifaceTok := p.peek()
	iface, err := p.parseSingleTypeAnnotation()
	if err != nil {
		return nil, err
	}
	if implInterfaceTypeArgs(iface) {
		return nil, errorAt(ifaceTok.Line, ifaceTok.Col, "a `derive` declaration names the interface by base name only — no type argument (`derive Iter for List<T>`, not `derive Iter<T> for List<T>`)")
	}
	if !p.atEnd() && p.peek().Type == token.COMMA {
		return nil, errorAt(p.peek().Line, p.peek().Col, "derive declarations list one interface at a time — write `derive Iface for Type` on its own line for each interface")
	}
	return []ast.TypeExpr{iface}, nil
}

// implInterfaceTypeArgs reports whether an interface type-expr in an impl
// conformance line or impl block header carries explicit type
// arguments (`Iter<T>`, `mod.Box<T>`), seeing through module qualification.
// Mirrors analysis.implInterfaceHasTypeArgs — base names report false.
func implInterfaceTypeArgs(te ast.TypeExpr) bool {
	switch t := te.(type) {
	case *ast.GenericType:
		return len(t.Params) > 0
	case *ast.QualifiedType:
		return implInterfaceTypeArgs(t.Member)
	}
	return false
}

// attachTypeBodyItemMeta applies the doc comment, attached tests, and leading
// trivia collected at the top of a type-body loop iteration to a parsed fn /
// extern-fn / conformance-line item.
func attachTypeBodyItemMeta(item ast.Node, doc string, attachedTests []ast.AttachedTest, leading []ast.Trivia) error {
	if len(attachedTests) > 0 {
		context := "this type-body item"
		switch item.(type) {
		case *ast.ExternFunc:
			context = "a host fn"
		case *ast.ImplConformance:
			context = "an impl conformance line"
		case *ast.ImplBlock:
			context = "an interface impl block"
		case *ast.OnceBinding:
			context = "a once binding"
		}
		if err := attachDeclarationAttachedTests(item, attachedTests, context); err != nil {
			return err
		}
	}
	if doc != "" {
		switch it := item.(type) {
		case *ast.ImplConformance:
			it.Doc = doc
		default:
			attachDoc(item, doc)
		}
	}
	if hasTrivia, ok := item.(ast.HasTrivia); ok {
		for _, tr := range leading {
			hasTrivia.AddLeading(tr)
		}
	}
	return nil
}

// parseImplBlockItem parses one declaration inside an implementation body.
// Type-body inherent functions allow ordinary `pub fn` / `pub host fn` items;
// `impl Iface for Type { ... }` bodies do not, because their functions inherit
// visibility from the interface named by the block header.
func (p *Parser) parseImplBlockItem(allowPub bool, allowImplQualifier bool, blockNoun string) (node ast.Node, err error) {
	start := p.pos
	defer func() {
		if err == nil {
			p.recordSpan(node, start)
		}
	}()
	public := false
	if p.peek().Type == token.PUB {
		if !allowPub {
			return nil, errorAt(p.peek().Line, p.peek().Col, "methods inside an %s do not take `pub` — visibility is defined by the interface", blockNoun)
		}
		public = true
		p.advance() // consume PUB
		if p.atEnd() {
			return nil, errorAt(p.peek().Line, p.peek().Col, "expected 'fn' or 'host fn' after 'pub' in %s", blockNoun)
		}
	}
	switch p.peek().Type {
	case token.FN:
		return p.parseFuncDef(public, allowImplQualifier)
	case token.IDENT:
		if p.peek().Lexeme != "host" {
			if allowPub {
				return nil, errorAt(p.peek().Line, p.peek().Col, "%s admits only 'fn' / 'pub fn' / 'host fn' / 'pub host fn' declarations here, got %s", blockNoun, tokenShown(p.peek()))
			}
			return nil, errorAt(p.peek().Line, p.peek().Col, "impl block body admits only 'fn' / 'host fn' declarations, got %s", tokenShown(p.peek()))
		}
		// Only `host fn` is admitted — `host type` is a type
		// declaration, not a method, and has no place in a block body.
		if p.peekAt(1).Type != token.FN {
			return nil, errorAt(p.peek().Line, p.peek().Col, "impl block body admits only 'host fn' (not 'host type')")
		}
		return p.parseHost(public, allowImplQualifier)
	case token.EXTERN:
		return nil, errorAt(p.peek().Line, p.peek().Col, "runtime-provided declarations use `host fn`, not `extern fn`")
	default:
		if allowPub {
			return nil, errorAt(p.peek().Line, p.peek().Col, "%s admits only 'fn' / 'pub fn' / 'host fn' / 'pub host fn' declarations here, got %s", blockNoun, tokenShown(p.peek()))
		}
		return nil, errorAt(p.peek().Line, p.peek().Col, "impl block body admits only 'fn' / 'host fn' declarations, got %s", tokenShown(p.peek()))
	}
}

// interfaceFieldError is the error for a `field name: Type` item in an
// interface body: an interface declares functions only. The cursor is at
// the IDENT lexeme "field". When the item is well formed the message
// spells the function requirement that replaces it.
func (p *Parser) interfaceFieldError() error {
	fieldTok := p.peek()
	name, typ := "name", "String"
	if p.pos+2 < len(p.tokens) && p.tokens[p.pos+1].Type == token.IDENT && p.tokens[p.pos+2].Type == token.COLON {
		name = p.tokens[p.pos+1].Lexeme
		save := p.pos
		p.pos += 3
		if te, err := p.parseTypeAnnotation(); err == nil && te != nil {
			typ = te.TypeString()
		}
		p.pos = save
	}
	return errorAt(fieldTok.Line, fieldTok.Col,
		"interfaces declare functions only; replace `field %s: %s` with a function requirement such as `fn %s(value: self) -> %s`",
		name, typ, name, typ)
}

func (p *Parser) parseInterfaceMethod() (m ast.InterfaceMethod, err error) {
	start := p.pos
	defer func() { m.Span = p.spanSince(start) }()
	open := false
	var openTok token.Token
	// `open` is a contextual keyword — IDENT-lexeme match only inside
	// the interface body. Outside that context the identifier `open`
	// stays a regular binding name.
	if !p.atEnd() && p.peek().Type == token.IDENT && p.peek().Lexeme == "open" {
		open = true
		openTok = p.peek()
		p.advance() // consume `open` IDENT
	}
	// Optional `host` → host-backed default (the host provides the body).
	// Combines with `open` (`open host fn` — overridable host default).
	extern := false
	var externTok token.Token
	if !p.atEnd() && isHostToken(p.peek()) {
		extern = true
		externTok = p.peek()
		p.advance() // consume HOST
	} else if !p.atEnd() && p.peek().Type == token.EXTERN {
		return ast.InterfaceMethod{}, errorAt(p.peek().Line, p.peek().Col, "runtime-provided declarations use `host fn`, not `extern fn`")
	}
	if p.atEnd() || p.peek().Type != token.FN {
		return ast.InterfaceMethod{}, errorAt(p.peek().Line, p.peek().Col, "expected 'fn' before method name in interface")
	}
	p.advance() // consume FN

	if p.atEnd() || (p.peek().Type != token.IDENT && p.peek().Type != token.TYPE_IDENT) {
		return ast.InterfaceMethod{}, errorAt(p.peek().Line, p.peek().Col, "expected method name after 'fn' in interface")
	}
	name := p.peek().Lexeme
	line := p.peek().Line
	col := p.peek().Col
	p.advance()

	typeParams, err := p.parseTypeParams()
	if err != nil {
		return ast.InterfaceMethod{}, err
	}

	if p.atEnd() || p.peek().Type != token.LPAREN {
		return ast.InterfaceMethod{}, p.errorOnLine(line, "expected '(' after method name")
	}
	p.advance() // consume LPAREN

	// Reuse the shared function-parameter parser (the same one parseFuncDef
	// uses), so interface method signatures get type annotations, trailing
	// default values, and destructuring uniformly — no bespoke param loop to
	// drift behind it. It stops at RPAREN without consuming it; the LPAREN was
	// already consumed above.
	params, paramsEnd, err := p.parseParamSection(p.peek())
	if err != nil {
		return ast.InterfaceMethod{}, err
	}

	if p.atEnd() || p.peek().Type != token.RPAREN {
		return ast.InterfaceMethod{}, p.errorOnLine(line, "expected ')'")
	}
	p.advance()

	// Optional return type: -> Type
	var returnTypeExpr ast.TypeExpr
	if !p.atEnd() && p.peek().Type == token.ARROW {
		p.advance()
		rt, err := p.parseTypeAnnotation()
		if err != nil {
			return ast.InterfaceMethod{}, err
		}
		returnTypeExpr = rt
	}

	// Optional method-level `where` clause, then an optional default body.
	// Peek past NEWLINE / SEMICOLON for the `where`, but only commit to the
	// skip when one follows — otherwise we'd eat the trailing trivia
	// (comments / blank-lines) that the surrounding interface body wants to
	// capture as EndTrivia.
	bodyStart := p.pos
	for !p.atEnd() {
		t := p.peek().Type
		if t == token.NEWLINE || t == token.SEMICOLON {
			p.advance()
		} else {
			break
		}
	}
	// Method-level `where` clause: `where T: A and B, K: C`. It constrains an
	// in-scope type variable (the interface's own type param or an explicit
	// method-local) for this interface method. A hard keyword, so this can
	// never be confused with a semicolon-separated member or a body statement.
	whereClauses, err := p.parseOptionalWhereClause()
	if err != nil {
		return ast.InterfaceMethod{}, err
	}
	if whereClauses == nil {
		// Rewind so any trailing trivia stays available for the body or
		// for the caller (parseInterfaceDef collects it as EndTrivia when
		// it precedes the `end`).
		p.pos = bodyStart
	}
	var body ast.Node
	if !extern && p.interfaceBodyFollows() {
		block, err := p.parseEndBody(token.Token{Line: line, Col: col}, "an interface function's default body")
		if err != nil {
			return ast.InterfaceMethod{}, err
		}
		body = block
	}

	// A host-backed default (`host fn`) is supplied by the runtime, so it
	// must NOT carry a Nomi body.
	if extern && body != nil {
		return ast.InterfaceMethod{}, errorAt(externTok.Line, externTok.Col, "'host fn %s' is host-backed and cannot have a body", name)
	}

	// `open` names a method overridable, so it needs *some* default to
	// override: a Nomi body (`open fn ...` with its body and `end`) or a host one
	// (`open host fn ...`). On a bare required method it's meaningless.
	if open && body == nil && !extern {
		return ast.InterfaceMethod{}, errorAt(openTok.Line, openTok.Col, "'open' modifier is only valid on interface default methods (those with a body or 'host'); '%s' has no default", name)
	}

	return ast.InterfaceMethod{
		Name: name, TypeParams: typeParams, Params: params, ParamsEndTrivia: paramsEnd, ReturnTypeExpr: returnTypeExpr, Body: body, Open: open, Extern: extern, WhereClauses: whereClauses, Line: line, Col: col,
	}, nil
}

// parseWhereClause parses a method-level `where` clause —
// `where Name: Bound [and Bound]* [, Name: Bound ...]*` — with the WHERE token
// current. Each constraint names a type variable in scope (the enclosing
// interface's type param or an explicit method-local) plus a conjunctive bound
// list, reusing the same `: A and B` form used by generic `where` clauses.
func (p *Parser) parseWhereClause() ([]ast.WhereConstraint, error) {
	p.advance() // consume WHERE
	var clauses []ast.WhereConstraint
	for {
		var (
			name      string
			line, col int
			err       error
		)
		if !p.atEnd() && p.peek().Type == token.SELF {
			// `where self: Display` bounds the implementing type for one
			// interface function; the analyzer rejects it anywhere else.
			tok := p.peek()
			p.advance()
			name, line, col = "self", tok.Line, tok.Col
		} else {
			name, line, col, err = p.parseTypeParamName()
		}
		if err := p.doubledComma(); err != nil {
			return nil, err
		}
		if err != nil {
			return nil, p.errorOnLine(line, "expected a type variable name in `where` clause")
		}
		if p.atEnd() || p.peek().Type != token.COLON {
			return nil, p.errorOnLine(line, "expected ':' after `%s` in `where` clause", name)
		}
		p.advance() // consume COLON
		var bounds []ast.TypeExpr
		for {
			b, err := p.parseSingleTypeAnnotation()
			if err != nil {
				return nil, err
			}
			bounds = append(bounds, b)
			if !p.atEnd() && p.peek().Type == token.OR {
				// A bound of one interface or another lets the body call
				// neither's functions, so there is no such bound.
				orTok := p.peek()
				return nil, errorAt(orTok.Line, orTok.Col,
					"`where` bounds combine with `and`: a type parameter bounded by one interface or another could call neither's functions; declare an interface both implement, or bound on one")
			}
			if p.atEnd() || p.peek().Type != token.AND {
				break
			}
			p.advance() // consume `and`
		}
		clauses = append(clauses, ast.WhereConstraint{Name: name, Bounds: bounds, Line: line, Col: col})
		if p.atEnd() || p.peek().Type != token.COMMA {
			break
		}
		p.advance() // consume COMMA
	}
	return clauses, nil
}

func (p *Parser) parseOptionalWhereClause() ([]ast.WhereConstraint, error) {
	if p.atEnd() || p.peek().Type != token.WHERE {
		return nil, nil
	}
	whereClauses, err := p.parseWhereClause()
	if err != nil {
		return nil, err
	}
	for !p.atEnd() {
		t := p.peek().Type
		if t == token.NEWLINE || t == token.SEMICOLON {
			p.advance()
		} else {
			break
		}
	}
	return whereClauses, nil
}

func (p *Parser) parseOptionalWhereClauseAfterHeader() ([]ast.WhereConstraint, error) {
	if p.atEnd() {
		return nil, nil
	}
	if p.peek().Type == token.WHERE {
		return p.parseOptionalWhereClause()
	}
	start := p.pos
	for !p.atEnd() {
		t := p.peek().Type
		if t == token.NEWLINE || t == token.SEMICOLON {
			p.advance()
		} else {
			break
		}
	}
	if p.atEnd() || p.peek().Type != token.WHERE {
		p.pos = start
		return nil, nil
	}
	return p.parseOptionalWhereClause()
}

func (p *Parser) skipSignatureSeparators() {
	for !p.atEnd() {
		t := p.peek().Type
		if t == token.NEWLINE || t == token.SEMICOLON {
			p.advance()
		} else {
			return
		}
	}
}

// ---------------------------------------------------------------------------
// Doc comments
// ---------------------------------------------------------------------------

// collectDocComments consumes consecutive DOC_COMMENT tokens and returns
// their text joined by newlines. Skips NEWLINEs between doc comments.
//
// Each lexeme is everything between `///` and the line's newline (the
// lexer hands us the post-marker run verbatim). We strip trailing
// whitespace, then strip a single leading space if present — that
// space is the rustdoc-style convention separator between marker and
// body. Anything PAST that single space is content and survives as
// relative indentation, which matters for ```nomi-fenced code
// examples whose case arms / nested lambda bodies depend on visible
// indent to render correctly. A line that's only whitespace (trailing
// strip eats everything) becomes a blank-paragraph marker, joined as
// an empty line in the resulting string.
func (p *Parser) collectDocComments() string {
	var lines []string
	for !p.atEnd() {
		switch p.peek().Type {
		case token.DOC_COMMENT:
			line := strings.TrimRight(p.peek().Lexeme, " \t\r")
			line = strings.TrimPrefix(line, " ")
			lines = append(lines, line)
			p.advance()
			p.skipDocCommentSeparators()
		case token.COMMENT:
			if len(lines) == 0 || !isBlankOrdinaryComment(p.peek()) || !p.blankOrdinaryCommentSeparatesDocBoundary() {
				return strings.Join(lines, "\n")
			}
			lines = append(lines, "")
			p.advance()
			p.skipDocCommentSeparators()
		default:
			if len(lines) == 0 {
				return ""
			}
			return strings.Join(lines, "\n")
		}
	}
	if len(lines) == 0 {
		return ""
	}
	return strings.Join(lines, "\n")
}

func (p *Parser) skipDocCommentSeparators() {
	for !p.atEnd() {
		switch p.peek().Type {
		case token.NEWLINE, token.SEMICOLON, token.BLANK_LINE:
			p.advance()
		default:
			return
		}
	}
}

func isBlankOrdinaryComment(tok token.Token) bool {
	return tok.Type == token.COMMENT && strings.TrimSpace(tok.Lexeme) == "//"
}

func (p *Parser) blankOrdinaryCommentSeparatesDocBoundary() bool {
	for offset := 1; ; offset++ {
		tok := p.peekAt(offset)
		switch tok.Type {
		case token.NEWLINE, token.SEMICOLON, token.BLANK_LINE:
			continue
		default:
			return isDocBoundaryStart(tok, p.peekAt(offset+1))
		}
	}
}

func isDocBoundaryStart(tok, next token.Token) bool {
	switch tok.Type {
	case token.DOC_COMMENT,
		token.TEST_PROMPT,
		token.AT,
		token.PUB,
		token.EXTERN,
		token.FN,
		token.ONCE,
		token.TYPE,
		token.STRUCT,
		token.ENUM,
		token.TYPEALIAS,
		token.SUBTYPE,
		token.INTERFACE,
		token.IMPL,
		token.OPAQUE,
		token.TEST:
		return true
	case token.IDENT:
		switch tok.Lexeme {
		case "field", "embeds", "open":
			return true
		}
		return isGroupStart(tok, next)
	}
	return false
}

// annotationContext returns a parenthetical hint for binding parse errors when
// a type annotation has been consumed, so the error message can disambiguate
// between bare-binding and annotated-binding parse failures.
func annotationContext(t ast.TypeExpr) string {
	if t == nil {
		return ""
	}
	return " (after type annotation)"
}

// attachDoc sets the Doc field on declaration nodes.
// attachDoc sets node's doc comment and reports whether node can carry one.
// An empty doc always attaches.
func attachDoc(node ast.Node, doc string) bool {
	if doc == "" {
		return true
	}
	switch n := node.(type) {
	case *ast.FuncDef:
		n.Doc = doc
	case *ast.ExternFunc:
		n.Doc = doc
	case *ast.StructDef:
		n.Doc = doc
	case *ast.EnumDef:
		n.Doc = doc
	case *ast.TypeDef:
		n.Doc = doc
	case *ast.ExternType:
		n.Doc = doc
	case *ast.TypeAlias:
		n.Doc = doc
	case *ast.InterfaceDef:
		n.Doc = doc
	case *ast.ImplBlock:
		n.Doc = doc
	case *ast.OnceBinding:
		n.Doc = doc
	case *ast.KeywordDecl:
		n.Doc = doc
	case *ast.EmbedDecl:
		n.Doc = doc
	default:
		return false
	}
	return true
}

// strayDocComment is the error for a `///` comment above a top-level item that
// takes no doc comment, such as an import or a test. Accepting it would lose
// the text: nothing reads it, and the formatter would not print it.
func strayDocComment(docTok token.Token, node ast.Node) error {
	line, col := docTok.Line, docTok.Col
	if docTok.Type != token.DOC_COMMENT {
		line, col = node.LineNum(), 1
	}
	return ParseError{Line: line, Col: col, Message: "a `///` doc comment must be followed by a declaration it documents; use `//` for an ordinary comment or `//#` for file-level text"}
}

// ---------------------------------------------------------------------------
// Once bindings
// ---------------------------------------------------------------------------

// parseOnceBinding parses file- or owner-level once bindings:
//
//	once name = expression
//	once name: T = expression
//
// The type annotation is optional — it's inferred from the value when
// omitted. `once` is the language's only "set once, never changes"
// declaration: the right-hand side is evaluated lazily on first
// access and cached forever.
func (p *Parser) parseOnceBinding(public bool) (ast.Node, error) {
	onceTok := p.peek()
	p.advance() // consume ONCE

	if p.atEnd() || (p.peek().Type != token.IDENT && p.peek().Type != token.TYPE_IDENT) {
		return nil, errorAt(onceTok.Line, onceTok.Col, "expected name after 'once'")
	}
	nameTok := p.peek()
	name := nameTok.Lexeme
	p.advance() // consume name

	var typeAnnotation ast.TypeExpr
	if !p.atEnd() && p.peek().Type == token.COLON {
		p.advance() // consume :
		te, err := p.parseTypeAnnotation()
		if err != nil {
			return nil, err
		}
		typeAnnotation = te
	}

	if p.atEnd() || p.peek().Type != token.EQ {
		return nil, errorAt(onceTok.Line, onceTok.Col, "expected '=' after 'once' name")
	}
	p.advance() // consume =

	value, err := p.parseExpr(1)
	if err != nil {
		return nil, err
	}

	return &ast.OnceBinding{
		Name:           name,
		Public:         public,
		TypeAnnotation: typeAnnotation,
		Value:          value,
		Line:           onceTok.Line,
		Col:            nameTok.Col,
	}, nil
}

// ---------------------------------------------------------------------------
// Keyword declarations
// ---------------------------------------------------------------------------

// startsKeywordDecl reports whether the cursor is at a keyword
// declaration's keyword: two names in a row (`phrase hi`). A name before
// a type name is not one, so a misspelled declaration keyword
// (`strct Point`) keeps its own error, except after `phrase`, `noun` and
// `embed`, whose declaration's error it is: they name a function or a
// value.
func (p *Parser) startsKeywordDecl() bool {
	if p.peek().Type != token.IDENT {
		return false
	}
	switch p.peekAt(1).Type {
	case token.IDENT:
		return true
	case token.TYPE_IDENT:
		switch p.peek().Lexeme {
		case "phrase", "noun", "embed":
			return true
		}
	}
	return false
}

// parseKeywordDecl parses a declaration by the general rule
//
//	[pub] keyword name [(params)] [-> type] [[Tag]raw body]
//
// with the cursor at the keyword. The grammar does not know the keyword;
// the analysis decides what it means (ast.KeywordDecl).
func (p *Parser) parseKeywordDecl(public bool) (ast.Node, error) {
	kwTok := p.peek()
	p.advance() // consume the keyword
	nameTok := p.peek()
	p.advance() // consume the name
	if nameTok.Type == token.TYPE_IDENT {
		return nil, errorAt(nameTok.Line, nameTok.Col, "the name of a `%s` is snake_case, not the type name `%s`", kwTok.Lexeme, nameTok.Lexeme)
	}
	if kwTok.Lexeme == "embed" {
		return p.parseEmbedDecl(kwTok, nameTok, public)
	}
	decl := &ast.KeywordDecl{
		Keyword:  kwTok.Lexeme,
		Name:     nameTok.Lexeme,
		Public:   public,
		Line:     kwTok.Line,
		Col:      kwTok.Col,
		NameLine: nameTok.Line,
		NameCol:  nameTok.Col,
	}
	written := decl.Keyword
	if !p.atEnd() && p.peek().Type == token.LPAREN {
		p.advance() // consume LPAREN
		params, paramsEnd, err := p.parseFuncParamList(kwTok)
		if err != nil {
			return nil, err
		}
		if p.atEnd() || p.peek().Type != token.RPAREN {
			return nil, errorAt(kwTok.Line, kwTok.Col, "expected ')' after parameters")
		}
		p.advance() // consume RPAREN
		decl.HasParams, decl.Params, decl.ParamsEndTrivia = true, params, paramsEnd
	}
	if !p.atEnd() && p.peek().Type == token.ARROW {
		p.advance() // consume ARROW
		rt, err := p.parseTypeAnnotation()
		if err != nil {
			return nil, err
		}
		decl.ReturnTypeExpr = rt
	}
	if !p.atEnd() {
		start := p.pos
		switch tok := p.peek(); tok.Type {
		case token.RAW_STRING_LITERAL, token.RAW_TAGGED_STRING_LITERAL:
			p.advance()
			decl.Body = &ast.StringLit{Value: tok.Lexeme, Raw: true, Line: tok.Line, Col: tok.Col}
			decl.BodyTag = tok.Tag
			p.recordSpan(decl.Body, start)
		case token.RAW_TRIPLE_STRING_LITERAL, token.RAW_TAGGED_TRIPLE_STRING_LITERAL:
			p.advance()
			decl.Body = &ast.StringLit{Value: tok.Lexeme, Triple: true, Raw: true, Line: tok.Line, Col: tok.Col, EndLine: tok.EndLine, EndCol: tok.EndCol}
			decl.BodyTag = tok.Tag
			decl.BodyCol = tok.Indent + 1
			p.recordSpan(decl.Body, start)
		case token.STRING_LITERAL, token.TRIPLE_STRING_LITERAL, token.STRING_START, token.TRIPLE_STRING_START,
			token.TAGGED_STRING_LITERAL, token.TAGGED_TRIPLE_STRING_LITERAL, token.TAGGED_STRING_START, token.TAGGED_TRIPLE_STRING_START:
			col := tok.Col - len(tok.Tag)
			return nil, errorAt(tok.Line, col, "the body of a `%s` declaration is a raw string: write it between backticks", written)
		}
		if decl.BodyTag != "" && (decl.Keyword == "phrase" || decl.Keyword == "noun") {
			return nil, errorAt(decl.Body.Line, decl.TagCol(), "a `%s` body is MessageFormat 2 text and takes no tag: remove `%s`", decl.Keyword, decl.BodyTag)
		}
	}
	if !p.atEnd() {
		switch tok := p.peek(); tok.Type {
		case token.NEWLINE, token.SEMICOLON, token.BLANK_LINE, token.COMMENT, token.EOF:
		default:
			return nil, unexpectedIn(tok, fmt.Sprintf("a `%s` declaration", written), fmt.Sprintf("; it is `%s name(params) -> Type `body``, each part after the name optional", written))
		}
	}
	return decl, nil
}

// ---------------------------------------------------------------------------
// Host and external declarations
// ---------------------------------------------------------------------------

func (p *Parser) parseExtern(public bool, allowImplQualifier bool) (ast.Node, error) {
	externTok := p.peek()
	p.advance() // consume "extern"

	switch p.peek().Type {
	case token.FN, token.TYPE:
		return nil, errorAt(externTok.Line, externTok.Col, "runtime-provided declarations use `host %s`, not `extern %s`", p.peek().Lexeme, p.peek().Lexeme)
	case token.STRING_LITERAL:
		return nil, errorAt(externTok.Line, externTok.Col, "Go package handles use `gopkg %q`, not `extern`", p.peek().Lexeme)
	default:
		return nil, errorAt(externTok.Line, externTok.Col, "unexpected 'extern'; runtime-provided declarations use `host`, and Go package handles use `gopkg`")
	}
}

func (p *Parser) parseHost(public bool, allowImplQualifier bool) (ast.Node, error) {
	hostTok := p.peek()
	p.advance() // consume "host"

	switch p.peek().Type {
	case token.FN:
		return p.parseExternFunc(hostTok, public, allowImplQualifier)
	case token.TYPE:
		return p.parseExternType(hostTok, public)
	default:
		return nil, errorAt(hostTok.Line, hostTok.Col, "expected 'fn' or 'type' after 'host'")
	}
}

func isHostToken(tok token.Token) bool {
	return tok.Type == token.IDENT && tok.Lexeme == "host"
}

func (p *Parser) startsHostDecl() bool {
	if !isHostToken(p.peek()) {
		return false
	}
	next := p.peekAt(1)
	return next.Type == token.FN || next.Type == token.TYPE
}

func (p *Parser) startsHostFuncDecl() bool {
	return isHostToken(p.peek()) && p.peekAt(1).Type == token.FN
}

func (p *Parser) parseExternFunc(externTok token.Token, public bool, allowImplQualifier bool) (ast.Node, error) {
	p.advance() // consume "fn"

	name, nameTok, implIface, sourceQualified, err := p.parseFunctionHeaderName(externTok, "host fn", allowImplQualifier)
	if err != nil {
		return nil, err
	}

	// Optional explicit type-param list: `<T, U>`. Generic host fns declare
	// their type parameters here; interface constraints go in a trailing
	// `where` clause.
	typeParams, err := p.parseTypeParams()
	if err != nil {
		return nil, err
	}

	if p.peek().Type != token.LPAREN {
		return nil, errorAt(nameTok.Line, nameTok.Col, "expected '(' after function name")
	}
	p.advance() // consume LPAREN
	var lc listComments
	p.listGap(&lc)

	// Parse parameters (same logic as parseFuncDef)
	var params []ast.Param
	var paramsEnd []ast.Trivia
	if !p.atEnd() && p.peek().Type == token.RPAREN {
		paramsEnd = lc.end()
	}
	if !p.atEnd() && p.peek().Type != token.RPAREN {
		for {
			if p.atEnd() || p.peek().Type != token.IDENT {
				if err := p.doubledComma(); err != nil {
					return nil, err
				}
				return nil, errorAt(p.peek().Line, p.peek().Col, "expected parameter name")
			}
			paramTok := p.peek()
			param := ast.Param{Name: paramTok.Lexeme, Line: paramTok.Line, Col: paramTok.Col}
			p.advance()

			// Optional type annotation: : Type
			if !p.atEnd() && p.peek().Type == token.COLON {
				p.advance()
				typeExpr, err := p.parseTypeAnnotation()
				if err != nil {
					return nil, err
				}
				param.TypeAnnotation = typeExpr
			}

			// Optional default value: = expr. Same shape as an ordinary
			// `fn` param (see parseParamPattern), including the dot-shorthand
			// stamp — `restart: Restart = .Never` resolves against the
			// annotation at parse time, because an imported module is
			// re-parsed for evaluation and that re-parse discards anything
			// the analyzer stamped.
			if !p.atEnd() && p.peek().Type == token.EQ {
				p.advance() // consume EQ
				def, err := p.parseExpr(1)
				if err != nil {
					return nil, err
				}
				param.Default = def
				if enumName := paramAnnotationBaseName(param.TypeAnnotation); enumName != "" {
					stampParamDefaultEnum(param.Default, enumName)
				}
			}

			params = append(params, param)
			lc.item(fieldComments(&params[len(params)-1].Comments))
			p.listGap(&lc)

			if p.atEnd() || p.peek().Type != token.COMMA {
				break
			}
			p.advance() // consume COMMA
			p.listGap(&lc)
			// Allow trailing comma: COMMA followed by RPAREN closes the list.
			if !p.atEnd() && p.peek().Type == token.RPAREN {
				break
			}
		}
	}
	lc.close()

	// Expect RPAREN
	if p.atEnd() || p.peek().Type != token.RPAREN {
		return nil, errorAt(externTok.Line, externTok.Col, "expected ')' after parameters")
	}
	p.advance()

	// Optional return type: -> Type
	var returnTypeExpr ast.TypeExpr
	if !p.atEnd() && p.peek().Type == token.ARROW {
		p.advance()
		rt, err := p.parseTypeAnnotation()
		if err != nil {
			return nil, err
		}
		returnTypeExpr = rt
	}

	p.skipSignatureSeparators()
	whereClauses, err := p.parseOptionalWhereClause()
	if err != nil {
		return nil, err
	}

	return &ast.ExternFunc{
		Name:                     name,
		Public:                   public,
		TypeParams:               typeParams,
		Params:                   params,
		ParamsEndTrivia:          paramsEnd,
		ReturnTypeExpr:           returnTypeExpr,
		WhereClauses:             whereClauses,
		ImplIface:                implIface,
		ImplIfaceSourceQualified: sourceQualified,
		Line:                     nameTok.Line,
		Col:                      nameTok.Col,
	}, nil
}

func (p *Parser) parseExternType(externTok token.Token, public bool) (ast.Node, error) {
	p.advance() // consume "type"

	name, nameTok, err := p.parseQualifiedTypeDeclName("host type")
	if err != nil {
		return nil, err
	}

	typeParams, err := p.parseTypeParams()
	if err != nil {
		return nil, err
	}

	whereClauses, err := p.parseOptionalWhereClauseAfterHeader()
	if err != nil {
		return nil, err
	}

	var items []ast.Node
	var endTrivia []ast.Trivia
	var closeTok token.Token
	hasBody := false
	if !p.atEnd() && p.peek().Type == token.LBRACE && p.pos > 0 && p.peek().Line == p.tokens[p.pos-1].Line {
		return nil, errorAt(p.peek().Line, p.peek().Col, "host type declarations do not take bodies; put host functions in impl blocks or beside the type")
	}

	return &ast.ExternType{
		Name:         name,
		Public:       public,
		TypeParams:   typeParams,
		WhereClauses: whereClauses,
		HasBody:      hasBody,
		Items:        items,
		EndTrivia:    endTrivia,
		Line:         nameTok.Line,
		Col:          nameTok.Col,
		EndLine:      closeTok.Line,
		EndCol:       closeTok.Col,
	}, nil
}

// enumVariantDefaultError answers `= value` written after an enum variant.
// Only a struct-shaped variant's named fields take defaults, so the message
// points a positional payload at that form and tells a bare variant that it
// carries no value.
func enumVariantDefaultError(eq token.Token, v *ast.EnumVariant) error {
	switch v.Kind {
	case "positional":
		payload := "T"
		if v.DataTypeExpr != nil {
			payload = v.DataTypeExpr.TypeString()
		}
		return errorAt(eq.Line, eq.Col, "a positional variant payload can't have a default; name the field to give it one: `%s {<name>: %s = <value>}`", v.Name, payload)
	case "bare":
		return errorAt(eq.Line, eq.Col, "enum variant `%s` carries no value, so it can't be assigned one", v.Name)
	}
	return errorAt(eq.Line, eq.Col, "enum variants can't have defaults; give a struct-shaped variant's fields defaults instead")
}

// parseExportFunc parses `export fn name(...) -> T { ... }`, a top-level
// function a host calls by name. `export` is the leftmost modifier and
// combines with nothing else.
func (p *Parser) parseExportFunc() (ast.Node, error) {
	exportTok := p.peek()
	p.advance() // consume EXPORT
	if p.blockDepth > 0 {
		return nil, errorAt(exportTok.Line, exportTok.Col, "`export` applies to top-level functions only")
	}
	if p.startsHostFuncDecl() {
		return nil, errorAt(exportTok.Line, exportTok.Col, "a `host fn` is supplied by the host and cannot be exported; an `export fn` has a body")
	}
	if p.atEnd() || p.peek().Type != token.FN {
		return nil, errorAt(exportTok.Line, exportTok.Col, "`export` marks a function: `export fn name(...)`")
	}
	node, err := p.parseFuncDef(false, false)
	if err != nil {
		return nil, err
	}
	fd, ok := node.(*ast.FuncDef)
	if !ok {
		return nil, errorAt(exportTok.Line, exportTok.Col, "a Go binding cannot be exported; an `export fn` has a body")
	}
	fd.Export = true
	fd.ExportLine, fd.ExportCol = exportTok.Line, exportTok.Col
	return fd, nil
}

// decimalLit makes the literal a DECIMAL token spells, with sign ("" or "-")
// in front, at line and col. Its `_` separators follow the Int and Float
// rule, one between two digits, which rt.ParseDecimalLexeme holds it to.
func decimalLit(tok token.Token, sign string, line, col int) (ast.Node, error) {
	if _, err := rt.ParseDecimalLexeme(tok.Lexeme); err != nil {
		return nil, errorAt(tok.Line, tok.Col, "invalid decimal %q", tok.Lexeme)
	}
	return &ast.DecimalLit{Lexeme: sign + tok.Lexeme, Line: line, Col: col}, nil
}

// ungroupPipeStageName is n without the parentheses around it, as a `tap`
// stage holds the name `tap (f)` writes.
func ungroupPipeStageName(n ast.Node) ast.Node {
	for {
		g, ok := n.(*ast.GroupedExpr)
		if !ok || g.Expr == nil {
			return n
		}
		n = g.Expr
	}
}
