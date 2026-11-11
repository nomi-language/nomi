package analysis

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// blockStructHint is the help on a mismatch whose value is a block holding
// one name, `{name}`, where a struct is expected: the brace opened a block
// whose value is the name (spec §3 *Braces*), and the struct with the field
// `name` is written `{name:}`. Otherwise it is empty. Only a block over
// several lines reaches here: the parser reports `{name}` on one line.
func blockStructHint(want Type, expr ast.Node) string {
	b, ok := expr.(*ast.Block)
	if !ok || len(b.Stmts) != 1 {
		return ""
	}
	stmt := b.Stmts[0]
	if es, ok := stmt.(*ast.ExprStmt); ok {
		stmt = es.Expr
	}
	id, ok := stmt.(*ast.Ident)
	if !ok {
		return ""
	}
	switch resolveTypeVar(want).(type) {
	case *AnonStructType, *StructType:
	default:
		return ""
	}
	return fmt.Sprintf("`{%s}` is a block whose value is `%s`; the struct with the field `%s` is `{%s:}`", id.Name, id.Name, id.Name, id.Name)
}
