package analysis

import (
	"fmt"
	"strconv"

	"github.com/nomi-language/nomi/internal/ast"
)

// The functions every subtype, validated struct, validated type and
// `type` over a subtype has (spec §4 *Subtypes*, *Validated types*), written
// by the front end as an inherent `impl` block in the declaring file, so
// they check, lower, link and show in an editor as functions written there:
//
//	impl Port
//	    pub fn try_from(value: Int) -> Maybe<Port>
//	        rule: (Int) -> Bool = <the declared rule>
//	        case <Int's check of value>
//	            Some(parent) -> if <rule(parent), False when it traps> then Some(<Port from parent>) else None
//	            _ -> None
//	        end
//	    end
//
//	    fn unchecked(value: Int) -> Port
//	        <Port from value>
//	    end
//	end
//
// `try_from` is as public as the type. `unchecked` is private to the
// declaring file. Its parameter is the refinement's base
// (ast.RefinementBaseType), which the declaring file need not import.
//
// The parent's check (ast.RefinementParentCheck) is the parent's own
// `try_from` when the parent is a refinement, so a chain checks every rule
// from the base up, and `Some(value)` when it is the base; a refinement of
// several parents, `subtype PositiveInt NonNegativeInt and NonZeroInt when
// ...`, checks each in the order written, nesting a `case` per parent
// after the first, and its rule takes the first parent's value. A rule two
// parents share through their own parents runs once for each, since a
// rule is reached only through its type's `try_from`; it is pure, so that
// costs time and changes nothing else; which one is the
// checker's to say, since a parent declared in another file is no syntax
// here. A struct refinement has no parent: its `try_from` builds the value
// from the record of its fields and checks the rule on it.
//
// The rule node is the declaration's own, placed in the binding's value, so
// a diagnostic about it, its hover and its lowering are at its source
// position. Every other node is in the synthesized line band, at the slot of
// the declaration's universal Debug (synthKindAutoDebug), past the lines
// that impl uses: a distinct refinement has no Debug of its own, and a
// struct refinement's Debug takes few.

// refinementSynthOffset is how far into the declaration's synthKindAutoDebug
// slot the refinement's functions start.
const refinementSynthOffset = synthLineStride / 2

// synthesizeRefinements answers the impl block of `try_from` and
// `unchecked` for each refinement among nodes, a file's top-level
// declarations, indexed as SynthesizeUniversalDebug indexes them.
func synthesizeRefinements(nodes []ast.Node, index []int) []ast.Node {
	done := map[string]bool{}
	for _, n := range nodes {
		// Idempotent: a block this pass wrote before is in nodes already.
		if ib, ok := n.(*ast.ImplBlock); ok && ib.Interface == nil && ib.SynthOriginLine != 0 && IsSynthesizedLine(ib.Line) {
			done[TypeExprBaseName(ib.Receiver)] = true
		}
	}
	var out []ast.Node
	for i, n := range nodes {
		if name, ok := typeDeclName(n); !ok || done[name] {
			continue
		}
		var block *ast.ImplBlock
		switch d := n.(type) {
		case *ast.TypeDef:
			if d.InnerTypeExpr == nil || (!d.Subtype && d.Rule == nil && !mayWrapSubtype(d.InnerTypeExpr, d.TypeParams, nodes)) {
				continue
			}
			parents := append([]ast.TypeExpr{d.InnerTypeExpr}, d.MoreParents...)
			if conj, ok := d.InnerTypeExpr.(*ast.ConjunctionType); ok && !d.Subtype {
				// `type Strict NonNegativeInt and NonZeroInt`: each member
				// is checked as a subtype's parent is.
				parents = conj.Members
			}
			block = refinementImpl(refinementHead{name: d.Name, typeParams: d.TypeParams, where: d.WhereClauses}, d.Public, d.Rule, parents, synthSiteOf(index[i], n))
			if block != nil && !d.Subtype && len(d.TypeParams) == 0 && (d.Rule != nil || knownSubtypeBase(d.InnerTypeExpr, nodes)) {
				// The type implements `TryFrom` of its base because of its
				// rule: `try_from` is that impl's, and `unchecked` stays
				// the type's own.
				out = append(out, tryFromImpl(block, d))
			}
		case *ast.StructDef:
			if d.Rule == nil || len(d.TypeParams) > 0 {
				continue
			}
			block = refinementImpl(refinementHead{name: d.Name}, d.Public, d.Rule, nil, synthSiteOf(index[i], n))
		default:
			continue
		}
		if block != nil {
			out = append(out, block)
		}
	}
	return out
}

// builtinTypeNames are the prelude types no `subtype` declares, so a
// `type` over one wraps no subtype.
var builtinTypeNames = map[string]bool{
	"Int": true, "Float": true, "Decimal": true, "String": true, "Bool": true,
	"Byte": true, "Bytes": true, "Unit": true, "Codepoint": true, "Duration": true,
	"List": true, "Map": true, "Set": true, "Vector": true, "Maybe": true,
	"Result": true, "Range": true, "Iter": true,
}

// mayWrapSubtype reports whether the inner type te of a `type` without a
// rule may be a subtype, so the type gets `try_from` and `unchecked`
// (spec §4 *Validated types*: `type UserId PositiveInt`). It is decided
// from syntax, since the front end writes those functions before any name
// resolves: a name that is a builtin type, or that the file declares as
// anything but a subtype, is none; a tuple or function type is none; any
// other name but the type's own parameters, an imported or prelude type,
// or an intersection `A and B`
// may be one. Where the name turns out to be no subtype, the checker
// refuses a call of either function (uncheckedTypeCheck), and a hover or
// completion leaves them out.
func mayWrapSubtype(te ast.TypeExpr, params []ast.TypeParam, nodes []ast.Node) bool {
	var name string
	switch t := te.(type) {
	case *ast.SimpleType:
		name = t.Name
	case *ast.GenericType:
		// `type Ids NonEmptyList<Int>`: a generic subtype the file can
		// name, since a `type` over a std generic (`Sender<Request>`) is
		// far likelier than one over another file's generic subtype.
		return knownSubtypeBase(te, nodes)
	case *ast.QualifiedType, *ast.ConjunctionType:
		return true
	default:
		return false
	}
	if builtinTypeNames[name] {
		return false
	}
	for _, tp := range params {
		if tp.Name == name {
			// `type Wrap<T> T`: a type argument a subtype could stand for
			// is checked where it is built, as the inner type's own.
			return false
		}
	}
	for _, n := range nodes {
		switch d := n.(type) {
		case *ast.TypeDef:
			if d.Name == name {
				return d.Subtype
			}
		case *ast.StructDef:
			if d.Name == name {
				return false
			}
		case *ast.EnumDef:
			if d.Name == name {
				return false
			}
		case *ast.InterfaceDef:
			if d.Name == name {
				return false
			}
		case *ast.TypeAlias:
			if d.Name == name {
				return true
			}
		}
	}
	return true
}

// preludeSubtypeNames are the prelude's subtypes, which every file names
// without an import (std/prelude.nomi); TestPreludeSubtypeNamesAreStds
// holds the list to std.
var preludeSubtypeNames = map[string]bool{
	"NonZeroInt": true, "NonNegativeInt": true, "PositiveInt": true,
	"NonZeroFloat": true, "NonNegativeFloat": true, "PositiveFloat": true,
	"NonZeroDecimal": true, "NonNegativeDecimal": true, "PositiveDecimal": true,
	"NonEmptyString": true,
	"NonEmptyList":   true, "NonEmptyVector": true, "NonEmptyMap": true, "NonEmptySet": true,
}

// PreludeSubtypeNames answers preludeSubtypeNames, for the test that holds
// it to std.
func PreludeSubtypeNames() map[string]bool { return preludeSubtypeNames }

// knownSubtypeBase reports whether te, a `type`'s inner type, is known from
// syntax to be a subtype: a prelude subtype, a subtype the file declares,
// or an intersection with one among its members. Such a `type` has a rule
// in its chain and implements `TryFrom` of its base (tryFromImpl); a
// `type` over a name the file cannot tell, an imported one, has the
// inherent `try_from` alone (mayWrapSubtype).
func knownSubtypeBase(te ast.TypeExpr, nodes []ast.Node) bool {
	var name string
	switch t := te.(type) {
	case *ast.SimpleType:
		name = t.Name
	case *ast.GenericType:
		name = t.Name
	case *ast.ConjunctionType:
		for _, m := range t.Members {
			if knownSubtypeBase(m, nodes) {
				return true
			}
		}
		return false
	default:
		return false
	}
	for _, n := range nodes {
		if d, ok := n.(*ast.TypeDef); ok && d.Name == name {
			return d.Subtype
		}
	}
	return preludeSubtypeNames[name]
}

// tryFromImpl moves the `try_from` of block, the generated functions of
// the `type` d, into `impl TryFrom<base(d)> for d`, which the type has
// because of its rule (spec §4 *Validated types*), and leaves `unchecked`
// in block.
func tryFromImpl(block *ast.ImplBlock, d *ast.TypeDef) *ast.ImplBlock {
	var tryFrom *ast.FuncDef
	var rest []ast.Node
	for _, item := range block.Items {
		if fd, ok := item.(*ast.FuncDef); ok && fd.Name == "try_from" {
			tryFrom = fd
			continue
		}
		rest = append(rest, item)
	}
	block.Items = rest
	// The header on a line of its own, past the two uniquifyPositions
	// gives the functions, so its names' references collide with none.
	line := tryFrom.Line + 2
	tryFrom.Public = false
	tryFrom.Doc = fmt.Sprintf("`TryFrom.try_from` for %s, which its rule supplies: `Some` of the value when it satisfies %s's rules, `None` when it does not.", d.Name, d.Name)
	head := refinementHead{name: d.Name, typeParams: d.TypeParams, where: d.WhereClauses}
	return &ast.ImplBlock{
		Interface:       &ast.GenericType{Name: "TryFrom", Params: []ast.TypeExpr{head.base(line, 2)}, Line: line, Col: 1},
		Receiver:        head.self(line, 3),
		Items:           []ast.Node{tryFrom},
		Line:            line,
		Col:             1,
		SynthOriginLine: block.SynthOriginLine,
		SynthOriginCol:  block.SynthOriginCol,
	}
}

// isDistinctRefinementDecl reports whether n declares a subtype.
func isDistinctRefinementDecl(n ast.Node) bool {
	td, ok := n.(*ast.TypeDef)
	return ok && td.Subtype && td.InnerTypeExpr != nil
}

// refinementHead is what a refinement's generated functions are generic
// over: its name, and a generic refinement's type parameters and their
// bounds, which each function declares as its own, as std's functions on a
// generic type do (`impl List<T>` with `fn length<T>(...)`), so a call
// instantiates it.
type refinementHead struct {
	name       string
	typeParams []ast.TypeParam
	where      []ast.WhereConstraint
}

// self is the refinement at its own type parameters: `NonEmptyList<T>`.
func (h refinementHead) self(line, col int) ast.TypeExpr {
	if len(h.typeParams) == 0 {
		return &ast.SimpleType{Name: h.name, Line: line, Col: col}
	}
	return &ast.GenericType{Name: h.name, Params: h.args(line, col), Line: line, Col: col}
}

// args are the type parameters as type arguments.
func (h refinementHead) args(line, col int) []ast.TypeExpr {
	var out []ast.TypeExpr
	for _, tp := range h.typeParams {
		out = append(out, &ast.SimpleType{Name: tp.Name, Line: line, Col: col})
	}
	return out
}

// base is the type the refinement's values are built from, at its type
// parameters.
func (h refinementHead) base(line, col int) ast.TypeExpr {
	return &ast.RefinementBaseType{Refinement: h.name, Params: h.args(line, col), Line: line, Col: col}
}

// generic gives fd the refinement's type parameters and bounds as its own.
func (h refinementHead) generic(fd *ast.FuncDef, line, col int) {
	for _, tp := range h.typeParams {
		fd.TypeParams = append(fd.TypeParams, ast.TypeParam{Name: tp.Name, Line: line, Col: col})
	}
	for _, wc := range h.where {
		c := ast.WhereConstraint{Name: wc.Name, Line: line, Col: col}
		for _, b := range wc.Bounds {
			if cloned, ok := cloneTypeExpr(b, line, col); ok {
				c.Bounds = append(c.Bounds, cloned)
			}
		}
		fd.WhereClauses = append(fd.WhereClauses, c)
	}
}

// refinementImpl builds the block for the refinement head names with rule
// and, for a distinct refinement, the parents it refines, its first first.
func refinementImpl(head refinementHead, public bool, rule ast.Node, parents []ast.TypeExpr, site synthSite) *ast.ImplBlock {
	name := head.name
	line := site.base(synthKindAutoDebug) + refinementSynthOffset
	col := 1
	names := freshRefinementNames(rule)
	tryFrom := refinementTryFrom(head, public, rule != nil, parents, names, line, col)
	if tryFrom == nil {
		return nil
	}
	unchecked := &ast.FuncDef{
		Name:           "unchecked",
		Params:         []ast.Param{{Name: names.value, TypeAnnotation: head.base(line, col), Line: line, Col: col}},
		ReturnTypeExpr: head.self(line, col),
		Body: &ast.Block{
			Stmts: []ast.Node{exprStmt(&ast.UncheckedRefinement{Refinement: name, Value: identExpr(names.value, line, col), Line: line, Col: col}, line, col)},
			Line:  line,
			Col:   col,
		},
		Line: line,
		Col:  col,
	}
	// The binding's value is a placeholder while positions are handed out,
	// so the rule keeps its own.
	binding, _ := tryFrom.Body.Stmts[0].(*ast.Binding)
	head.generic(tryFrom, line, col)
	head.generic(unchecked, line, col)
	uniquifyPositions(tryFrom, line)
	uniquifyPositions(unchecked, line+1)
	if rule != nil && binding != nil {
		binding.Value = rule
	}
	return &ast.ImplBlock{
		Receiver:        head.self(line, col),
		Items:           []ast.Node{tryFrom, unchecked},
		Line:            line,
		Col:             col,
		SynthOriginLine: site.line,
		SynthOriginCol:  site.col,
	}
}

// refinementNames are the local names a generated `try_from` binds, chosen
// so none is a name the rule reads: the rule is checked inside the function,
// and a parameter named as a constant it reads would shadow it.
type refinementNames struct {
	value, parent, rule string
}

// freshRefinementNames picks refinementNames that rule does not mention.
func freshRefinementNames(rule ast.Node) refinementNames {
	used := map[string]bool{}
	ast.Inspect(rule, func(n ast.Node) bool {
		if id, ok := n.(*ast.Ident); ok {
			used[id.Name] = true
		}
		return true
	})
	fresh := func(base string) string {
		name := base
		for i := 2; used[name]; i++ {
			name = base + strconv.Itoa(i)
		}
		used[name] = true
		return name
	}
	return refinementNames{value: fresh("value"), parent: fresh("parent"), rule: fresh("rule")}
}

// refinementTryFrom builds `try_from` with a placeholder for the rule. A
// struct refinement (no parents) checks the value it builds from the record
// of its fields; a distinct refinement checks each parent's rules first, in
// the order they are written, and its rule takes its first parent.
func refinementTryFrom(head refinementHead, public, hasRule bool, parents []ast.TypeExpr, names refinementNames, line, col int) *ast.FuncDef {
	name := head.name
	self := func() ast.TypeExpr { return head.self(line, col) }
	maybeSelf := &ast.GenericType{Name: "Maybe", Params: []ast.TypeExpr{self()}, Line: line, Col: col}
	ruleParam := self()
	if len(parents) > 0 {
		cloned, ok := cloneRefinementParent(parents[0], line, col)
		if !ok {
			return nil
		}
		ruleParam = cloned
		for _, p := range parents[1:] {
			if _, ok := cloneRefinementParent(p, line, col); !ok {
				return nil
			}
		}
	}
	binding := &ast.Binding{
		Name:           names.rule,
		TypeAnnotation: &ast.FuncType{Params: []ast.TypeExpr{ruleParam}, Return: &ast.SimpleType{Name: "Bool", Line: line, Col: col}, Line: line, Col: col},
		Value:          identExpr(names.rule, line, col),
		Line:           line,
		Col:            col,
	}
	some := func(v ast.Node) ast.Node {
		return &ast.Call{Func: &ast.TypeIdent{Name: "Some", Line: line, Col: col}, Args: []ast.Node{v}, Line: line, Col: col}
	}
	none := func() ast.Node { return &ast.TypeIdent{Name: "None", Line: line, Col: col} }
	block := func(e ast.Node) *ast.Block {
		return &ast.Block{Stmts: []ast.Node{exprStmt(e, line, col)}, Line: line, Col: col}
	}
	checked := func(v ast.Node) ast.Node {
		if !hasRule {
			// A subtype with no rule of its own: its parents' checks
			// are all there is.
			return some(&ast.UncheckedRefinement{Refinement: name, Value: identExpr(names.parent, line, col), Line: line, Col: col})
		}
		return &ast.If{
			Cond:   &ast.RefinementRule{Rule: identExpr(names.rule, line, col), Value: v, Line: line, Col: col},
			Then:   block(some(&ast.UncheckedRefinement{Refinement: name, Value: identExpr(names.parent, line, col), Line: line, Col: col})),
			Else:   block(none()),
			Inline: true,
			Line:   line,
			Col:    col,
		}
	}
	parentCheck := func(parent ast.TypeExpr) ast.Node {
		return &ast.RefinementParentCheck{
			Parent:  mustCloneRefinementParent(parent, line, col),
			Refined: refinedParentCall(parent, names.value, line, col),
			Plain:   some(identExpr(names.value, line, col)),
			Line:    line,
			Col:     col,
		}
	}
	var stmts []ast.Node
	if len(parents) == 0 {
		// candidate = <S from value>; if rule(candidate) then Some(candidate) else None
		stmts = []ast.Node{
			binding,
			&ast.Binding{Name: names.parent, Value: &ast.UncheckedRefinement{Refinement: name, Value: identExpr(names.value, line, col), Line: line, Col: col}, Line: line, Col: col},
			exprStmt(&ast.If{
				Cond:   &ast.RefinementRule{Rule: identExpr(names.rule, line, col), Value: identExpr(names.parent, line, col), Line: line, Col: col},
				Then:   block(some(identExpr(names.parent, line, col))),
				Else:   block(none()),
				Inline: true,
				Line:   line,
				Col:    col,
			}, line, col),
		}
	} else {
		// The parents after the first, innermost last: each must answer
		// Some before the rule runs on the first's value.
		body := checked(identExpr(names.parent, line, col))
		for i := len(parents) - 1; i >= 1; i-- {
			body = &ast.Case{
				Value: parentCheck(parents[i]),
				Branches: []ast.CaseBranch{
					{Pattern: &ast.EnumPattern{Variant: &ast.SimpleType{Name: "Some", Line: line, Col: col}, Payload: &ast.WildcardPattern{Line: line, Col: col}, Line: line, Col: col}, Body: body, Line: line, Col: col},
					{Pattern: &ast.WildcardPattern{Line: line, Col: col}, Body: none(), Line: line, Col: col},
				},
				Line: line,
				Col:  col,
			}
		}
		stmts = []ast.Node{
			exprStmt(&ast.Case{
				Value: parentCheck(parents[0]),
				Branches: []ast.CaseBranch{
					{Pattern: enumBindPattern("Some", names.parent, line, col), Body: body, Line: line, Col: col},
					{Pattern: &ast.WildcardPattern{Line: line, Col: col}, Body: none(), Line: line, Col: col},
				},
				Line: line,
				Col:  col,
			}, line, col),
		}
	}
	if hasRule && len(parents) > 0 {
		stmts = append([]ast.Node{binding}, stmts...)
	}
	return &ast.FuncDef{
		Name:           "try_from",
		Doc:            fmt.Sprintf("`Some` of the value when it satisfies %s's rules, `None` when it does not.", name),
		Public:         public,
		Params:         []ast.Param{{Name: names.value, TypeAnnotation: head.base(line, col), Line: line, Col: col}},
		ReturnTypeExpr: maybeSelf,
		Body:           &ast.Block{Stmts: stmts, Line: line, Col: col},
		Line:           line,
		Col:            col,
	}
}

// refinedParentCall is `Parent.try_from(value)`, or nil for a parent that
// names no type that could be a refinement (a generic, tuple or function
// type), which the checker then reads as the base.
func refinedParentCall(parent ast.TypeExpr, value string, line, col int) ast.Node {
	var owner ast.Node
	switch p := parent.(type) {
	case *ast.SimpleType:
		owner = &ast.TypeIdent{Name: p.Name, Line: line, Col: col}
	case *ast.GenericType:
		// `NonEmptyList<T>`: its `try_from` is generic, and the value
		// solves its type arguments.
		owner = &ast.TypeIdent{Name: p.Name, Line: line, Col: col}
	case *ast.QualifiedType:
		var memberName string
		switch m := p.Member.(type) {
		case *ast.SimpleType:
			memberName = m.Name
		case *ast.GenericType:
			memberName = m.Name
		default:
			return nil
		}
		owner = fieldAccess(identExpr(p.Module, line, col), memberName, line, col)
	default:
		return nil
	}
	return &ast.Call{Func: fieldAccess(owner, "try_from", line, col), Args: []ast.Node{identExpr(value, line, col)}, Line: line, Col: col}
}

// cloneRefinementParent copies a refinement's parent type expression at the
// synthesized position.
func cloneRefinementParent(te ast.TypeExpr, line, col int) (ast.TypeExpr, bool) {
	return cloneTypeExpr(te, line, col)
}

func mustCloneRefinementParent(te ast.TypeExpr, line, col int) ast.TypeExpr {
	c, _ := cloneRefinementParent(te, line, col)
	return c
}
