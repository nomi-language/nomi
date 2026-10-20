package analysis

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
)

// The keywords a declaration by the general rule (ast.KeywordDecl) may
// name. `message` expands into the function it declares
// (ExpandDeclarations); `noun` is parsed and refused until nouns are built.
const (
	keywordMessage = "message"
	keywordNoun    = "noun"
)

// unexpandedKeywordError is the error at a keyword declaration nothing
// expanded: one whose keyword Nomi does not know, or one it does not build
// yet.
func unexpandedKeywordError(n *ast.KeywordDecl) TypeError {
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
	e.Message = fmt.Sprintf("unknown declaration keyword `%s`", n.Keyword)
	return e.WithHint(fmt.Sprintf("two names in a row start a declaration such as `message %s(...)`; `message` is the keyword Nomi knows", n.Name))
}
