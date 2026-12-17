package hoverdoc

import (
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
)

// The `..` of a literal's spread: a struct update's `{..alice, age: 31}`,
// and each spread of a list, vector, set or map literal, `[..xs, 1]`. Both
// characters answer with what the spread puts into the literal and the
// type it spreads; the head after the `..` answers as its symbol. A bare
// `..` names the value already at the field or key the literal updates,
// and an `old` (`visits: old + 1`) answers as the current value of the
// field or key the checker resolved it to.

// structSpread claims the `..` of a struct update.
func (s *shapeSearch) structSpread(n *ast.StructLit) {
	if n.Spread == nil || n.SpreadLine == 0 {
		return
	}
	s.claim(n.SpreadLine, n.SpreadCol, 2, spanSize(spanOf(n))-1, func() string {
		base := s.spreadSubject(n.Spread)
		if base.dots == "" {
			return ""
		}
		text := "struct update: " + base.dots + " copies every field of " + base.what
		if ty := s.fa.ExprTypes[n]; ty != nil {
			text += " into the new `" + displayValueType(ty) + "`"
		}
		names := make([]string, 0, len(n.Fields))
		for _, f := range n.Fields {
			if f.Name != "" {
				names = append(names, "`"+f.Name+"`")
			}
		}
		switch len(names) {
		case 0:
		case 1:
			text += "; the field written after it (" + names[0] + ") replaces that one"
		default:
			text += "; the fields written after it (" + strings.Join(names, ", ") + ") replace those"
		}
		return text
	})
}

// collectionSpreads claims the `..` of each spread of a list, vector, set
// or map literal n; kind is the literal's shape.
func (s *shapeSearch) collectionSpreads(n ast.Node, kind string, spreads []ast.Spread) {
	size := spanSize(spanOf(n)) - 1
	for _, sp := range spreads {
		head := sp.Head
		s.claim(sp.Line, sp.Col, 2, size, func() string {
			subj := s.spreadSubject(head)
			if subj.dots == "" {
				return ""
			}
			text := kind + " spread: " + subj.dots + " puts every "
			switch kind {
			case "map":
				return text + "entry of " + subj.what + " here; a later key replaces an earlier one"
			case "set":
				return text + "member of " + subj.what + " here"
			}
			return text + "element of " + subj.what + " here, in order"
		})
	}
}

// currentValue claims n when it is an `old` the checker resolved to the
// value already at a field or key of an update (`visits: old + 1`): the
// current value of that field or key.
func (s *shapeSearch) currentValue(n *ast.Ident) {
	sym := s.fa.References[analysis.Pos{Line: n.Line, Col: n.Col}]
	if sym == nil || sym.Kind != analysis.SymbolCurrentValue {
		return
	}
	s.claim(n.Line, n.Col, len(n.Name), len(n.Name), func() string {
		if sym.Type == nil {
			return ""
		}
		text := "the current value"
		if at := s.currentPositions()[sym.Node]; at != "" {
			text += " of " + at
		}
		return text + ", a `" + displayValueType(sym.Type) + "`"
	})
}

// currentPositions names each field or key of an update of the file, by
// its value, through the path its update's base reads when that base is a
// name or a field path: "`request.body`" for a field, "the key `"home"` of
// `m`" for a map key, and the field alone ("`age`") under any other base.
func (s *shapeSearch) currentPositions() map[ast.Node]string {
	if s.positions != nil {
		return s.positions
	}
	s.positions = map[ast.Node]string{}
	// paths holds the path each update's base reads, `request` or
	// `h.owner`, for a base that is a name or a field path; a nested
	// `{.., ...}` extends its parent's path by the field it fills.
	paths := map[*ast.StructLit]string{}
	field := func(lit *ast.StructLit, base string) {
		for _, f := range lit.Fields {
			at := f.Name
			if base != "" {
				at = base + "." + f.Name
			}
			if inner, ok := f.Value.(*ast.StructLit); ok && base != "" {
				if _, ok := inner.Spread.(*ast.CurrentValue); ok {
					paths[inner] = at
				}
			}
			s.positions[f.Value] = "`" + at + "`"
		}
	}
	for _, top := range s.nodes {
		ast.Inspect(top, func(n ast.Node) bool {
			switch v := n.(type) {
			case *ast.StructLit:
				if v.Spread != nil {
					base, ok := paths[v]
					if !ok {
						base = valuePath(v.Spread)
					}
					field(v, base)
				}
			case *ast.Call:
				if patch := ast.StructUpdatePatch(v); patch != nil {
					field(patch, "")
				}
			case *ast.MapLit:
				if len(v.Spreads) == 0 {
					break
				}
				of := ""
				if base := valuePath(v.Spreads[0].Head); base != "" {
					of = " of `" + base + "`"
				}
				for _, e := range v.Entries[min(v.Spreads[0].At, len(v.Entries)):] {
					s.positions[e.Value] = "the key `" + format.RenderNode(e.Key) + "`" + of
				}
			}
			return true
		})
	}
	return s.positions
}

// valuePath is n written as a path of names, `request` or `h.owner`, or
// "" when n is anything else.
func valuePath(n ast.Node) string {
	switch v := n.(type) {
	case *ast.Ident:
		return v.Name
	case *ast.FieldAccess:
		if obj := valuePath(v.Object); obj != "" && v.Field != nil {
			return obj + "." + v.Field.Name
		}
	}
	return ""
}

// spreadText is how a hover names a spread: the spread as code, `..xs`,
// and what it spreads, "`xs`, a `List<Int>`,".
type spreadText struct {
	dots, what string
}

// spreadSubject names the spread whose head is head, or is empty when the
// checker gave the head no type.
func (s *shapeSearch) spreadSubject(head ast.Node) spreadText {
	ty := s.fa.ExprTypes[head]
	if ty == nil {
		return spreadText{}
	}
	typ := "a `" + displayValueType(ty) + "`,"
	switch h := head.(type) {
	case *ast.CurrentValue:
		return spreadText{dots: "`..`", what: "the value this literal updates, " + typ}
	case *ast.Ident:
		return spreadText{dots: "`.." + h.Name + "`", what: "`" + h.Name + "`, " + typ}
	}
	return spreadText{dots: "`..`", what: "the value after it, " + typ}
}
