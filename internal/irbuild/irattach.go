package irbuild

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// attachedVariant lowers a literal-attach form whose prefix names an enum
// variant (`Json.Obj{"k" => v}`, `.Arr[1, 2]`, `JArr[...]`) as the variant's
// positional call over the anonymous literal. A prefix that names a distinct type, or a
// variant the builder does not retain, declines.
func (bl *irScalarBuilder) attachedVariant(at ast.Node, prefix ast.TypeExpr, anon ast.Node) (ir.Temp, kind, bool, bool) {
	line, col := nodePos(at)
	call := &ast.Call{Args: []ast.Node{anon}, Line: line, Col: col}
	// The call has no type of its own; a generic enum's instance is the
	// one the checker solved for the literal (`Bag.Items[1, 2]` is a
	// `Bag<Int>`), read through checkedCallNode.
	prevCall, prevFrom := bl.attachedCall, bl.attachedFrom
	bl.attachedCall, bl.attachedFrom = call, at
	defer func() { bl.attachedCall, bl.attachedFrom = prevCall, prevFrom }()
	var fa *ast.FieldAccess
	switch tn := prefix.(type) {
	case *ast.QualifiedType:
		if d := bl.g.literalDistinct(at); d != nil {
			// `kinds.Kvs{"a" => 1}`: a distinct named through its module
			// is its constructor over the literal, as the bare `Kvs{...}`
			// below is. The checker typed the literal as the distinct.
			return bl.compositeDistinctMake(call, call.Args, d)
		}
		member, ok := tn.Member.(*ast.SimpleType)
		if !ok {
			panic(fmt.Sprintf("irbuild: attachedVariant: a literal-attach prefix whose member is %T, which the parser does not build", tn.Member))
		}
		var owner ast.Node = &ast.TypeIdent{Name: tn.Module, Line: line, Col: col}
		if mod, rest, dotted := strings.Cut(tn.Module, "."); dotted && !ast.IsPublic(mod) {
			// `json.Json.Arr[...]`: the enum named through its module, as
			// the call `json.Json.Arr([...])` writes it. The qualifier
			// stands where it is written, where the checker recorded the
			// module it names (identRef).
			owner = &ast.Ident{Name: mod, Line: tn.ModuleLine, Col: tn.ModuleCol}
			for _, seg := range strings.Split(rest, ".") {
				owner = &ast.FieldAccess{Object: owner, Field: &ast.Ident{Name: seg, Line: line, Col: col}, Line: line, Col: col}
			}
		}
		fa = &ast.FieldAccess{
			Object: owner,
			Field:  &ast.Ident{Name: member.Name, Line: line, Col: col},
			Line:   line, Col: col,
		}
		bl.g.noteVariantOwner(fa, at)
	case *ast.DotVariantType:
		if tn.ResolvedEnum == "" {
			panic("irbuild: attachedVariant: a `.X[...]` or `.X{...}` the checker resolved against no enum, which it reports as an error")
		}
		fa = &ast.FieldAccess{
			Object: &ast.TypeIdent{Name: bl.g.dotEnumName(tn.ResolvedEnum), Line: line, Col: col},
			Field:  &ast.Ident{Name: tn.Name, Line: line, Col: col},
			Line:   line, Col: col,
		}
		bl.g.noteVariantOwner(fa, at)
	case *ast.SimpleType:
		// A bare std variant, bound by a selective or aliased import. The
		// analyzer records its reference at the prefix's own position.
		ti := &ast.TypeIdent{Name: tn.Name, Line: tn.Line, Col: tn.Col}
		call.Func = ti
		if d := bl.g.typeDeclDef(bl.g.checkedRef(tn.Line, tn.Col)); d != nil {
			// `Kvs{"a" => 1}`: the distinct's constructor over the literal.
			if d = bl.g.distinctInstanceAt(d, at); d != nil && irCompositeDistinct(d) {
				return bl.compositeDistinctMake(call, call.Args, d)
			}
		}
		return bl.importedVariantCall(call, ti)
	default:
		panic("irbuild: attachedVariant: a literal-attach prefix that is no qualified, dot-variant or simple type name, which the parser does not build")
	}
	call.Func = fa
	return bl.variantCall(call, fa)
}
