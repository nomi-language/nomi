package ast

// A struct's or enum's own functions are written in its body, after its
// fields or variants, or in an inherent `impl Name` block beside it. Both
// mean one program, and the second is the form every pass after the parser
// reads: LowerTypeBodies moves the functions a body holds into the block
// that `impl Name` would be, so a checker, a builder and a tool that reads
// inherent blocks read these through the same code.

// TypeBodyItems is the functions and `once`s written in a struct's or
// enum's body, or nil for any other node.
func TypeBodyItems(decl Node) []Node {
	switch d := decl.(type) {
	case *StructDef:
		return d.Items
	case *EnumDef:
		return d.Items
	}
	return nil
}

// TypeBodyBlock is the inherent block of the functions written in decl's
// body, or nil when decl is no struct or enum or its body holds none. It is
// the block `impl Name<T, ...>` written beside the declaration would be:
// its receiver names the declaration at the declaration's name and applies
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

// LowerTypeBodies answers nodes with each struct or enum whose body holds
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
		}
		out = append(out, n, block)
	}
	if out == nil {
		return nodes
	}
	return out
}
