package analysis

import (
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
)

// `must expr`: expr's type must be a `Result<T, E>` or an
// `Option<T>`, and the `must`'s type is T. An Err or a None traps at run time
// (internal/irbuild's unwrap.go).
//
// As a pipe stage, `x |> must f()`, the `must` unwraps the stage's result: the pipe
// is checked as `x |> f()`, then unwrapped.

// checkUnwrap checks `must expr`.
func (c *checker) checkUnwrap(n *ast.Unwrap) Type {
	return c.unwrapBang(n, n.Expr, c.checkNode(n.Expr))
}

// checkUnwrapStage checks a pipe whose stage is unwrapped, `x |> must f()`.
func (c *checker) checkUnwrapStage(n *ast.Binary, stage *ast.Unwrap) Type {
	plain := *n
	plain.Right = stage.Expr
	return c.unwrapBang(stage, &plain, c.checkBinary(&plain, nil))
}

// unwrapBang is the type of `must` n over expr, whose type is ty: the payload
// of a Result's Ok or an Option's Some. Anything else is an error at the `must`.
func (c *checker) unwrapBang(n *ast.Unwrap, expr ast.Node, ty Type) Type {
	if ty == nil {
		return nil
	}
	if et, ok := resolveTypeVar(ty).(*EnumType); ok && isTryOperandName(et.Name) && len(et.TypeArgs) > 0 {
		if n.Line > 0 {
			c.fa.References[Pos{Line: n.Line, Col: n.Col}] = &Symbol{
				Name:  "must",
				Kind:  SymbolTryOp,
				Pos:   Pos{Line: n.Line, Col: n.Col},
				Span:  len("must"),
				TryOp: &TryOpInfo{InputTy: et, Bang: true},
			}
		}
		c.noteUnwrapped(n, "must", et.TypeArgs[0])
		if isStdType(et, stdResultType) && len(et.TypeArgs) == 2 && et.TypeArgs[1] != nil {
			// An Err traps, showing its error by Display.
			c.displayUses = append(c.displayUses, displayUse{at: n, t: et.TypeArgs[1], failure: true})
		}
		return et.TypeArgs[0]
	}
	source := UnwrapSource(expr)
	e := TypeError{Line: n.Line, Col: n.Col, Message: c.typef("`must` unwraps a Result or an Option, and `%s` is %s", source, ty)}
	if TypesEqual(resolveTypeVar(ty), TypeBool) {
		e = e.WithHint("to stop the program when `" + source + "` is False, write `assert " + source + "`")
	} else {
		e = e.WithHint("remove the `must`: the value is not wrapped")
	}
	c.report(e)
	return nil
}

// UnwrapSource is the expression a `must` unwraps, as the program wrote it, on
// one line: the text a failed `must` reports and a type error quotes.
func UnwrapSource(expr ast.Node) string {
	return oneLine(format.RenderNode(expr))
}

// patternSource is a pattern's source on one line, as UnwrapSource writes an
// expression.
func patternSource(pattern ast.Node) string {
	return oneLine(format.RenderPattern(pattern))
}

// oneLine joins text's lines, each trimmed, with single spaces.
func oneLine(text string) string {
	if !strings.Contains(text, "\n") {
		return text
	}
	lines := strings.Split(text, "\n")
	for i := range lines {
		lines[i] = strings.TrimSpace(lines[i])
	}
	return strings.Join(lines, " ")
}
