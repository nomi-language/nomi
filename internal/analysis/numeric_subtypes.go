package analysis

import (
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/rt"
)

// The std numeric subtypes (spec §4 *Arithmetic on numeric subtypes*).
// Each of Int, Float, Decimal and std::duration's Duration has three
// subtypes, NonZero, NonNegative and Positive (the intersection of the
// other two, with a rule that says the same), and the checker knows their
// rules: it decides when it checks a program whether a literal satisfies
// them, and types an operator on them as the narrowest of them the
// operation keeps. A user-declared subtype gets neither: its rule runs only
// when the program is built, and a value of one is its ancestors' for
// arithmetic, so `small + small` with `subtype Small NonNegativeInt when
// ...` is a NonNegativeInt.

// numericFamily is one base and its three std subtypes.
type numericFamily struct {
	origin, base                   string
	nonZero, nonNegative, positive string
}

var (
	intFamily      = &numericFamily{"std/int", "Int", "NonZeroInt", "NonNegativeInt", "PositiveInt"}
	floatFamily    = &numericFamily{"std/float", "Float", "NonZeroFloat", "NonNegativeFloat", "PositiveFloat"}
	decimalFamily  = &numericFamily{"std/decimal", "Decimal", "NonZeroDecimal", "NonNegativeDecimal", "PositiveDecimal"}
	durationFamily = &numericFamily{"std/duration", "Duration", "NonZeroDuration", "NonNegativeDuration", "PositiveDuration"}
)

// numericFacts are the std rules a value is known to satisfy. Positive is
// both.
type numericFacts struct {
	nonZero, nonNegative bool
}

func (f numericFacts) any() bool { return f.nonZero || f.nonNegative }

// familyOfBase answers the family whose base t is, or nil.
func familyOfBase(t Type) *numericFamily {
	switch t := resolveTypeVar(t).(type) {
	case *PrimitiveType:
		switch t {
		case TypeInt:
			return intFamily
		case TypeFloat:
			return floatFamily
		case TypeDecimal:
			return decimalFamily
		}
	case *DistinctType:
		if !t.Subtype && t.Origin == durationFamily.origin && t.Name == durationFamily.base {
			return durationFamily
		}
	}
	return nil
}

// facts answers which of fam's rules sit on t's chain of subtypes, and
// whether those are all the rules t has: exact is false for a subtype
// with a rule of its own outside the family (`subtype Small
// NonNegativeInt when ...`), whose literals the checker cannot decide.
func (fam *numericFamily) facts(t Type) (f numericFacts, exact bool) {
	exact = true
	for _, s := range refinementChain(t) {
		dt := refinementOf(s)
		if dt == nil {
			exact = false
			continue
		}
		if dt.Intersection {
			continue
		}
		if dt.Origin != fam.origin {
			exact = false
			continue
		}
		switch dt.Name {
		case fam.nonZero:
			f.nonZero = true
		case fam.nonNegative:
			f.nonNegative = true
		case fam.positive:
			f.nonZero, f.nonNegative = true, true
		default:
			exact = false
		}
	}
	return f, exact
}

// numericTypeFacts answers t's family and the rules t is known to
// satisfy; nil for a type of no family.
func numericTypeFacts(t Type) (*numericFamily, numericFacts) {
	fam := familyOfBase(RefinementBase(t))
	if fam == nil {
		return nil, numericFacts{}
	}
	f, _ := fam.facts(t)
	return fam, f
}

// literalNumericFacts answers which of fam's rules the literal n
// satisfies, and false when n is no literal of fam's base: an Int literal
// for Int, a Float literal for Float, a Decimal literal for Decimal, each
// possibly negated. A Duration literal is a typed string the checker does
// not evaluate, so it decides none.
func literalNumericFacts(n ast.Node, fam *numericFamily) (numericFacts, bool) {
	sign, nan, ok := literalSign(n, fam)
	if !ok || nan {
		// A NaN satisfies no rule.
		return numericFacts{}, ok
	}
	// -0.0 is >= 0.0 and equal to 0.0, as 0 is.
	return numericFacts{nonZero: sign != 0, nonNegative: sign >= 0}, true
}

// literalSign is the sign of n, a literal of fam's base as
// literalNumericFacts takes, with whether it is a NaN; ok is false when n
// is no such literal.
func literalSign(n ast.Node, fam *numericFamily) (sign int, nan, ok bool) {
	n = ungroupExpr(n)
	neg := false
	if u, isNeg := n.(*ast.Unary); isNeg && u.Op == "-" {
		neg = true
		n = ungroupExpr(u.Right)
	}
	switch v := n.(type) {
	case *ast.IntLit:
		if fam != intFamily {
			return 0, false, false
		}
		switch {
		case v.Big != nil:
			sign = v.Big.Sign()
		case v.Value > 0:
			sign = 1
		case v.Value < 0:
			sign = -1
		}
	case *ast.FloatLit:
		if fam != floatFamily {
			return 0, false, false
		}
		switch {
		case v.Value > 0:
			sign = 1
		case v.Value < 0:
			sign = -1
		case v.Value != 0:
			return 0, true, true
		}
	case *ast.DecimalLit:
		if fam != decimalFamily {
			return 0, false, false
		}
		d, err := rt.ParseDecimalLexeme(v.Lexeme)
		if err != nil {
			return 0, false, false
		}
		sign = d.Sign()
	default:
		return 0, false, false
	}
	if neg {
		sign = -sign
	}
	return sign, false, true
}

// numericLiteral reports whether n is an Int, Float or Decimal literal,
// possibly negated: a literal the checker decides the std numeric rules
// on (literalNumericFacts).
func numericLiteral(n ast.Node) bool {
	n = ungroupExpr(n)
	if u, ok := n.(*ast.Unary); ok && u.Op == "-" {
		n = ungroupExpr(u.Right)
	}
	switch n.(type) {
	case *ast.IntLit, *ast.FloatLit, *ast.DecimalLit:
		return true
	}
	return false
}

// literalFitsNumericSubtype reports whether the literal n satisfies every
// rule of t, decided when checking: t is one of the std numeric subtypes,
// or an intersection of them, and n a literal of its base whose value
// satisfies each rule.
func literalFitsNumericSubtype(n ast.Node, t Type) bool {
	if refinementOf(t) == nil {
		return false
	}
	fam := familyOfBase(RefinementBase(t))
	if fam == nil {
		return false
	}
	need, exact := fam.facts(t)
	if !exact || !need.any() {
		return false
	}
	have, ok := literalNumericFacts(n, fam)
	if !ok {
		return false
	}
	return (!need.nonZero || have.nonZero) && (!need.nonNegative || have.nonNegative)
}

// numericFamilyType answers the subtype of fam whose rules are f, fam's
// base when f holds none, looked up among the types near (the operands,
// whose chains name the family's subtypes they reach), then the program's
// file of fam and the file's own names. Nil when none of them has it.
func (c *checker) numericFamilyType(fam *numericFamily, f numericFacts, base Type, near ...Type) Type {
	name := ""
	switch {
	case f.nonZero && f.nonNegative:
		name = fam.positive
	case f.nonNegative:
		name = fam.nonNegative
	case f.nonZero:
		name = fam.nonZero
	default:
		return base
	}
	is := func(t Type) bool {
		dt := refinementOf(t)
		return dt != nil && !dt.Intersection && dt.Origin == fam.origin && dt.Name == name
	}
	for _, t := range near {
		for _, s := range refinementChain(t) {
			if is(s) {
				return s
			}
		}
	}
	if fa := c.fa.Program().File(fam.origin); fa != nil && fa.ModuleScope != nil {
		if sym := fa.ModuleScope.LookupLocal(name); sym != nil && is(sym.Type) {
			return sym.Type
		}
	}
	if c.reg != nil {
		if t := c.reg.Lookup(name); is(t) {
			return t
		}
	}
	return nil
}

// operandFacts answers the rules an operand of fam is known to satisfy:
// those of its type's chain, or for a literal its value's, with whether
// the operand is a literal.
func operandFacts(n ast.Node, t Type, fam *numericFamily) (numericFacts, bool) {
	if f, ok := literalNumericFacts(n, fam); ok {
		return f, true
	}
	if fam2, f := numericTypeFacts(t); fam2 == fam {
		return f, false
	}
	return numericFacts{}, false
}

// arithmeticSubtype is the type of `left op right` whose operands have the
// types lt and rt (as written, subtypes kept) and whose result the
// operator gives as result, when the operands are of a std numeric family
// and the operation keeps one of its subtypes (numericOpFacts): `count +
// 1` with count a NonNegativeInt is a PositiveInt. A literal operand
// counts by its value only beside an operand whose type is a subtype of
// the family, so `1 + 2` stays an Int. result otherwise.
func (c *checker) arithmeticSubtype(n *ast.Binary, lt, rtTy, result Type) Type {
	fam := familyOfBase(result)
	if fam == nil || refinementOf(result) != nil {
		return result
	}
	if fam2 := familyOfBase(RefinementBase(lt)); fam2 != fam {
		return result
	}
	rfam := fam
	if fam == durationFamily && n.Op == "*" {
		// Duration * Int: the factor is an Int.
		rfam = intFamily
	}
	if fam2 := familyOfBase(RefinementBase(rtTy)); fam2 != rfam {
		return result
	}
	lf, llit := operandFacts(n.Left, lt, fam)
	rf, rlit := operandFacts(n.Right, rtTy, rfam)
	typed := (!llit && lf.any()) || (!rlit && rf.any())
	if !typed {
		return result
	}
	f, ok := numericOpFacts(fam, n.Op, lf, rf)
	if !ok || !f.any() {
		return result
	}
	if t := c.numericFamilyType(fam, f, result, lt, rtTy); t != nil {
		return t
	}
	return result
}

// numericOpFacts answers the rules `a op b` keeps for fam, where a and b
// satisfy af and bf (spec §4 *Arithmetic on numeric subtypes*):
//
//   - `+` on Int, Decimal and Duration, exact (a Duration past its range
//     faults), and on Float, whose sum of two non-negative values is
//     non-negative or +inf and never NaN, and rounds no sum of a positive
//     and a non-negative value below the positive one: non-negative when
//     both are, positive when both are and either is positive.
//   - `*` on Int and Decimal, exact, and on a Duration by an Int, exact
//     before the range check: non-negative when both are, non-zero when
//     both are. Not on Float, where a product of two positive values can
//     round to 0.0 and 0.0 * inf is NaN.
//
// Every other operator keeps nothing.
func numericOpFacts(fam *numericFamily, op string, af, bf numericFacts) (numericFacts, bool) {
	switch op {
	case "+":
		nn := af.nonNegative && bf.nonNegative
		return numericFacts{nonNegative: nn, nonZero: nn && (af.nonZero || bf.nonZero)}, true
	case "*":
		if fam == floatFamily {
			return numericFacts{}, false
		}
		return numericFacts{nonNegative: af.nonNegative && bf.nonNegative, nonZero: af.nonZero && bf.nonZero}, true
	}
	return numericFacts{}, false
}

// negatedSubtype is the type of `-x` with x of type t: a NonZero subtype
// of Int, Float or Decimal stays one, since negation is exact and keeps a
// value off zero. Nil otherwise.
func (c *checker) negatedSubtype(t Type) Type {
	fam, f := numericTypeFacts(t)
	if fam == nil || fam == durationFamily || !f.nonZero {
		return nil
	}
	return c.numericFamilyType(fam, numericFacts{nonZero: true}, nil, t)
}

// narrowLiteralJoin is the type values at nodes, of types tys, join to
// where joined is what they joined to with no regard for their literals:
// when the values that are no literals (literalLeaves) join to a subtype
// below joined, the literals are the nearest of it and its ancestors that
// is a std numeric subtype whose rules every literal satisfies, and so is
// the join: `if c then n else 0` with n a NonNegativeInt is a
// NonNegativeInt, whichever branch the literal is, and with s a user's
// `subtype Small NonNegativeInt when ...`, `if c then s else 1` is a
// NonNegativeInt. joined otherwise.
func (c *checker) narrowLiteralJoin(joined Type, nodes []ast.Node, tys []Type) Type {
	if joined == nil || len(nodes) != len(tys) || familyOfBase(RefinementBase(joined)) == nil {
		return joined
	}
	var typed Type
	var literals [][]ast.Node
	for i, node := range nodes {
		if tys[i] == nil || isInfallibleLike(tys[i]) {
			continue
		}
		if leaves, inner, ok := literalLeaves(node); ok {
			literals = append(literals, append(leaves, inner...))
			continue
		}
		switch {
		case typed == nil:
			typed = tys[i]
		case TypesIdentical(typed, tys[i]):
		default:
			typed = c.refinementJoin(typed, tys[i])
			if typed == nil {
				return joined
			}
		}
	}
	if typed == nil || len(literals) == 0 || TypesIdentical(typed, joined) || refinementOf(typed) == nil {
		return joined
	}
	if !refinesInto(typed, joined) {
		return joined
	}
	// The nearest of typed and its ancestors below joined whose rules
	// every literal satisfies: a user's `Small` over NonNegativeInt beside
	// `1` meets it at NonNegativeInt, since the checker decides only the
	// std rules.
	fits := func(t Type) bool {
		for _, group := range literals {
			for _, leaf := range group {
				if refinementLiteral(leaf) && !literalFitsNumericSubtype(leaf, t) {
					return false
				}
			}
		}
		return true
	}
	found := false
	for _, t := range append([]Type{typed}, RefinementAncestors(typed)...) {
		if TypesIdentical(t, joined) || refinementOf(t) == nil {
			break
		}
		if !refinesInto(t, joined) {
			continue
		}
		if fits(t) {
			typed, found = t, true
			break
		}
	}
	if !found {
		return joined
	}
	for _, group := range literals {
		for _, node := range group {
			c.fa.recordExprType(node, typed)
			if refinementLiteral(node) {
				c.recordRefinedLiteral(node, typed)
			}
		}
	}
	return typed
}

// literalLeaves answers the literals n's value is made of when every value
// it can have is a literal (refinementLiteral): n itself, a block's tail
// after any statements,
// or each branch of an `if` with an `else` or of a `case`, with the
// blocks and conditionals passed through (inner). ok is false for any
// other value.
func literalLeaves(n ast.Node) (leaves, inner []ast.Node, ok bool) {
	var walk func(n ast.Node, depth int) bool
	walk = func(n ast.Node, depth int) bool {
		if n == nil || depth > 16 {
			return false
		}
		if refinementLiteral(n) {
			leaves = append(leaves, ungroupExpr(n))
			if g := ungroupExpr(n); g != n {
				inner = append(inner, n)
			}
			return true
		}
		switch v := n.(type) {
		case *ast.Block:
			t := tailExpr(v)
			if t == nil {
				return false
			}
			inner = append(inner, v)
			return walk(t, depth+1)
		case *ast.If:
			if v.Else == nil {
				return false
			}
			inner = append(inner, v)
			return walk(v.Then, depth+1) && walk(v.Else, depth+1)
		case *ast.Case:
			if len(v.Branches) == 0 {
				return false
			}
			inner = append(inner, v)
			for _, b := range v.Branches {
				if !walk(b.Body, depth+1) {
					return false
				}
			}
			return true
		}
		return false
	}
	if !walk(n, 0) {
		return nil, nil, false
	}
	return leaves, inner, true
}
