package analysis

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// The keywords a declaration by the general rule (ast.KeywordDecl) may
// name. `message` expands into the function it declares
// (ExpandDeclarations); `noun` is parsed and refused until nouns are built.
// Any other keyword is an extension's, which a file imports
// (extension_expand.go).
const (
	keywordMessage = "message"
	keywordNoun    = "noun"
)

// unexpandedKeywordError is the error at a keyword declaration nothing
// expanded: one whose keyword Nomi does not know and no import brings, one
// whose extension cannot run where the file is, or one Nomi does not build
// yet.
func (c *checker) unexpandedKeywordError(n *ast.KeywordDecl) TypeError {
	e := TypeError{Line: n.Line, Col: n.Col, EndLine: n.Line, EndCol: n.Col + len(n.Keyword)}
	switch n.Keyword {
	case keywordNoun:
		e.Message = "`noun` declarations are not supported yet"
		return e.WithHint("until nouns are built, a message takes a noun's text as a `String` parameter")
	case keywordMessage:
		// LowerDerives expands every message; one that reaches the checker
		// is a defect of the path that prepared its file.
		e.Message = "this `message` declaration was not expanded, a defect in Nomi"
		return e
	}
	if sym := c.fa.ModuleScope.Lookup(n.Keyword); sym != nil && sym.Kind == SymbolExtension {
		e.Message = fmt.Sprintf("this `%s` declaration was not expanded: an extension expands declarations in a module, a directory with a nomi.toml whose go.mod requires the extension's module", n.Keyword)
		return e
	}
	e.Message = fmt.Sprintf("unknown declaration keyword `%s`", n.Keyword)
	return e.WithHint(fmt.Sprintf("two names in a row start a declaration such as `message %s(...)`; `message` is the keyword Nomi knows, and an extension's keyword is imported from the module that declares it, as `import mylib.{%s}`", n.Name, n.Keyword))
}

// checkExtensionDecl checks `extension name: Type`: the type is one the
// file declares, and the file implements std/extension's `Extension` for
// it, which is what the compiler runs.
func (c *checker) checkExtensionDecl(n *ast.ExtensionDecl, nodes []ast.Node) {
	if _, err := ResolveTypeExpr(n.Impl, c.reg, nil, c.fa.References); err != nil {
		c.errors = append(c.errors, errAt(n.Impl, err.Error()))
		return
	}
	impl := TypeExprBaseName(n.Impl)
	for _, node := range nodes {
		b, ok := node.(*ast.ImplBlock)
		if ok && b.Interface != nil && TypeExprBaseName(b.Interface) == "Extension" && TypeExprBaseName(b.Receiver) == impl {
			return
		}
	}
	c.errors = append(c.errors, errAt(n.Impl, fmt.Sprintf("`%s` implements no `Extension` in this file, so the extension `%s` has nothing to run", impl, n.Name)).
		WithHint(fmt.Sprintf("write `impl Extension for %s { fn request(...) ... fn expand(...) ... }` beside the declaration, with `Extension` from std/extension", impl)))
}
