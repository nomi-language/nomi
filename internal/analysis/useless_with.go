package analysis

import "github.com/nomi-language/nomi/internal/ast"

// UselessWithCode tags the error for a `with` that no statement follows in
// its block.
const UselessWithCode = "useless-with"

// checkUselessWith reports a `with` that is the last statement of block: it
// replaces its field until the block ends, which is at once, so no code
// reads the replacement. Of several that end a block only the last is
// reported, as only the first unreachable statement is: the value of a
// later `with` may read the field an earlier one replaces.
//
// A group's `setup` body is not asked (checkBlockStatements): its
// replacements stay in force for the body of the test it serves.
func checkUselessWith(block *ast.Block) (TypeError, bool) {
	if block == nil || len(block.Stmts) == 0 {
		return TypeError{}, false
	}
	with, ok := block.Stmts[len(block.Stmts)-1].(*ast.With)
	if !ok || with == nil || IsSynthesizedLine(with.Line) {
		return TypeError{}, false
	}
	return TypeError{
		Line:    with.Line,
		Col:     with.Col,
		Message: "this `with` has nothing after it in its block to apply to",
		Hints: []string{"a `with` replaces the field until the end of its block: " +
			"put the code that needs it after the `with`, in the same block"},
		Code: UselessWithCode,
	}, true
}
