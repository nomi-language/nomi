package analysis

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
	"github.com/nomi-language/nomi/internal/parser"
)

// An `if` with no `else`, and an `else if` chain with no final `else`, is
// a Unit statement when its branches are Unit, leave (`return`, `break`,
// a `?` that propagates, a call that never returns) or end in a statement
// whose value a block drops (`assert`, `dbg`), and the branches' `Maybe<T>`
// when they are one: `None` when no branch runs (spec §8 *`if`/`else`*).
// Nothing wraps a branch's value. Any other branch type is an error, whose
// fix wraps the branch in `Some(...)` where the `if`'s value is used and
// drops the value with `_ = ...` where a statement drops it.

// ifChainLacksElse reports whether n, followed through its `else if`
// links, ends with no `else`.
func ifChainLacksElse(n *ast.If) bool {
	for {
		switch e := n.Else.(type) {
		case nil:
			return true
		case *ast.If:
			if e == nil {
				return true
			}
			n = e
		default:
			return false
		}
	}
}

// ifChainLinks is n and each `if` its `else if`s chain to.
func ifChainLinks(n *ast.If) []*ast.If {
	links := []*ast.If{n}
	for {
		e, ok := n.Else.(*ast.If)
		if !ok || e == nil {
			return links
		}
		links = append(links, e)
		n = e
	}
}

// checkElselessIf checks n, the head of a chain with no final `else`. The
// chain's branches are checked as the branches of an `if` with an `else`
// are, against the expected type when it is a Maybe and against Unit
// otherwise, as a statement's are. Their joined type is the chain's when
// it is a Maybe, and the chain is Unit when they are Unit or all leave.
func (c *checker) checkElselessIf(n *ast.If, condTy, expected Type, patternInput bool, narrowSym *Symbol, narrowTy Type) Type {
	want := Type(TypeUnit)
	if maybePayload(expected) != nil {
		want = expected
	}
	links := ifChainLinks(n)
	if c.elselessLinks == nil {
		c.elselessLinks = map[*ast.If]bool{}
	}
	for _, l := range links {
		c.elselessLinks[l] = true
	}
	joined := c.checkIfBranches(n, condTy, want, patternInput, narrowSym, narrowTy)
	for _, l := range links {
		delete(c.elselessLinks, l)
	}
	var ty Type = TypeUnit
	switch {
	case joined == nil:
		// A branch was an error, reported already.
		ty = nil
	case isUnitLike(joined) || isInfallibleLike(joined):
	case maybePayload(joined) != nil:
		ty = joined
		if c.fa.ElselessIfs == nil {
			c.fa.ElselessIfs = map[*ast.If]Type{}
		}
		c.fa.ElselessIfs[n] = joined
	default:
		c.reportElselessValue(links, joined, c.statementIf == n || isUnitLike(expected))
		ty = nil
		if maybePayload(expected) != nil {
			ty = expected
		}
	}
	for _, l := range links {
		c.registerControlFlowHover(l.Line, l.Col, "if", condTy, ty, true, patternInput && l == n)
	}
	return ty
}

// endsInStatement reports whether block ends in a statement whose value a
// block drops: an `assert` or `refute`, or a `dbg`.
func endsInStatement(block *ast.Block) bool {
	return isIgnorableStatementExpr(tailExpr(block))
}

// isBareValue reports whether t, a branch's type, is neither Unit, nor a
// leave, nor a Maybe: the branch types an `if` without `else` refuses.
func isBareValue(t Type) bool {
	return t != nil && !isUnitLike(t) && !isInfallibleLike(t) && maybePayload(t) == nil
}

// elselessMixedChain is the Maybe of n, a link of a chain with no final
// `else` whose branch types then and els do not unify, when one is a
// Maybe and the other a bare value: the bare branch is reported as one an
// `if` without `else` refuses, and the chain keeps the Maybe. ok is false
// for any other mismatch, which the caller reports.
func (c *checker) elselessMixedChain(n *ast.If, then, els Type) (Type, bool) {
	if !c.elselessLinks[n] {
		return nil, false
	}
	maybe := then
	switch {
	case maybePayload(then) != nil && isBareValue(els):
	case maybePayload(els) != nil && isBareValue(then):
		maybe = els
	default:
		return nil, false
	}
	c.reportElselessValue(ifChainLinks(n), nil, false)
	return maybe, true
}

// reportElselessValue reports the first branch of links, a chain with no
// final `else`, whose value is neither Unit nor a Maybe, or the head's when
// no branch's own type says (joined is the branches' type). Where the
// `if`'s value is used, its fix wraps the branch's value in `Some(...)`;
// where a statement drops it (dropped), the fix writes `_ = ` before it.
func (c *checker) reportElselessValue(links []*ast.If, joined Type, dropped bool) {
	at, ty, link := tailExpr(links[0].Then), joined, links[0]
	for _, l := range links {
		tail := tailExpr(l.Then)
		if bt := c.fa.ExprTypes[tail]; tail != nil && isBareValue(bt) && !endsInStatement(l.Then) {
			at, ty, link = tail, bt, l
			break
		}
	}
	if at == nil || ty == nil {
		return
	}
	name := c.typef("%s", ty)
	article := "a"
	if name != "" && strings.ContainsRune("AEIOU", rune(name[0])) {
		article = "an"
	}
	text := format.RenderNode(at)
	short := text != "" && !strings.Contains(text, "\n") && len(text) <= 32
	if dropped {
		write := "Write `_ = ...` before it in the branch"
		if short {
			write = "Write `_ = " + text + "` in the branch"
		}
		e := TypeError{Message: fmt.Sprintf(
			"an `if` without `else` is `Unit` or a `Maybe`; this branch is %s `%s`, which this statement drops. %s, or add an `else`",
			article, name, write)}
		e = c.placeElselessError(e, at)
		e.Fix = c.dropValueFix(links, link, at)
		c.report(e.WithHint("`_ = ...` runs the branch for its effect and drops its value"))
		return
	}
	write := "Write `Some(...)` around it"
	if short {
		write = "Write `Some(" + text + ")`"
	}
	e := TypeError{Message: fmt.Sprintf(
		"an `if` without `else` is `Unit` or a `Maybe`; this branch is %s `%s`. %s, or add an `else`",
		article, name, write)}
	e = c.placeElselessError(e, at)
	if sp, ok := spanOf(at); ok {
		e.Fix = &parser.Fix{Title: "Wrap in `Some(...)`", Edits: []parser.Edit{
			{Start: parser.Pos{Line: sp.StartLine, Col: sp.StartCol}, End: parser.Pos{Line: sp.StartLine, Col: sp.StartCol}, Text: "Some("},
			{Start: parser.Pos{Line: sp.EndLine, Col: sp.EndCol}, End: parser.Pos{Line: sp.EndLine, Col: sp.EndCol}, Text: ")"},
		}}
	}
	c.report(e.WithHint("`Some(...)` makes the branch's value the `if`'s, which is `None` when no branch runs"))
}

// placeElselessError is e at the extent of at, a branch's value.
func (c *checker) placeElselessError(e TypeError, at ast.Node) TypeError {
	e.Line, e.Col = exprStartLineCol(at)
	if sp, ok := spanOf(at); ok {
		e.Line, e.Col, e.EndLine, e.EndCol = sp.StartLine, sp.StartCol, sp.EndLine, sp.EndCol
	}
	return e
}

// dropValueFix writes `_ = ` before at, the value of link's branch, in a
// chain (links) a statement drops. A binding cannot stand inline, so a
// one-line `if` of one link is written in block form, its value on the
// line below the condition; a one-line chain gets no fix.
func (c *checker) dropValueFix(links []*ast.If, link *ast.If, at ast.Node) *parser.Fix {
	sp, ok := spanOf(at)
	if !ok {
		return nil
	}
	const title = "Drop the value with `_ = ...`"
	if !link.Inline {
		at := parser.Pos{Line: sp.StartLine, Col: sp.StartCol}
		return &parser.Fix{Title: title, Edits: []parser.Edit{{Start: at, End: at, Text: "_ = "}}}
	}
	head := links[0]
	ifSp, ok := spanOf(head)
	if len(links) > 1 || !ok || ifSp.StartLine != sp.StartLine || head.Cond == nil {
		return nil
	}
	cond := format.RenderNode(head.Cond)
	if head.CondPattern != nil {
		cond = format.RenderNode(head.CondPattern) + " = " + cond
	}
	indent := strings.Repeat(" ", ifSp.StartCol-1)
	text := "if " + cond + " then\n" + indent + "    _ = " + format.RenderNode(at) + "\n" + indent + "end"
	return &parser.Fix{Title: title, Edits: []parser.Edit{{
		Start: parser.Pos{Line: ifSp.StartLine, Col: ifSp.StartCol},
		End:   parser.Pos{Line: sp.EndLine, Col: sp.EndCol},
		Text:  text,
	}}}
}

// noteRedundantElseNone records n, an `if` with an `else` whose `then`
// branch has type thenTy, when its `else` branch is the prelude's `None`
// alone and thenTy is a Maybe: an `if` without that `else` is the same
// Maybe, `None` when its branch does not run (FileAnalysis.RedundantElseNones).
// thenTy is read before the branches unify, so a `then` branch that leaves,
// or whose type only the `None` makes a Maybe, is not recorded: there the
// `else None` gives the `if` its type.
func (c *checker) noteRedundantElseNone(n *ast.If, thenTy Type) {
	els, ok := n.Else.(*ast.Block)
	if !ok || len(els.Stmts) != 1 || maybePayload(thenTy) == nil || !c.isPreludeNone(els.Stmts[0]) {
		return
	}
	if c.fa.RedundantElseNones == nil {
		c.fa.RedundantElseNones = map[*ast.If]bool{}
	}
	c.fa.RedundantElseNones[n] = true
}

// isPreludeNone reports whether n is the prelude's `None` and nothing
// else: written bare, as `.None` or as `Maybe.None`, its name resolved to a
// variant named None and its value the prelude's Maybe. A user enum's own
// `None` variant has that enum's type.
func (c *checker) isPreludeNone(n ast.Node) bool {
	if es, ok := n.(*ast.ExprStmt); ok {
		n = es.Expr
	}
	var at Pos
	switch e := n.(type) {
	case *ast.TypeIdent:
		if e.Name != "None" {
			return false
		}
		at = Pos{Line: e.Line, Col: e.Col}
	case *ast.Ident:
		if e.Name != "None" {
			return false
		}
		at = Pos{Line: e.Line, Col: e.Col}
	case *ast.DotVariant:
		if e.Name != "None" {
			return false
		}
		at = Pos{Line: e.Line, Col: e.Col + 1}
	case *ast.FieldAccess:
		if e.Field == nil || e.Field.Name != "None" || !isBareName(e.Object, "Maybe") {
			return false
		}
		at = Pos{Line: e.Field.Line, Col: e.Field.Col}
	default:
		return false
	}
	if sym := c.fa.References[at]; sym == nil || sym.Name != "None" {
		return false
	}
	et, ok := resolveTypeVar(c.fa.ExprTypes[n]).(*EnumType)
	return ok && et.Name == "Maybe" && (et.Origin == "std/maybe" || et.Origin == "") && isMaybeEnum(et)
}

// isBareName reports whether n is name written bare, as a value or a type.
func isBareName(n ast.Node, name string) bool {
	switch n := n.(type) {
	case *ast.TypeIdent:
		return n.Name == name
	case *ast.Ident:
		return n.Name == name
	}
	return false
}

// maybePayload is T when t is `Maybe<T>`, or nil.
func maybePayload(t Type) Type {
	et, ok := resolveTypeVar(t).(*EnumType)
	if !ok || et.Name != "Maybe" || len(et.TypeArgs) != 1 || !isMaybeEnum(et) {
		return nil
	}
	return et.TypeArgs[0]
}

// isMaybeEnum reports whether et is the prelude's Maybe: an enum of that
// name whose variants are `Some` with one value and a bare `None`.
func isMaybeEnum(et *EnumType) bool {
	if len(et.Variants) != 2 {
		return false
	}
	some, none := et.Variants[0], et.Variants[1]
	if some.Name != "Some" {
		some, none = none, some
	}
	return some.Name == "Some" && some.DataType != nil && none.Name == "None" && none.DataType == nil
}
