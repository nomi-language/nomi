package analysis

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// LocalTypeFunctionsCode is the code of the error for a function or `once`
// written in the body of a type declared inside a function body.
// Such a type has no functions of its own. Args are the type's name and the
// item's.
const LocalTypeFunctionsCode = "local-type-functions"

// reportLocalTypeFunctions reports each item in the body of decl, a type
// declared inside a function body. A file-level declaration's items
// are its inherent block's by then (ast.LowerTypeBodies), so this sees only
// a block-local one's.
func (c *checker) reportLocalTypeFunctions(decl ast.Node) {
	typeName := ""
	switch d := decl.(type) {
	case *ast.StructDef:
		typeName = d.Name
	case *ast.EnumDef:
		typeName = d.Name
	case *ast.TypeDef:
		typeName = d.Name
	}
	for _, item := range ast.TypeBodyItems(decl) {
		name := ""
		switch it := item.(type) {
		case *ast.FuncDef:
			name = it.Name
		case *ast.ExternFunc:
			name = it.Name
		case *ast.OnceBinding:
			name = it.Name
		}
		line, col := item.LineNum(), 0
		if s, ok := item.(ast.HasSpan); ok && !s.GetSpan().IsZero() {
			line, col = s.GetSpan().StartLine, s.GetSpan().StartCol
		}
		c.report(TypeError{Line: line, Col: col, Code: LocalTypeFunctionsCode, Args: []string{typeName, name},
			Message: fmt.Sprintf("`%s` is declared in a function body, and a type declared in a body has no functions: declare `%s` at file level to give it `%s`", typeName, typeName, name)})
	}
}
