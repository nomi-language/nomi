package format

import (
	"sort"

	"github.com/nomi-language/nomi/internal/ast"
)

// hoistPatternComments moves each comment written inside parentheses that
// only group a pattern, `(` then `// why` then `Some(n))`, to the comments
// above the line the pattern's construct starts on. A pattern never keeps
// parentheses for a comment.
//
// The tree has no node for those parentheses. The parser records their
// comments on what they group (ast.ItemComments.Parens), at any depth: a
// payload, a tuple's element, a field's pattern, an alternative, a
// parameter's or a destructured name. Those are the comments this pass
// moves, and no others: a comment that is an item's in a pattern's own
// brackets (`Some(` then `// why` then `n)`) stays in the brackets, and one
// the parser could place nowhere (after a bare `..`) stays on the node
// nearest it.
//
// The comments of one pattern go, in source order, to the nearest slot
// above it that starts a line (commentSlot): the leading comments of the
// statement or `case` arm the pattern is written in, or of the `fn`, `test`
// or group `subtests` whose header holds it; the comments before a piped
// `|> subtests` stage; and for an `else if`, the comments that end the
// branch above it. The next parse reads them there, so a second format
// changes nothing.
//
// hoist names every place the grammar takes a pattern. Nothing else writes
// these comments: a pattern this pass did not run over (RenderPattern) is
// written without them.
func hoistPatternComments(nodes []ast.Node) {
	for _, n := range nodes {
		hoist(n, leadingSlot(n, nil))
	}
}

// commentSlot takes a comment hoisted out of a pattern, as the last comment
// of a place that is written on lines of its own.
type commentSlot func(ast.Trivia)

// leadingSlot is n's leading comments, the lines above the line n starts,
// or outer for a node that keeps no comments.
func leadingSlot(n ast.Node, outer commentSlot) commentSlot {
	if h, ok := n.(ast.HasTrivia); ok && !ast.IsNilNode(n) {
		return h.AddLeading
	}
	return outer
}

// hoist moves the comments of each pattern under n to the slot of the
// construct it is written in; into is the slot of the construct n is in.
func hoist(n ast.Node, into commentSlot) {
	if ast.IsNilNode(n) {
		return
	}
	// A declaration's parameters are in its header, below its own
	// comments. A lambda's are on the line of the statement holding it;
	// its body's statements are lines of their own (Block).
	params, declares := paramsOf(n)
	if declares {
		into = leadingSlot(n, into)
	}
	for i := range params {
		// A parameter that is a name alone keeps no pattern node, and
		// holds the comments of the name's parentheses itself.
		hoistParens(takeParens(takeItemParens(nil, &params[i].Comments), params[i].Destructure), into)
	}
	switch v := n.(type) {
	case *ast.Block:
		for _, s := range v.Stmts {
			hoist(s, leadingSlot(s, into))
		}
		return
	case *ast.TestDecl:
		into = v.AddLeading
		hoistFrom(v.ContextPattern, into)
	case *ast.GroupSubtests:
		into = v.AddLeading
		hoistFrom(v.Pattern, into)
	case *ast.Subtests:
		if v.Piped {
			// `rows` then `|> subtests pattern`: the stage's line has
			// comments of its own above it.
			stage := func(t ast.Trivia) { v.StageLeading = append(v.StageLeading, t) }
			hoist(v.Rows, into)
			hoistFrom(v.Pattern, stage)
			hoist(v.Pattern, stage)
			hoist(v.Name, stage)
			hoist(v.Body, into)
			return
		}
		hoistFrom(v.Pattern, into)
	case *ast.PatternBinding:
		hoistFrom(v.Pattern, into)
	case *ast.PatternDestructure:
		hoistFrom(v.Pattern, into)
	case *ast.Is:
		hoistFrom(v.Pattern, into)
	case *ast.If:
		hoistFrom(v.CondPattern, into)
		if next, ok := v.Else.(*ast.If); ok && next != nil && v.Then != nil {
			// `else if` starts a line below the branch before it, and the
			// comments above that line are the ones that end the branch.
			hoist(v.Cond, into)
			hoist(v.Then, into)
			hoist(next, v.Then.AddTrailing)
			return
		}
	case *ast.Case:
		hoist(v.Value, into)
		hoistArms(v.Branches, v.Value != nil)
		return
	case *ast.BindingElse:
		hoist(v.Block, into)
		hoistArms(v.Arms, true)
		return
	case *ast.Binary:
		// A `case` that is a pipe stage has no subject of its own: its
		// arms match the piped value.
		if stage, ok := v.Right.(*ast.Case); ok && v.Op == "|>" && stage != nil && stage.Value == nil {
			hoist(v.Left, into)
			hoistArms(stage.Branches, true)
			return
		}
	}
	ast.Children(n, func(c ast.Node) { hoist(c, into) })
}

// paramsOf is the parameters of n, a node that takes a parameter list, and
// whether n is a declaration, which starts a line, and not a lambda.
func paramsOf(n ast.Node) (params []ast.Param, declares bool) {
	switch v := n.(type) {
	case *ast.FuncDef:
		return v.Params, true
	case *ast.InterfaceMethod:
		return v.Params, true
	case *ast.ExternFunc:
		return v.Params, true
	case *ast.KeywordDecl:
		return v.Params, true
	case *ast.Lambda:
		return v.Params, false
	}
	return nil, false
}

// hoistArms hoists each arm's comments to the arm's own leading comments.
// patterns says the arms hold patterns: the arms of a `case` with no
// subject are conditions, which are expressions.
func hoistArms(arms []ast.CaseBranch, patterns bool) {
	for i := range arms {
		arm := commentSlot(arms[i].AddLeading)
		if patterns {
			hoistFrom(arms[i].Pattern, arm)
		}
		hoist(arms[i].Pattern, arm)
		hoist(arms[i].Guard, arm)
		hoist(arms[i].Body, arm)
	}
}

// hoistFrom moves the comments of the parentheses around the pattern root,
// and around each pattern in it, to into, in source order.
func hoistFrom(root ast.Node, into commentSlot) {
	hoistParens(takeParens(nil, root), into)
}

// hoistParens gives into each of comments, in source order.
func hoistParens(comments []ast.Trivia, into commentSlot) {
	sort.SliceStable(comments, func(i, j int) bool {
		return comments[i].Line < comments[j].Line || comments[i].Line == comments[j].Line && comments[i].Col < comments[j].Col
	})
	for _, t := range comments {
		into(t)
	}
}

// takeParens takes out of the tree the comments the parser recorded as
// written inside parentheses around the pattern root or around a pattern
// under it (ast.ItemComments.Parens), and appends them to moved. A struct
// pattern's field holds those of its name, which keeps no node.
func takeParens(moved []ast.Trivia, root ast.Node) []ast.Trivia {
	if ast.IsNilNode(root) {
		return moved
	}
	if h, ok := root.(ast.HasItemComments); ok {
		moved = takeItemParens(moved, h.GetItemComments())
	}
	if sp, ok := root.(*ast.StructPattern); ok {
		for i := range sp.Fields {
			moved = takeItemParens(moved, &sp.Fields[i].Comments)
		}
		moved = takeItemParens(moved, &sp.RestComments)
	}
	ast.Children(root, func(c ast.Node) { moved = takeParens(moved, c) })
	return moved
}

// takeItemParens takes c's Parens and appends them to moved.
func takeItemParens(moved []ast.Trivia, c *ast.ItemComments) []ast.Trivia {
	if c == nil || len(c.Parens) == 0 {
		return moved
	}
	moved = append(moved, c.Parens...)
	c.Parens = nil
	return moved
}
