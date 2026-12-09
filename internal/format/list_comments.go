package format

import "github.com/nomi-language/nomi/internal/ast"

// itemComments is n's comments as an item of a list, nil when it has none.
func itemComments(n ast.Node) *ast.ItemComments {
	h, ok := n.(ast.HasItemComments)
	if !ok {
		return nil
	}
	if c := h.GetItemComments(); !c.Empty() {
		return c
	}
	return nil
}

// nodesComments is the comments of each of nodes as list items, and
// whether any holds one.
func nodesComments(nodes []ast.Node) ([]*ast.ItemComments, bool) {
	var out []*ast.ItemComments
	for i, n := range nodes {
		if c := itemComments(n); c != nil {
			if out == nil {
				out = make([]*ast.ItemComments, len(nodes))
			}
			out[i] = c
		}
	}
	return out, out != nil
}

// typesComments is nodesComments for type expressions.
func typesComments(types []ast.TypeExpr) ([]*ast.ItemComments, bool) {
	nodes := make([]ast.Node, len(types))
	for i, t := range types {
		nodes[i] = t
	}
	return nodesComments(nodes)
}

// anyComments reports whether any of comments holds a comment.
func anyComments(comments []*ast.ItemComments) bool {
	for _, c := range comments {
		if !c.Empty() {
			return true
		}
	}
	return false
}

// emitCommentedList writes a bracketed list one element per line, each
// followed by a comma, with each item's comments and end, the list's
// comments before its closing bracket (listDoc's onePerLineLocal). It is
// the form of a list that holds a comment, and of one kept broken that
// must not break the groups around it.
func emitCommentedList(open, close string, elems []Doc, comments []*ast.ItemComments, end []ast.Trivia) Doc {
	return commentedList(open, close, elems, comments, end, true, nil)
}

// emitCommentedListNoLastComma is emitCommentedList for a list whose syntax
// has no trailing comma: its last element ends without one.
func emitCommentedListNoLastComma(open, close string, elems []Doc, comments []*ast.ItemComments) Doc {
	return commentedList(open, close, elems, comments, nil, false, nil)
}

// commentedList is emitCommentedList, with a comma after the last element
// when lastComma is set, and ends, the node each element ends with
// (listDoc).
func commentedList(open, close string, elems []Doc, comments []*ast.ItemComments, end []ast.Trivia, lastComma bool, ends []ast.Node) Doc {
	return listDoc(onePerLineLocal, open, close, elems, comments, ends, end, lastComma)
}

// forceBrokenItems is emitCommentedList for a list of nodes, elems their
// documents, writing each node's comments as list items.
func forceBrokenItems(open, close string, elems []Doc, nodes []ast.Node, end []ast.Trivia) Doc {
	cs, _ := nodesComments(nodes)
	return commentedList(open, close, elems, cs, end, true, nodes)
}

// listLayout is how listDoc lays out a bracketed sequence.
type listLayout int

const (
	// byWidth is a Group: the elements on the bracket's line when they fit,
	// else one per line, with a comma after the last only then.
	byWidth listLayout = iota
	// onePerLine is one element per line, a Group that breaks as one too
	// wide for its line does, so the groups around it break as they would
	// around that one.
	onePerLine
	// onePerLineLocal is one element per line, LocalBroken, so its breaking
	// does not break the groups around it: the form of a list holding a
	// comment.
	onePerLineLocal
)

// listDoc writes a bracketed, comma-separated sequence: open, elems and
// close, laid out as layout says. Every sequence that can be laid out one
// element per line is written here, whatever holds it (a literal, a call's
// arguments, a parameter list, a pattern), so each rule below holds for all
// of them.
//
// When the elements are one per line, each item's comments are written
// around it: its Before comments on lines above it, its Trailing comment
// after its comma, its After comments on lines below it. end, the list's
// comments before its closing bracket, comes last. comments is indexed
// like elems and may be shorter or nil.
//
// An open element stands apart from its neighbors by one blank line, as a
// statement over several lines does in a block (emitStatementSequence),
// since nothing else marks where it ends. ends gives the node each element
// ends with (a named argument's, a field's or an entry's value; nil where
// there is none), and an element is open when that node is a pipeline or
// another binary operator chain (elementChain) that breaks at its own
// operator where it is written: a line of the element starts with `|>`,
// `and` or another of the chain's operators (chainBreaksAt). An element
// that spans lines only because a bracket inside it broke is not open. The
// blank line goes outside the element and its comments, never after the
// opening bracket or before the closing one, and two open neighbors share
// one.
func listDoc(layout listLayout, open, close string, elems []Doc, comments []*ast.ItemComments, ends []ast.Node, end []ast.Trivia, lastComma bool) Doc {
	end = withoutBlankTrivia(end)
	if layout == byWidth && len(elems) == 0 {
		return Text(open + close)
	}
	first, brk, last := Doc(HardLine()), Doc(HardLine()), Doc(HardLine())
	finalComma := Text(",")
	if layout == byWidth {
		first, brk, last = LineOrEmpty(), Line(), LineOrEmpty()
		finalComma = IfBroken(Nil(), Text(","))
	}
	if !lastComma {
		finalComma = Nil()
	}
	gaps := openGaps(elems, ends, lastComma)
	body := make([]Doc, 0, len(elems)*5+1)
	for i, e := range elems {
		var c *ast.ItemComments
		if i < len(comments) {
			c = comments[i]
		}
		if i == 0 {
			body = append(body, first)
		} else {
			body = append(body, brk, gaps[i-1])
		}
		if c != nil {
			for _, t := range c.Before {
				body = append(body, Text(t.Text), HardLine())
			}
		}
		body = append(body, e)
		if i < len(elems)-1 {
			body = append(body, Text(","))
		} else {
			body = append(body, finalComma)
		}
		if c != nil {
			body = append(body, emitSameLineComments(c.Trailing)...)
			for _, t := range c.After {
				body = append(body, HardLine(), Text(t.Text))
			}
		}
	}
	if len(end) > 0 {
		body = append(body, emitEndTrivia(end))
	}
	d := Concat(
		Text(open),
		Nest(defaultIndent, Concat(body...)),
		last,
		Text(close),
	)
	if layout == onePerLineLocal {
		return LocalBroken(d)
	}
	return Group(d)
}

// openGaps is what listDoc writes between each two of elems after the
// line break that separates them: a second line break, which leaves a
// blank line, when either is open, else nothing. Whether an element's chain
// breaks at its operator depends on the column the list's elements start
// at, known only at render time, so the decision is made there
// (WithIndent), rendering the element with the comma that ends its line
// (chainBreaksAt). The answers are memoized per indent and width, since
// enclosing layout decisions build them again. In a list on one line the
// second break, LineOrEmpty, writes nothing.
func openGaps(elems []Doc, ends []ast.Node, lastComma bool) []Doc {
	gaps := make([]Doc, len(elems))
	chains := make([]*ast.Binary, len(elems))
	for i := range elems {
		gaps[i] = Nil()
		if i < len(ends) {
			chains[i] = elementChain(ends[i])
		}
	}
	type key struct{ indent, width int }
	measured := map[key][]bool{}
	open := func(indent, width int) []bool {
		k := key{indent, width}
		if s, ok := measured[k]; ok {
			return s
		}
		s := make([]bool, len(elems))
		for i, e := range elems {
			if chains[i] == nil {
				continue
			}
			if i < len(elems)-1 || lastComma {
				e = Concat(e, Text(","))
			}
			s[i] = chainBreaksAt(e, chains[i], indent, width)
		}
		measured[k] = s
		return s
	}
	for i := 0; i+1 < len(elems); i++ {
		if chains[i] == nil && chains[i+1] == nil {
			continue
		}
		gaps[i] = WithIndent(func(indent, width int) Doc {
			if s := open(indent, width); s[i] || s[i+1] {
				return LineOrEmpty()
			}
			return Nil()
		})
	}
	return gaps
}

// elementChain is the chain an element that ends with n ends with: n when
// it is a pipeline or another binary operator chain, a named argument's
// value when that is one, else nil. Any other node closes what it opens,
// and a chain in parentheses is a GroupedExpr, closed by its `)`.
func elementChain(n ast.Node) *ast.Binary {
	switch v := n.(type) {
	case *ast.Binary:
		return v
	case *ast.NamedArg:
		return elementChain(v.Value)
	}
	return nil
}

// chainBreaksAt reports whether d, starting at column indent of a
// width-wide line, writes a line that starts with an operator of chain:
// whether chain broke at its own operator (OperatorAt). A chain that spans
// lines only because a bracket inside it broke has no such line.
func chainBreaksAt(d Doc, chain *ast.Binary, indent, width int) bool {
	var out renderOut
	render(&out, d, indent, indent, noFlatGroup, nil, width, false)
	return out.chainLines[chain]
}

// nodesHaveComments reports whether any of nodes holds a comment as a list
// item.
func nodesHaveComments(nodes []ast.Node) bool {
	_, ok := nodesComments(nodes)
	return ok
}

// lambdaParamsNeedList reports whether a lambda's parameters are written as
// a list one per line: when the header holds any comment but one ending
// the line of a parameter other than the last, after its comma. after is
// the comments the body kept after each parameter
// (gatherLambdaHeaderComments). With only those, the header keeps its own
// layout: the first parameter on the `|` line, the comment ending each
// such line, and the next parameter on the next line.
func lambdaParamsNeedList(params []ast.Param, after [][]ast.Trivia) bool {
	for i, p := range params {
		if len(p.Comments.Before) > 0 || len(p.Comments.After) > 0 || len(after[i]) > 0 {
			return true
		}
		if len(p.Comments.Trailing) > 0 && i == len(params)-1 || len(p.Comments.Trailing) > 1 {
			return true
		}
		// A comment inside a parameter (its pattern, annotation or
		// default) may be written where the next format reads it as one
		// of the list's, so the list is written one per line either way.
		inner := p
		inner.Comments = ast.ItemComments{}
		if paramHasComment(inner) {
			return true
		}
	}
	return false
}

// emitParamList writes a function's parenthesized parameter list from the
// parameters' documents, broken one per line when a parameter holds a
// comment, or as keepsBrokenLines says given open, the line of the
// function's name. end is the comments in a list with no parameter.
func emitParamList(open int, docs []Doc, params []ast.Param, end []ast.Trivia) Doc {
	if cs := paramsComments(params); anyComments(cs) || len(withoutBlankTrivia(end)) > 0 {
		return emitCommentedList("(", ")", docs, cs, end)
	}
	first := 0
	if len(params) > 0 {
		first = params[0].Line
	}
	if keepsBrokenLines(open, first, docs) {
		return brokenList("(", ")", docs, true, nil)
	}
	return emitBracedList("(", ")", docs)
}

// emitCommentedArgs writes a call's argument list holding a comment. One
// argument has no trailing comma, as in emitArgList's broken form, so a
// comment above it reads the same whether it is the argument's or one the
// argument's own expression kept.
func emitCommentedArgs(elems []Doc, cs []*ast.ItemComments, args []ast.Node) Doc {
	return commentedList("(", ")", elems, cs, nil, len(elems) > 1, args)
}

// emitEmptyArgList writes the parentheses of a call with no argument, with
// the comments between them on lines of their own.
func emitEmptyArgList(v *ast.Call) Doc {
	if end := withoutBlankTrivia(v.EndTrivia); len(end) > 0 {
		return emitCommentedList("(", ")", nil, nil, end)
	}
	return Text("()")
}

// groupedHasComments reports whether g, or parentheses nested in it,
// holds a comment as the expression inside them.
func groupedHasComments(g *ast.GroupedExpr) bool {
	for g != nil && g.Expr != nil {
		if itemComments(g.Expr) != nil {
			return true
		}
		g, _ = g.Expr.(*ast.GroupedExpr)
	}
	return false
}

// emitTupleItems writes a tuple literal from its elements' documents,
// broken one per line when an element holds a comment or the source breaks
// the line after its `(` (brokenAfterOpen).
func emitTupleItems(elems []Doc, v *ast.TupleLit) Doc {
	open := "("
	if cs, ok := nodesComments(v.Items); ok || itemsBrokenAfterOpen(v.Line, v.Items) {
		return commentedList(open, ")", elems, cs, nil, true, v.Items)
	}
	return bracedList(open, ")", elems, true, v.Items)
}

// spreadOperandDocs is the document of each of a literal's elements and
// spreads in the order written (ast.Operands), a spread's with its `..`,
// each from child.
func spreadOperandDocs(items []ast.Node, spreads []ast.Spread, child func(ast.Node) Doc) []Doc {
	ops := ast.Operands(items, spreads)
	elems := make([]Doc, 0, len(ops))
	for _, it := range ops {
		if ast.IsSpreadHead(it, spreads) {
			// A spread of a range is written in parentheses, `..(1..4)`, so
			// the spread's `..` and the range's do not run together.
			if _, isRange := it.(*ast.RangeLit); isRange {
				elems = append(elems, Concat(Text("..("), child(it), Text(")")))
				continue
			}
			elems = append(elems, Concat(Text(".."), child(it)))
			continue
		}
		elems = append(elems, child(it))
	}
	return elems
}

// endsInSpread reports whether a literal of n elements with spreads is
// written ending in a spread.
func endsInSpread(n int, spreads []ast.Spread) bool {
	return len(spreads) > 0 && spreads[len(spreads)-1].At == n
}

// firstOperandLine is the line of a literal's first element or spread, 0
// for an empty literal.
func firstOperandLine(items []ast.Node, spreads []ast.Spread) int {
	switch {
	case len(spreads) > 0 && spreads[0].At == 0:
		return spreads[0].Line
	case len(items) > 0:
		return nodeStartLine(items[0])
	}
	return 0
}

// mapLitParts is a map literal's list items in the order written: the
// nodes holding their comments (a spread's head, an entry's key), the
// nodes they end with (a spread's head, an entry's value), and the
// document of each, a spread's with its `..`, an entry's `key => value`.
func mapLitParts(v *ast.MapLit, child func(ast.Node) Doc, b alignBlock) (nodes, ends []ast.Node, docs []Doc) {
	nodes = make([]ast.Node, 0, len(v.Entries)+len(v.Spreads))
	ends = make([]ast.Node, 0, len(v.Entries)+len(v.Spreads))
	docs = make([]Doc, 0, len(v.Entries)+len(v.Spreads))
	spreads := v.Spreads
	for i := 0; i <= len(v.Entries); i++ {
		for len(spreads) > 0 && spreads[0].At == i {
			nodes = append(nodes, spreads[0].Head)
			ends = append(ends, spreads[0].Head)
			docs = append(docs, Concat(Text(".."), child(spreads[0].Head)))
			spreads = spreads[1:]
		}
		if i < len(v.Entries) {
			e := v.Entries[i]
			nodes = append(nodes, e.Key)
			ends = append(ends, e.Value)
			it := b.item()
			docs = append(docs, it.wrap(Concat(child(e.Key), it.col(0), Text(" => "), child(e.Value))))
		}
	}
	return nodes, ends, docs
}

// structPatternComments is each field's comments, then the rest's, `..`,
// when the pattern ends in one.
func structPatternComments(sp *ast.StructPattern) []*ast.ItemComments {
	out := make([]*ast.ItemComments, len(sp.Fields), len(sp.Fields)+1)
	for i := range sp.Fields {
		out[i] = &sp.Fields[i].Comments
	}
	if sp.Rest {
		out = append(out, &sp.RestComments)
	}
	return out
}

// paramsComments is each parameter's comments.
func paramsComments(params []ast.Param) []*ast.ItemComments {
	out := make([]*ast.ItemComments, len(params))
	for i := range params {
		out[i] = &params[i].Comments
	}
	return out
}

// typeParamsComments is each type parameter's comments.
func typeParamsComments(params []ast.TypeParam) []*ast.ItemComments {
	out := make([]*ast.ItemComments, len(params))
	for i := range params {
		out[i] = &params[i].Comments
	}
	return out
}

// mapPatternKeys is mapKeys for a map pattern.
func mapPatternKeys(entries []ast.MapPatternEntry) []ast.Node {
	out := make([]ast.Node, len(entries))
	for i, e := range entries {
		out[i] = e.Key
	}
	return out
}

// patternItems writes each of nodes as an item of a pattern's brackets (an
// enum payload, a tuple's or a list's elements) and gives each item's
// comments, reporting whether any holds one. A comment the list's parser
// left between two items (after a bare `..`, before its comma) is on an
// item's DanglingBefore or DanglingAfter. As an item's it is written inside
// the brackets, above or below it, where the next parse reads it as the
// item's own. A comment written inside parentheses that only group an item
// (`.Some((` then `// why` then `v))`) is not among them: the parser
// records it apart (ast.ItemComments.Parens), and it left the pattern
// (hoistPatternComments).
func patternItems(nodes []ast.Node) ([]Doc, []*ast.ItemComments, bool) {
	docs := make([]Doc, len(nodes))
	var cs []*ast.ItemComments
	for i, n := range nodes {
		c := itemComments(n)
		docs[i] = emitPatternItem(n)
		if d, ok := n.(ast.HasDangling); ok && patternTakesDangling(n) {
			before, after := d.GetDanglingBefore(), d.GetDanglingAfter()
			if len(before) > 0 || len(after) > 0 {
				merged := &ast.ItemComments{}
				if c != nil {
					merged.Trailing = c.Trailing
					merged.Before = append(merged.Before, c.Before...)
					merged.After = append(merged.After, c.After...)
				}
				merged.Before = append(merged.Before, before...)
				merged.After = append(append([]ast.Trivia(nil), after...), merged.After...)
				c = merged
			}
		}
		if c != nil {
			if cs == nil {
				cs = make([]*ast.ItemComments, len(nodes))
			}
			cs[i] = c
		}
	}
	return docs, cs, cs != nil
}

// patternTakesDangling reports whether emitPattern writes n's dangling
// comments around it (withDangling).
func patternTakesDangling(n ast.Node) bool {
	switch n.(type) {
	case *ast.IdentPattern, *ast.WildcardPattern, *ast.TuplePattern, *ast.StructPattern,
		*ast.EnumPattern, *ast.ListPattern, *ast.MapPattern, *ast.AsPattern, *ast.OrPattern:
		return true
	}
	return false
}

// emitPatternItem is emitPattern without the dangling comments
// patternItems writes as the item's.
func emitPatternItem(n ast.Node) Doc {
	if !patternTakesDangling(n) {
		return emitPattern(n)
	}
	return emitPatternNode(n)
}

// brokenAfterOpen reports whether the source breaks the line between a
// literal's opening bracket, on line open, and its first element, which
// starts on line first (0 when it has none). A list, vector, set, map,
// tuple or struct literal, or a list, map or struct pattern, broken there
// stays broken whatever its width, as Prettier keeps an object expanded;
// the author joins it again by deleting that one line break. Only this
// break counts: line breaks between later elements do not. The broken form
// starts its first element on the line below the bracket, so a second
// format finds the same break and keeps it.
func brokenAfterOpen(open, first int) bool {
	return open > 0 && first > open
}

// itemsBrokenAfterOpen is brokenAfterOpen for a literal whose first element
// is the first of items.
func itemsBrokenAfterOpen(open int, items []ast.Node) bool {
	return len(items) > 0 && brokenAfterOpen(open, nodeStartLine(items[0]))
}

// keepsBrokenList reports whether a list is written one element per line
// because its source is: the first of items starts on a line below open,
// the line of the list's opening bracket, and one of elems, the items'
// documents, breaks across lines whatever the width (a literal written
// across lines, an element holding a comment).
//
// Such an element is LocalBroken, hidden from the list's fits check, so
// on its own the list would fit and hug it (`f(Point{`). When the list
// broke for width instead, the next format would read the element as
// written across lines and hug it then; a list already broken this way
// stays broken.
func keepsBrokenList(open int, items []ast.Node, elems []Doc) bool {
	return len(items) > 0 && keepsBrokenLines(open, nodeStartLine(items[0]), elems)
}

// keepsBrokenLines is keepsBrokenList given the line the first element
// starts on.
func keepsBrokenLines(open, first int, elems []Doc) bool {
	if open <= 0 || first <= open {
		return false
	}
	for _, e := range elems {
		if containsHardLine(e) {
			return true
		}
	}
	return false
}

// brokenList is the broken form of emitBracedList's group, one element per
// line, with a comma after the last when lastComma is set, and ends, the
// node each element ends with (listDoc).
func brokenList(open, close string, elems []Doc, lastComma bool, ends []ast.Node) Doc {
	return listDoc(onePerLine, open, close, elems, nil, ends, nil, lastComma)
}
