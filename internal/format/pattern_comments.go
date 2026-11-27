package format

import (
	"reflect"
	"sort"

	"github.com/nomi-language/nomi/internal/ast"
)

// hoistPatternComments moves each comment written inside parentheses that
// only group a pattern, `(` then `// why` then `Some(n))`, to the comments
// above the line the pattern's construct starts on. A pattern never keeps
// parentheses for a comment.
//
// The tree has no node for those parentheses, so the parser hangs their
// comments on the pattern inside them (parser.unlistItem, DanglingBefore and
// DanglingAfter), at any depth: a payload, a tuple's element, a field's
// pattern, an alternative. A comment that is an item's in a pattern's own
// brackets (`Some(` then `// why` then `n)`) has a slot, ast.ItemComments,
// and stays in the brackets.
//
// The comments of one pattern go, in source order, to the nearest slot
// above it that starts a line (commentSlot): the leading comments of the
// statement or `case` arm the pattern is written in, or of the `fn`, `test`
// or group `subtests` whose header holds it; the comments before a piped
// `|> subtests` stage; and for an `else if`, the comments that end the
// branch above it. The next parse reads them there, so a second format
// changes nothing.
//
// hoist names every place the grammar takes a pattern. A pattern reached
// any other way (RenderPattern, a tree this pass did not run over) keeps
// its comments, and emitPattern writes them (withDangling).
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
	for _, p := range params {
		hoistFrom(p.Destructure, into)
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
		} else {
			hoist(arms[i].Pattern, arm)
		}
		hoist(arms[i].Guard, arm)
		hoist(arms[i].Body, arm)
	}
}

// hoistFrom moves the comments of the parentheses around the pattern root,
// and around each pattern in it, to into, in source order. With no slot to
// move them to they stay.
//
// Those are the dangling comments of every node under root but one kind: a
// comment the parser left between two items of a tuple's, a list's or a
// payload's brackets (after a bare `..`, before its comma) is on an item
// too, outside the item's extent. That one is the list's, and patternItems
// writes it in the brackets. An item's extent takes in the parentheses that
// group it (parser.parseSinglePattern), so a comment inside the extent was
// written in them.
func hoistFrom(root ast.Node, into commentSlot) {
	if ast.IsNilNode(root) || into == nil {
		return
	}
	var moved []ast.Trivia
	var take func(n ast.Node, item bool)
	take = func(n ast.Node, item bool) {
		for _, f := range danglingFields(n) {
			var kept []ast.Trivia
			for _, t := range f.Interface().([]ast.Trivia) {
				if item && !insideExtent(n, t) {
					kept = append(kept, t)
				} else {
					moved = append(moved, t)
				}
			}
			f.Set(reflect.ValueOf(kept))
		}
		ast.Children(n, func(c ast.Node) { take(c, hasItems(n)) })
	}
	take(root, false)
	sort.SliceStable(moved, func(i, j int) bool {
		return moved[i].Line < moved[j].Line || moved[i].Line == moved[j].Line && moved[i].Col < moved[j].Col
	})
	for _, t := range moved {
		into(t)
	}
}

// hasItems reports whether n's sub-patterns are the items of its brackets,
// which patternItems writes with their comments.
func hasItems(n ast.Node) bool {
	switch n.(type) {
	case *ast.TuplePattern, *ast.ListPattern, *ast.EnumPattern:
		return true
	}
	return false
}

// insideExtent reports whether the comment t stands inside n's extent.
func insideExtent(n ast.Node, t ast.Trivia) bool {
	h, ok := n.(ast.HasSpan)
	if !ok || h.GetSpan().IsZero() {
		return false
	}
	s := h.GetSpan()
	afterStart := t.Line > s.StartLine || t.Line == s.StartLine && t.Col >= s.StartCol
	beforeEnd := t.Line < s.EndLine || t.Line == s.EndLine && t.Col < s.EndCol
	return afterStart && beforeEnd
}

// danglingFields is n's settable DanglingBefore and DanglingAfter, those
// that hold a comment.
func danglingFields(n ast.Node) []reflect.Value {
	var out []reflect.Value
	for _, name := range []string{"DanglingBefore", "DanglingAfter"} {
		if f := danglingField(n, name); f.IsValid() && f.Len() > 0 {
			out = append(out, f)
		}
	}
	return out
}
