package ast

// LastBranch is the block an `if` ends with: its final `else`, or its
// `then` when it has no `else`. Nothing closes it in the inline form, so
// what is written after it on its line belongs to it. The last branch of
// an `else if` chain is its last rung's.
func (n *If) LastBranch() *Block {
	for {
		switch e := n.Else.(type) {
		case nil:
			return n.Then
		case *Block:
			return e
		case *If:
			n = e
		default:
			return nil
		}
	}
}

// BranchPipe is the first `|>` of the pipeline that a branch's one
// expression is with no parentheses around it, perhaps ascribed (`b |> f()
// as T`), or nil when the branch is anything else. An inline `if` may not
// end with such a branch (spec §8 *`if`/`else`*): the parser refuses it,
// and whatever writes an inline `if` puts the pipeline in parentheses.
func BranchPipe(branch Node) *Binary {
	if s, ok := branch.(*ExprStmt); ok {
		branch = s.Expr
	}
	var first *Binary
	for {
		switch v := branch.(type) {
		case *Ascription:
			branch = v.Value
			continue
		case *Binary:
			if v.Op == "|>" {
				first, branch = v, v.Left
				continue
			}
		}
		return first
	}
}
