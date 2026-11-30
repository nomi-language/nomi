package highlight

import (
	"slices"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/virtualproject"
)

// FrameLines answers the lines of the Nomi file src that are its frame,
// the lines a program has whatever it does, which a ```nomi-run frame
// block draws muted: every line of each import declaration, the line that
// opens `fn main`, and the line of the `end` that closes it. The lines are
// 1-based and in order, and main reports whether src declares a top-level
// `main`. A file with neither answers no lines, not nil. A src that does not
// parse answers nil and false: the page then keeps the frame it last knew.
func FrameLines(src string) (lines []int, main bool) {
	nodes, err := parser.Parse(lexer.Lex(src))
	if err != nil {
		return nil, false
	}
	lines = []int{}
	for _, n := range nodes {
		switch d := n.(type) {
		case *ast.ImportStmt, *ast.ImportBlock:
			span := n.(ast.HasSpan).GetSpan()
			for l := span.StartLine; l <= span.EndLine; l++ {
				lines = append(lines, l)
			}
		case *ast.FuncDef:
			if d.Name == "main" && !main {
				main = true
				lines = append(lines, d.Span.StartLine)
				if d.Span.EndLine != d.Span.StartLine {
					lines = append(lines, d.Span.EndLine)
				}
			}
		}
	}
	slices.Sort(lines)
	return lines, main
}

// FrameLinesIn answers FrameLines of the file name names (`main.nomi`),
// its text as its tab holds it, or nil when the program has no such file.
func (p *Program) FrameLinesIn(name string) []int {
	if p == nil {
		return nil
	}
	f, ok := p.files[virtualproject.NormalizeModuleName(name)]
	if !ok {
		return nil
	}
	lines, _ := FrameLines(f.Source)
	return lines
}
