package analysis

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/parser"
)

// PartialStructPatternCode tags the error for a struct pattern that leaves
// out a field of the struct or variant it matches and does not end in `..`.
// Its arguments are the fields it leaves out, in declaration order.
const PartialStructPatternCode = "partial-struct-pattern"

// maxListedFields is how many left-out fields the message names before it
// counts the rest.
const maxListedFields = 5

// checkStructPatternNamesAll requires the struct pattern n to name every
// field of fields, the fields of the struct or variant it matches, or to
// end in `..` (spec §10 *Struct Destructuring*). variant is the variant a
// variant pattern names, nil for a struct's. A variant that embeds an opaque struct
// outside its file shows no field to name, and its pattern names none.
func (c *checker) checkStructPatternNamesAll(n *ast.StructPattern, fields []FieldDef, variant *VariantDef) {
	if n.Rest || len(fields) == 0 {
		return
	}
	if variant != nil && variant.Kind == VariantEmbedded {
		if name, _ := c.opaqueOutside(variant.Embedded); name != "" {
			return
		}
	}
	named := make(map[string]bool, len(n.Fields))
	for _, f := range n.Fields {
		named[f.Name] = true
	}
	var missing []string
	for _, f := range fields {
		if !named[f.Name] {
			missing = append(missing, f.Name)
		}
	}
	if len(missing) == 0 {
		return
	}
	head := "struct"
	if n.TypeName != nil {
		head = n.TypeName.TypeString()
	}
	quoted := make([]string, 0, maxListedFields)
	for i, name := range missing {
		if i == maxListedFields {
			break
		}
		quoted = append(quoted, "'"+name+"'")
	}
	list := quoted[0]
	switch {
	case len(missing) > maxListedFields:
		list = strings.Join(quoted, ", ") + fmt.Sprintf(" and %d more", len(missing)-maxListedFields)
	case len(quoted) > 1:
		list = strings.Join(quoted[:len(quoted)-1], ", ") + " and " + quoted[len(quoted)-1]
	}
	noun := "field"
	if len(missing) > 1 {
		noun = "fields"
	}
	e := TypeError{Line: n.Line, Col: n.Col,
		Message: fmt.Sprintf("this %s pattern leaves out the %s %s", head, noun, list)}
	sp, spanned := spanOf(n)
	if spanned {
		e.EndLine, e.EndCol = sp.EndLine, sp.EndCol
	}
	bare := variant != nil && variant.Kind == VariantStruct && len(n.Fields) == 0 && n.TypeName != nil
	if bare {
		e = e.WithHint(fmt.Sprintf("write `%s` to match the variant alone", n.TypeName.TypeString()))
	}
	e = e.WithHint(fmt.Sprintf("name each field it leaves out (`%s: _` matches one without binding it), or end the pattern with `..` to leave the rest unmatched", missing[0]))
	e = e.coded(PartialStructPatternCode, missing...)
	if spanned {
		e.Fix = restFix(n, sp, bare)
	}
	c.report(e)
}

// restFix is the edit that answers checkStructPatternNamesAll's error for
// n, whose extent is sp. With bare, a variant pattern that names no field
// written as its name and `{}`, it drops the braces: `.NotFound{}` is
// `.NotFound`. Otherwise it ends the pattern with `..`: `, ..` after its
// last field, or `..` inside empty braces. It is nil when the source's
// shape is not one it can tell from the pattern.
func restFix(n *ast.StructPattern, sp ast.Span, bare bool) *parser.Fix {
	closeLine, closeCol := sp.EndLine, sp.EndCol-1
	if bare && sp.StartLine == sp.EndLine && sp.EndCol == sp.StartCol+len(n.TypeName.TypeString())+2 {
		name := n.TypeName.TypeString()
		return parser.Replace("Write `"+name+"`", closeLine, closeCol-1, closeLine, closeCol+1, "")
	}
	if len(n.Fields) == 0 {
		return parser.Replace("End the pattern with `..`", closeLine, closeCol, closeLine, closeCol, "..")
	}
	line, col, ok := patternFieldEnd(n.Fields[len(n.Fields)-1], n.Line)
	if !ok {
		return nil
	}
	return parser.Replace("End the pattern with `..`", line, col, line, col, ", ..")
}

// patternFieldEnd is the position one past the last character of the
// struct pattern field f: its pattern's, its binding's, or a punned
// field's colon. line is the pattern's, for a field with no line of its
// own.
func patternFieldEnd(f ast.StructPatternField, line int) (int, int, bool) {
	if f.Pattern != nil {
		sp, ok := spanOf(f.Pattern)
		return sp.EndLine, sp.EndCol, ok
	}
	bindingLine := structPatternFieldBindingLine(f, line)
	if f.Binding == f.Name && f.NameLine == bindingLine && f.NameCol == f.BindingCol {
		// `name:`: the colon follows the name.
		return f.NameLine, f.NameCol + len(f.Name) + 1, f.NameLine > 0
	}
	return bindingLine, f.BindingCol + len(f.Binding), f.BindingCol > 0
}
