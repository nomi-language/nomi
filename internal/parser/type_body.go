package parser

import (
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/token"
)

// typeBodyKind says what the body of one type declaration may hold. Every
// type declaration (`struct`, `enum`, `type`, `subtype`, `host type`) ends
// its header with `end` on the same line or reads its body with
// parseTypeBody: its members (a struct's fields, an enum's variants), then
// its `when` rule where the declaration takes one, then its own functions
// and `once`s, then `end`.
type typeBodyKind struct {
	// article is the declaration's keyword with its article, as messages
	// name it: "a struct", "an enum", "a type", "a subtype", "a host type".
	article string
	// what names the declaration in the error for a body never closed:
	// "struct `P`".
	what string
	// oneLine is the declaration's header with ` end`, as the error for a
	// body never closed shows a declaration with nothing in its body:
	// "type Id Int end". Empty for a struct and an enum.
	oneLine string
	// rule is set when the declaration takes a `when` rule, and ruleAt says
	// where in the body it goes: "after its fields".
	rule   bool
	ruleAt string
	// member parses the field or variant at the cursor, given the doc
	// comment, attached tests and leading trivia above it, and is called
	// for every line that is not a function, a `once` or the rule; it
	// answers the error for a token no member starts. body is what the
	// body has read so far, for the errors of a member out of order.
	member func(body *typeBody, doc string, tests []ast.AttachedTest, leading []ast.Trivia) error
}

// typeBody is what parseTypeBody read besides the members.
type typeBody struct {
	items        []ast.Node
	endTrivia    []ast.Trivia
	rule         ast.Node
	ruleTok      token.Token
	ruleLeading  []ast.Trivia
	ruleTrailing []ast.Trivia
	end          token.Token
}

// parseTypeBody reads a type declaration's body after its header, the
// cursor past the header's last token: `end` on the header's line, or the
// body's lines below it and its `end`. open is the declaration's first
// token, where the error for a body never closed points.
func (p *Parser) parseTypeBody(open token.Token, k typeBodyKind) (*typeBody, error) {
	body := &typeBody{}
	if p.atEmptyBody() {
		body.end = p.peek()
		p.advance() // consume END
		return body, p.rejectRuleAfterEnd(k)
	}
	if err := p.headerEnds(k.article + "'s body"); err != nil {
		return nil, err
	}
	// Plain separators only: the first line's comments and blank lines are
	// its leading trivia, or the body's EndTrivia when `end` follows.
	p.skipSeparatorsOnly()
	for !p.atEnd() && p.peek().Type != token.END {
		mark := p.pos
		var leading []ast.Trivia
		if t := p.peek().Type; t == token.COMMENT || t == token.BLANK_LINE {
			leading = p.collectEndOfBodyTrivia()
			if !p.atEnd() && p.peek().Type == token.END {
				body.endTrivia = leading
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

		if p.blockClosedByColumnOneDecl() || p.peek().Col == 1 && (p.peek().Type == token.IMPL || p.startsTypeBodyConformance()) {
			// A declaration at the start of a line, its doc comment read,
			// is the file's next one: this body was never closed.
			if p.resilient {
				p.pos = mark
				break
			}
			return nil, p.unclosedTypeBody(open, k)
		}

		tk := p.peek()
		switch {
		case p.startsTypeBodyItem():
			item, err := p.parseBodyItem(doc, attachedTests, leading, true, typeBodyNoun)
			if err != nil {
				return nil, err
			}
			body.items = append(body.items, item)
		case p.startsTypeBodyConformance():
			return nil, p.typeBodyItemError()
		case tk.Type == token.WHEN && p.peekAt(1).Type != token.COLON:
			if err := p.parseTypeBodyRule(body, k, doc, attachedTests, leading); err != nil {
				return nil, err
			}
		default:
			if err := k.member(body, doc, attachedTests, leading); err != nil {
				return nil, err
			}
		}
		p.skipEnumVariantTrailingSeparators()
	}
	if !p.atEndWord() && !p.resilient {
		return nil, p.unclosedTypeBody(open, k)
	}
	end, err := p.expectEnd(open, k.what)
	if err != nil {
		return nil, err
	}
	body.end = end
	return body, p.rejectRuleAfterEnd(k)
}

// rejectRuleAfterEnd refuses a `when` on the line a declaration's `end`
// ends on: a rule is a line of the body (spec §4 *Subtypes*).
func (p *Parser) rejectRuleAfterEnd(k typeBodyKind) error {
	if !k.rule || p.atEnd() || p.peek().Type != token.WHEN || p.pos == 0 || p.peek().Line != p.tokens[p.pos-1].Line {
		return nil
	}
	when := p.peek()
	return errorAt(when.Line, when.Col, "%s's `when` rule goes inside its body, %s", k.article, k.ruleAt)
}

// parseTypeBodyRule reads the `when` rule at the cursor into body: after
// every member, before every function, one per body, on its own line.
func (p *Parser) parseTypeBodyRule(body *typeBody, k typeBodyKind, doc string, tests []ast.AttachedTest, leading []ast.Trivia) error {
	tk := p.peek()
	switch {
	case !k.rule:
		return errorAt(tk.Line, tk.Col, "%s takes no `when` rule", k.article)
	case len(body.items) > 0:
		return errorAt(tk.Line, tk.Col, "%s's `when` rule comes before its functions", k.article)
	case body.rule != nil:
		return errorAt(tk.Line, tk.Col, "%s has one `when` rule", k.article)
	case doc != "":
		return errorAt(tk.Line, tk.Col, "%s's `when` rule takes no doc comment: document the declaration", k.article)
	}
	if err := rejectAttachedTestsOnNonDeclaration(tests, k.article+"'s `when` rule"); err != nil {
		return err
	}
	rule, ruleTok, err := p.parseWhenRule()
	if err != nil {
		return err
	}
	body.rule, body.ruleTok, body.ruleLeading = rule, ruleTok, leading
	body.ruleTrailing = p.collectCommentOnLine(p.prevLine())
	if next := p.peek(); !p.atEnd() && next.Line == p.prevLine() && next.Type != token.END && next.Type != token.NEWLINE && next.Type != token.SEMICOLON {
		return errorAt(next.Line, next.Col, "%s's `when` rule ends its line", k.article)
	}
	return nil
}

// noMembers is the member of a body that holds none, a `type`'s,
// `subtype`'s or `host type`'s: every line that is no rule and no function
// is an error.
func (p *Parser) noMembers(k *typeBodyKind) func(*typeBody, string, []ast.AttachedTest, []ast.Trivia) error {
	return func(_ *typeBody, _ string, _ []ast.AttachedTest, _ []ast.Trivia) error {
		tk := p.peek()
		if tk.Type == token.IDENT && p.peekAt(1).Type == token.COLON {
			return errorAt(tk.Line, tk.Col, "%s has no fields: a type with fields is a `struct`", k.article)
		}
		holds := "its functions"
		if k.rule {
			holds = "its `when` rule and its functions"
		}
		return errorAt(tk.Line, tk.Col, "%s's body holds %s, got %s", k.article, holds, tokenShown(tk))
	}
}

// unclosedTypeBody is the error for a type declaration whose body reaches
// the file's next declaration or its end with no `end`, at the declaration.
func (p *Parser) unclosedTypeBody(open token.Token, k typeBodyKind) error {
	if k.oneLine == "" {
		return p.missingEnd(open, k.what)
	}
	return errorAt(open.Line, open.Col, "expected `end` to close %s: a type declaration ends with `end`, on its header's line when its body is empty (`%s`)", k.what, k.oneLine)
}
