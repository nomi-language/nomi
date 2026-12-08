package analysis

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/parser"
)

// VariantPatternNeedsPayloadCode tags the error for a variant pattern that
// writes a variant carrying data by its name alone: `Err` for `Err(_)`,
// `.Circle` for `.Circle{..}`. Its argument is the variant's name.
const VariantPatternNeedsPayloadCode = "variant-pattern-needs-payload"

// checkVariantPatternPayload requires the variant pattern n, over the
// variant found whose payload at the subject's instance is dataType, to
// write its payload when the variant carries data (spec §10 *Variant
// patterns*). A bare name matches only a variant with no data: `None`,
// `True`, or an `embeds` of a zero-sized type. Without this, the formatter
// rewriting `Err(_)` to `Err` would strip a binding the reader needs, and
// a field added to a variant would go unseen at a bare arm.
func (c *checker) checkVariantPatternPayload(n *ast.EnumPattern, found *VariantDef, dataType Type) {
	if n.Payload != nil || n.Binding != "" {
		return
	}
	name := found.Name
	var e TypeError
	switch {
	case found.Kind == VariantStruct && len(found.Fields) > 0:
		// The second example binds the first field, and ends in `..` when
		// there are more, so it is a pattern the checker accepts.
		field := found.Fields[0].Name + ":"
		if len(found.Fields) > 1 {
			field += ", .."
		}
		e = TypeError{Line: n.Line, Col: n.Col, Message: fmt.Sprintf(
			"variant %s carries data; pattern needs an explicit payload (e.g. %s{..} or %s{%s})",
			name, name, name, field)}
		if sp, ok := spanOf(n); ok {
			e.EndLine, e.EndCol = sp.EndLine, sp.EndCol
			e.Fix = parser.Replace("Write `"+name+"{..}`", sp.EndLine, sp.EndCol, sp.EndLine, sp.EndCol, "{..}")
		}
	case !variantIsValue(found, dataType):
		e = TypeError{Line: n.Line, Col: n.Col, Message: fmt.Sprintf(
			"variant %s carries data; pattern needs an explicit payload (e.g. %s(_) or %s(name))",
			name, name, name)}
	default:
		return
	}
	c.report(e.coded(VariantPatternNeedsPayloadCode, name))
}
