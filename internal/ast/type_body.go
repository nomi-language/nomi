package ast

// A type's own functions and `once`s are written in its declaration's
// body: a struct's after its fields and rule, an enum's after its
// variants, a `type`'s or `subtype`'s after its rule, and a `host type`'s
// alone. Every pass after the parser reads them as an inherent block of
// the type: LowerTypeBodies moves the items a body holds into an
// ImplBlock marked TypeBody, so a checker, a builder and a tool that reads
// inherent blocks read them through one code path.

// TypeBodyItems is the functions and `once`s written in the body of a
// struct, enum, `type`, `subtype` or `host type`, or nil for any other
// node.
func TypeBodyItems(decl Node) []Node {
	switch d := decl.(type) {
	case *StructDef:
		return d.Items
	case *EnumDef:
		return d.Items
	case *TypeDef:
		return d.Items
	case *ExternType:
		return d.Items
	}
	return nil
}

// TypeBodyBlock is the inherent block of the functions written in decl's
// body, or nil when decl is no type declaration or its body holds none.
// Its receiver names the declaration at the declaration's name and applies
// each type parameter at the parameter's own position, so an item's `T` is
// the declaration's. The block spans its items through the declaration's
// `end`, and TypeBody marks it.
func TypeBodyBlock(decl Node) *ImplBlock {
	items := TypeBodyItems(decl)
	if len(items) == 0 {
		return nil
	}
	var (
		name       string
		typeParams []TypeParam
		line, col  int
		span       Span
	)
	switch d := decl.(type) {
	case *StructDef:
		name, typeParams, line, col, span = d.Name, d.TypeParams, d.Line, d.Col, d.Span
	case *EnumDef:
		name, typeParams, line, col, span = d.Name, d.TypeParams, d.Line, d.Col, d.Span
	case *TypeDef:
		name, typeParams, line, col, span = d.Name, d.TypeParams, d.Line, d.Col, d.Span
	case *ExternType:
		name, typeParams, line, col, span = d.Name, d.TypeParams, d.Line, d.Col, d.Span
	}
	var receiver TypeExpr = &SimpleType{Name: name, Line: line, Col: col}
	if len(typeParams) > 0 {
		args := make([]TypeExpr, len(typeParams))
		for i, tp := range typeParams {
			args[i] = &SimpleType{Name: tp.Name, Line: tp.Line, Col: tp.Col}
		}
		receiver = &GenericType{Name: name, Params: args, Line: line, Col: col}
	}
	startLine, startCol := items[0].LineNum(), 0
	if s, ok := items[0].(HasSpan); ok && !s.GetSpan().IsZero() {
		startLine, startCol = s.GetSpan().StartLine, s.GetSpan().StartCol
	}
	return &ImplBlock{
		SpanCarrier: SpanCarrier{Span: Span{StartLine: startLine, StartCol: startCol, EndLine: span.EndLine, EndCol: span.EndCol}},
		Receiver:    receiver,
		Items:       items,
		Line:        startLine,
		Col:         startCol,
		EndLine:     span.EndLine,
		EndCol:      span.EndCol,
		TypeBody:    true,
	}
}

// LowerTypeBodies answers nodes with each type declaration whose body holds
// functions replaced by a copy that holds none and followed by the block
// TypeBodyBlock makes of them. nodes itself is not changed, and a slice
// with no such declaration is answered as it is, so lowering twice is
// lowering once.
func LowerTypeBodies(nodes []Node) []Node {
	var out []Node
	for i, n := range nodes {
		block := TypeBodyBlock(n)
		if block == nil {
			if out != nil {
				out = append(out, n)
			}
			continue
		}
		if out == nil {
			out = append(make([]Node, 0, len(nodes)+1), nodes[:i]...)
		}
		switch d := n.(type) {
		case *StructDef:
			c := *d
			c.Items = nil
			n = &c
		case *EnumDef:
			c := *d
			c.Items = nil
			n = &c
		case *TypeDef:
			c := *d
			c.Items = nil
			n = &c
		case *ExternType:
			c := *d
			c.Items = nil
			n = &c
		}
		out = append(out, n, block)
	}
	if out == nil {
		return nodes
	}
	return out
}
