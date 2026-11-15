package analysis

import (
	"math/big"

	"github.com/nomi-language/nomi/internal/ast"
)

// Typing by range (ranges.go). As each expression is checked, the checker
// records the range of an arithmetic operation, a negation, a call of a std
// function whose result's range follows from its arguments', and a read of
// a binding with a range of its own, and types the expression as the
// narrowest std numeric subtype the range proves when the range is typed
// (it rests on something other than literals) and that subtype is below
// the type the expression has without it: `count + 1` with count a
// NonNegativeInt is a PositiveInt, and `size - 1` after `size > 1` is one
// too. The operands of an operator are their base's values (refinement.go),
// so the type is the range's alone.

// rangeTyped records n's range, checked as ty, where the checker computes
// one, and answers n's type (typeForRange).
func (c *checker) rangeTyped(n ast.Node, ty Type) Type {
	if ty == nil {
		return nil
	}
	fam := familyOfBase(RefinementBase(ty))
	if fam == nil {
		return ty
	}
	var r numRange
	switch v := n.(type) {
	case *ast.Ident:
		if c.fa == nil {
			return ty
		}
		if sym := c.fa.References[Pos{Line: v.Line, Col: v.Col}]; sym != nil {
			if fr, ok := c.symRanges[sym]; ok && fr.fam == fam {
				c.setRange(n, fam, fr.r)
			}
		}
		return ty
	case *ast.Unary:
		if v.Op != "-" || fam == durationFamily {
			return ty
		}
		r = neg(c.exprRange(v.Right, fam))
	case *ast.Binary:
		var ok bool
		if r, ok = c.binaryRange(v, fam, ty); !ok {
			return ty
		}
	case *ast.Call:
		var ok bool
		if r, ok = c.callRange(v, nil, fam, ty); !ok {
			return ty
		}
	default:
		return ty
	}
	c.setRange(n, fam, r)
	return c.typeForRange(fam, r, ty)
}

// typeForRange is the type of a value checked as ty whose range is r: the
// narrowest std numeric subtype r proves, when r is typed and that subtype
// is below ty; ty otherwise, and always when ty is a subtype with a rule
// the checker does not read (a user's `Small`).
func (c *checker) typeForRange(fam *numericFamily, r numRange, ty Type) Type {
	if !r.typed {
		return ty
	}
	cand := c.rangeSubtype(fam, r, ty)
	if cand == nil {
		return ty
	}
	if refinementOf(ty) != nil {
		if _, exact := fam.facts(ty); !exact || TypesIdentical(cand, ty) || !refinesInto(cand, ty) {
			return ty
		}
	}
	return cand
}

// binaryRange is the range of n, an operation of fam: `+`, `-` and `*` on
// Int and Decimal, exact; `+` and `-` of Durations and a Duration by an
// Int, exact on nanoseconds; `+` of Floats (floatSum); and a pipe into a
// call (callRange). ok is false for anything else, which is its type's.
func (c *checker) binaryRange(n *ast.Binary, fam *numericFamily, ty Type) (numRange, bool) {
	switch n.Op {
	case "|>":
		call, ok := ungroupExpr(n.Right).(*ast.Call)
		if !ok {
			return numRange{}, false
		}
		return c.callRange(call, n.Left, fam, ty)
	case "+", "-", "*":
	default:
		return numRange{}, false
	}
	lfam := familyOfBase(RefinementBase(c.fa.ExprTypes[n.Left]))
	rfam := familyOfBase(RefinementBase(c.fa.ExprTypes[n.Right]))
	switch fam {
	case floatFamily:
		if n.Op != "+" || lfam != fam || rfam != fam {
			return numRange{}, false
		}
		return floatSum(c.exprRange(n.Left, fam), c.exprRange(n.Right, fam)), true
	case durationFamily:
		ok := lfam == fam && rfam == fam && n.Op != "*"
		ok = ok || (n.Op == "*" && ((lfam == fam && rfam == intFamily) || (lfam == intFamily && rfam == fam)))
		if !ok {
			return numRange{}, false
		}
	default:
		if lfam != fam || rfam != fam {
			return numRange{}, false
		}
	}
	l, r := c.exprRange(n.Left, lfam), c.exprRange(n.Right, rfam)
	switch n.Op {
	case "+":
		return add(fam, l, r), true
	case "-":
		return sub(fam, l, r), true
	}
	return mul(fam, l, r), true
}

// callRange is the range of a call of a std function whose result follows
// from its arguments (spec §4 *Value ranges*), with piped the value piped
// into it when the call is a pipe's stage, met with what the result's
// type ty states:
//
//   - `Int.abs`, `Decimal.abs` and `Duration.abs`: the absolute values of
//     the argument's range;
//   - `Int.pow(b, e)` and `Decimal.pow(b, e)`: 1 when e is 0; positive
//     when b is, non-negative when b is, off zero when b is;
//   - `Int.to_decimal`: the argument's range;
//   - `Duration.nanoseconds`, `microseconds`, `milliseconds`, `seconds`,
//     `minutes` and `hours`: the argument's range times the unit's
//     nanoseconds;
//   - `String.length`, `List.length`, `Vector.length`, `Map.size` and
//     `Set.size` of a non-empty subtype: positive.
//
// ok is false for any other call.
func (c *checker) callRange(call *ast.Call, piped ast.Node, fam *numericFamily, ty Type) (numRange, bool) {
	fa, ok := ungroupExpr(call.Func).(*ast.FieldAccess)
	if !ok || fa.Field == nil {
		return numRange{}, false
	}
	owner, ok := fa.Object.(*ast.TypeIdent)
	if !ok || owner == nil {
		return numRange{}, false
	}
	var args []ast.Node
	if piped != nil {
		args = append(args, piped)
	}
	for _, a := range call.Args {
		args = append(args, valueOfArg(a))
	}
	arg := func(i int, f *numericFamily) (numRange, bool) {
		if i >= len(args) || args[i] == nil {
			return numRange{}, false
		}
		if familyOfBase(RefinementBase(c.fa.ExprTypes[args[i]])) != f {
			if _, lit := literalRange(args[i], f); !lit {
				return numRange{}, false
			}
		}
		return c.exprRange(args[i], f), true
	}
	var r numRange
	switch name := fa.Field.Name; {
	case name == "abs" && len(args) == 1 && ((owner.Name == "Int" && fam == intFamily) || (owner.Name == "Decimal" && fam == decimalFamily) || (owner.Name == "Duration" && fam == durationFamily)):
		a, ok := arg(0, fam)
		if !ok {
			return numRange{}, false
		}
		r = abs(fam, a)
	case name == "pow" && len(args) == 2 && ((owner.Name == "Int" && fam == intFamily) || (owner.Name == "Decimal" && fam == decimalFamily)):
		b, ok := arg(0, fam)
		if !ok {
			return numRange{}, false
		}
		e, _ := arg(1, intFamily)
		r = powRange(fam, b, e)
	case name == "to_decimal" && len(args) == 1 && owner.Name == "Int" && fam == decimalFamily:
		a, ok := arg(0, intFamily)
		if !ok {
			return numRange{}, false
		}
		r = a
	case owner.Name == "Duration" && fam == durationFamily && len(args) == 1 && durationUnits[name] != nil:
		a, ok := arg(0, intFamily)
		if !ok {
			return numRange{}, false
		}
		r = mul(fam, a, pointRange(new(big.Rat).SetInt64(durationUnits[name].Int64())))
	case fam == intFamily && len(args) == 1 && nonEmptyCounts[owner.Name] == name:
		if !c.holdsSomething(c.fa.ExprTypes[args[0]]) {
			return numRange{}, false
		}
		r = numRange{known: true, lo: closedBound(big.NewRat(1, 1)), hi: infBound(), nonZero: true}
	default:
		return numRange{}, false
	}
	r.typed = true
	declared, _ := typeRange(ty, fam)
	return meet(fam, r, declared), true
}

// durationUnits are the nanoseconds of each unit a Duration constructor
// counts.
var durationUnits = map[string]*big.Int{
	"nanoseconds":  big.NewInt(1),
	"microseconds": big.NewInt(1_000),
	"milliseconds": big.NewInt(1_000_000),
	"seconds":      big.NewInt(1_000_000_000),
	"minutes":      big.NewInt(60_000_000_000),
	"hours":        big.NewInt(3_600_000_000_000),
}

// nonEmptyCounts are the std functions that count a collection's or a
// String's elements, by owner.
var nonEmptyCounts = map[string]string{
	"String": "length",
	"List":   "length",
	"Vector": "length",
	"Map":    "size",
	"Set":    "size",
}

// holdsSomething reports whether t is a std non-empty subtype of a String,
// List, Vector, Map or Set, or below one.
func (c *checker) holdsSomething(t Type) bool {
	for _, s := range refinementChain(t) {
		dt := refinementOf(s)
		if dt == nil || dt.Intersection {
			continue
		}
		switch {
		case dt.Origin == "std/strings" && dt.Name == "NonEmptyString",
			dt.Origin == "std/lists" && dt.Name == "NonEmptyList",
			dt.Origin == "std/vectors" && dt.Name == "NonEmptyVector",
			dt.Origin == "std/maps" && dt.Name == "NonEmptyMap",
			dt.Origin == "std/sets" && dt.Name == "NonEmptySet":
			return true
		}
	}
	return false
}

// powRange is the range of b to the power e, e >= 0, exact: 1 when e is 0;
// at least 1 for an Int base that is positive, and positive for a Decimal
// one; non-negative for a non-negative base; off zero for a base off zero.
func powRange(fam *numericFamily, b, e numRange) numRange {
	if v, ok := e.isPoint(); ok && v.Sign() == 0 {
		return pointRange(big.NewRat(1, 1))
	}
	switch {
	case b.positive():
		return numRange{known: true, lo: rbound{v: new(big.Rat), open: true}, hi: infBound(), nonZero: true}.normalize(fam)
	case b.nonNegative():
		return numRange{known: true, lo: closedBound(new(big.Rat)), hi: infBound()}
	case b.nonZero:
		return numRange{known: true, lo: infBound(), hi: infBound(), nonZero: true}
	}
	return numRange{}
}
