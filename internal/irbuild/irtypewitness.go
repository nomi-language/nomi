package irbuild

// The `Type<T>` witness.
//
// A `Type<T>` value is an `ir.RefTypeWitness` naming T's declaration symbol,
// whose name is the qualified runtime name every value of T carries
// (`domain.Token`). The machine interns one `*rt.TypeID` per name, so the
// witness written in the entry file and the one in the declaring module are
// one identity, and two same-named types in two modules are two.
//
// A type name in value position is a witness only where a `Type<T>` is
// expected: an argument to a `Type<T>` parameter (`first_of(ids, Marker)`,
// through lowerTypedOperand). Everywhere else `Marker` is the marker's one
// value. The parameter's type decides.
//
// The witnessed types are the ones whose identity is a single name: a
// scalar, or a non-generic struct, enum or distinct. A generic instance
// (`Option<Int>`) declines, because its runtime name drops the arguments.

import (
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// typeWitnessArg is the witnessed kind X of a `Type<X>` kind.
func typeWitnessArg(k kind) (kind, bool) {
	spec, args, ok := genHostOf(k)
	if !ok || spec.origin != "std/type" || spec.nomi != "Type" || len(args) != 1 {
		return kindInvalid, false
	}
	return args[0], true
}

// irWitnessableKind reports whether a `Type<X>` witness for x has a
// single-name identity the VM can key the store by.
func irWitnessableKind(x kind) bool {
	switch x.tag {
	case tagInt, tagFloat, tagString, tagBool:
		return true
	case tagNamed:
		d := x.def
		if d == nil || d.preludeOf != nil || d.genericOf != nil || d.genHostOf != nil {
			return false
		}
		if d.rtOpaque {
			return irStdLeafIdentity(d)
		}
		return irRetainedStructKind(d) || irRetainedEnumKind(d) || d.isDistinct
	}
	return false
}

// irStdLeafIdentity reports whether d is one of std's process-wide types
// with an rt Go type, an opaque one (`Duration`, `Codepoint`) or a host
// type with a declaring module (`Regex`): its symbol's name is its
// declaring module's qualified spelling in every gen (irTypeSymName), so
// a witness for it names one slot wherever it is written.
func irStdLeafIdentity(d *typeDef) bool {
	for _, od := range opaqueDefs() {
		if od == d {
			return true
		}
	}
	for i, hd := range stdHostDefs() {
		if hd == d && stdHostSpecs[i].origin != "" {
			return true
		}
	}
	return false
}

// irTypeWitnessKind reports a retained `Type<X>` kind.
func irTypeWitnessKind(k kind) bool {
	x, ok := typeWitnessArg(k)
	return ok && irWitnessableKind(x)
}

// witnessSym is the declaration symbol a witness for x names.
func (g *gen) witnessSym(x kind) *ir.Symbol {
	if x.tag == tagNamed {
		return g.irTypeSym(x.def)
	}
	return g.irCalleeSym(witnessToken{x.nomi()}, x.nomi())
}

// witnessToken interns a primitive's witness symbol once per module.
type witnessToken struct{ name string }

// typeWitnessValue lowers the type name at as the `Type<x>` witness want.
// ok is false when at is not a type name naming x, and the caller lowers
// at another way.
func (bl *irScalarBuilder) typeWitnessValue(at ast.Node, x, want kind) (ir.Temp, bool) {
	if !irWitnessableKind(x) || !bl.namesType(at, x) {
		return ir.NoTemp, false
	}
	return bl.witnessRef(at, x, want), true
}

// witnessRef builds the `Type<x>` witness want at at.
func (bl *irScalarBuilder) witnessRef(at ast.Node, x, want kind) ir.Temp {
	r := ir.NewRefTypeWitness(bl.g.irNodePos(at), bl.f.NewTemp(), bl.g.witnessSym(x))
	bl.b.Append(r)
	bl.side(r.Dst(), irScalarSide{k: want})
	return r.Dst()
}

// namesType reports whether at is a type name, not a binding, that resolves to
// x.
func (bl *irScalarBuilder) namesType(at ast.Node, x kind) bool {
	k, ok := bl.witnessTypeKind(at)
	return ok && k == x
}

// witnessTypeKind is the X of the `Type<X>` the checker records for at, a
// type name in value position, bare (`Token`) or through a whole-file
// import's qualifier (`domain.Token`). ok is false when at is not a type
// name: a binding, or a field chain over one. A type name whose record is
// no witness the builder represents answers kindInvalid.
func (bl *irScalarBuilder) witnessTypeKind(at ast.Node) (kind, bool) {
	switch t := at.(type) {
	case *ast.TypeIdent:
	case *ast.Ident:
		if bl.namesLocal(t) {
			return kindInvalid, false
		}
	case *ast.FieldAccess:
		root := t.Object
		for fa, chained := root.(*ast.FieldAccess); chained; fa, chained = root.(*ast.FieldAccess) {
			root = fa.Object
		}
		if id, isIdent := root.(*ast.Ident); !isIdent || bl.namesLocal(id) {
			return kindInvalid, false
		}
		if !bl.dottedTypeName(t) {
			return kindInvalid, false
		}
	default:
		return kindInvalid, false
	}
	k, _ := bl.g.recordedKind(at)
	x, _ := typeWitnessArg(k)
	return x, true
}
