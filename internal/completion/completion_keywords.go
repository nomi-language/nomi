package completion

import (
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
	"github.com/nomi-language/nomi/internal/textpos"
)

// keywordShape is a keyword that opens a block, and the snippet it inserts
// at a statement start, an operand or the top level. In the body, `\t` is
// one indentation step below the keyword's line.
type keywordShape struct {
	snippet, detail string
}

var keywordShapes = map[string]keywordShape{
	"if":     {"if ${1:condition} then\n\t$0\nend", "if condition then … end"},
	"case":   {"case ${1:value}\n\t$0\nend", "case value … end"},
	"fn":     {"fn ${1:name}(${2}) -> ${3:Unit}\n\t$0\nend", "fn name(…) -> Type … end"},
	"struct": {"struct ${1:Name}\n\t$0\nend", "struct Name … end"},
	"enum":   {"enum ${1:Name}\n\t$0\nend", "enum Name … end"},
	"impl":   {"impl ${1:Interface} for ${2:Type}\n\t$0\nend", "impl Interface for Type … end"},
	"test":   {"test \"${1:name}\"\n\tassert $0\nend", "test \"name\" … end"},
	"group":  {"group \"${1:name}\"\n\t$0\nend", "group \"name\" … end"},
}

// ifElseShape is the `if` with its `else`, which an `if` whose value is not
// Unit needs. It is offered beside `if`, and only as a snippet.
var ifElseShape = keywordShape{"if ${1:condition} then\n\t${2}\nelse\n\t$0\nend", "if condition then … else … end"}

// shapedKeywordCandidates offers words as keywords, those that open a block
// inserting their shape as a snippet. Without snippet support the item
// inserts the bare keyword, as it always did. The snippet replaces the
// keyword's item rather than joining it: with the bare item beside it, every
// `if` would be listed twice, and the bare one inserts no more than typing
// the word does.
func (r *completionRequest) shapedKeywordCandidates(words []string) []candidate {
	out := keywordCandidates(words)
	if !r.shapesFit() {
		return out
	}
	indent := r.lineIndent()
	for i := range out {
		if shape, ok := keywordShapes[out[i].label]; ok {
			out[i].snippet = shapeText(shape.snippet, indent)
			out[i].detail = shape.detail
			out[i].asIs = true
		}
		if out[i].label == "if" && r.env.Snippets {
			out = append(out, candidate{
				label:    "if else",
				kind:     KindKeyword,
				locality: 2,
				snippet:  shapeText(ifElseShape.snippet, indent),
				detail:   ifElseShape.detail,
				asIs:     true,
			})
		}
	}
	return out
}

// shapesFit reports whether a multi-line shape can be written at the
// cursor: not on a `//!` line, whose later lines would need the prompt too,
// and not inside a string's `${...}`.
func (r *completionRequest) shapesFit() bool {
	offs := r.starts
	line := r.doc.Content[offs[textpos.LineOf(offs, r.ctx.start)]:r.ctx.start]
	if strings.HasPrefix(strings.TrimLeft(line, " \t"), "//!") {
		return false
	}
	if r.ctx.hit == nil {
		return true
	}
	for _, step := range r.ctx.hit.path {
		switch step.iface().(type) {
		case *ast.StringInterp, *ast.TaggedString:
			return false
		}
	}
	return true
}

// shapeText indents a shape's later lines for a keyword written on a line
// indented by indent: render then sends them relative to that line.
func shapeText(snippet, indent string) string {
	step := strings.Repeat(" ", format.IndentWidth)
	lines := strings.Split(snippet, "\n")
	for i := 1; i < len(lines); i++ {
		lines[i] = indent + strings.ReplaceAll(lines[i], "\t", step)
	}
	return strings.Join(lines, "\n")
}
