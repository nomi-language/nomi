package analysis

import (
	"math/big"

	"github.com/nomi-language/nomi/internal/ast"
)

// Narrowing (spec §4 *Narrowing*). A condition the checker recognizes
// proves a fact of a parameter or local binding, and the binding holds it
// in the code the condition guards: the branch it is true in, the branch it
// is false in, the right operand of an `and` or `or`, a `case` arm's guard
// and body, and the rest of a block after an `if` whose branch leaves or
// after an `assert`. In
//
//	if d == 0 then
//	    return None
//	end
//	Some(Int.divide(n, d))
//
// `d` is a NonZeroInt on the last line. A comparison of a numeric binding
// with a constant (comparisonFactOf) narrows its range (ranges.go), and
// the binding has the narrowest std numeric subtype the range proves;
// `Iter.empty?` of a List, Vector, Map, Set or String, or an `==` or
// `!=` with a literal that says whether it is empty (holdsProved), proves
// it holds something; `not`, `and` and `or` combine them (condFacts). A
// pattern is the check it makes of the value it is matched against, when
// that is a binding, and proves what that check does (patternFacts): in
//
//	case words
//	    []      -> ""
//	    [_, ..] -> NonEmptyList.max_by(words, String.length)
//	end
//
// `words` is a NonEmptyList in the second arm, by its own pattern and by
// the first arm's not having matched. A pattern that tests a subtype's
// rules, `Even(_)` over an Int, proves the binding is that subtype
// (subtypeFacts). Every place a pattern can fail asks the same of it: a
// `case` arm and an arm of a binding's `else` (armFacts), `if Pattern =
// value` (ifProves), an `is` test wherever a condition stands (condFacts),
// and for the rest of the block a binding with `else` and `assert Pattern
// = value` (factsAfter). A binding of a user's subtype keeps
// its type, since no std subtype is below it, though its range narrows.
// Bindings are immutable, so a narrowed binding holds its value everywhere
// in the region, a lambda's body included. A subtype is its base at run
// time, so a narrowed read is recorded with the subtype
// (FileAnalysis.ExprTypes) and lowers as any read does.

// subtypeFact is what a condition or a pattern proves of one binding: a
// range its value lies in (fam set), that it holds something, or that it is
// a value of a subtype of its base (is), an intersection when it is
// several.
type subtypeFact struct {
	sym      *Symbol
	fam      *numericFamily
	rng      numRange
	nonEmpty bool
	is       Type
}

// condFacts answers what cond proves of bindings where it evaluates to
// truth, at most one fact per binding:
//
//   - `not c` proves what c proves where it has the other value;
//   - `a and b` true proves what each proves true, and `a or b` false what
//     each proves false, b read where a is (factsWhere). The other two
//     prove nothing;
//   - `x op k` or `k op x`, a comparison of a binding with a literal that
//     says whether it is empty or with a constant of its type
//     (comparedFact);
//   - `Iter.empty?(x)` false proves x holds something, when x is a List,
//     Vector, Map, Set or String (holdsFact), and `f(x)` true, with f the
//     rule of a subtype, proves x is that subtype (callFacts,
//     ruleCallFacts);
//   - `x is P` proves what the pattern P does of x, where it matched and
//     where it did not (patternFacts).
func (c *checker) condFacts(cond ast.Node, truth bool) []subtypeFact {
	switch n := ungroupExpr(cond).(type) {
	case *ast.Unary:
		if n.Op == "not" {
			return c.condFacts(n.Right, !truth)
		}
	case *ast.Binary:
		switch n.Op {
		case "and", "or":
			if (n.Op == "and") != truth {
				return nil
			}
			return c.factsWhere(c.condFacts(n.Left, truth), func() []subtypeFact {
				return c.condFacts(n.Right, truth)
			})
		case "==", "!=", "<", "<=", ">", ">=":
			if facts := c.comparedFact(c.narrowableBinding(n.Left), n.Right, n.Op, truth); facts != nil {
				return facts
			}
			return c.comparedFact(c.narrowableBinding(n.Right), n.Left, mirroredComparison(n.Op), truth)
		case "|>":
			// `xs |> Iter.empty?()` and `s |> email?()`: the call of
			// the piped value.
			if call, ok := ungroupExpr(n.Right).(*ast.Call); ok && len(call.Args) == 0 {
				return c.callFacts(call.Func, n.Left, truth)
			}
		}
	case *ast.Call:
		if len(n.Args) == 1 {
			return c.callFacts(n.Func, n.Args[0], truth)
		}
	case *ast.Is:
		// `x is P` is the check P makes of x.
		return c.patternFacts(c.narrowableBinding(n.Value), n.Pattern, truth)
	}
	return nil
}

// factsWhere joins before, the facts earlier checks prove, with what a check
// made where they hold proves. proves answers the check's facts, and runs
// with the bindings before narrows narrowed, so the two prove what an `if` on
// the check inside an `if` on the earlier ones does. The operands of an
// `and` or `or` (condFacts), the arms of a `case` (armFacts) and the tests
// of an `else if` chain (factsAfter) are such checks.
func (c *checker) factsWhere(before []subtypeFact, proves func() []subtypeFact) []subtypeFact {
	restore := c.narrowSubtypes(before)
	defer restore()
	facts := proves()
	for i, f := range facts {
		// The subtype the check proves is met with the type before gives,
		// which a range before proves is no part of once the two are one
		// fact.
		if m := subtypeProved(c.bindingType(f.sym), f); m != nil {
			facts[i].is = m
		}
	}
	return mergeSubtypeFacts(before, facts)
}

// callFacts is what `f(arg)`, with f the callee funcNode, proves of the
// binding arg reads where it is truth: `Iter.empty?` false proves it
// holds something (holdsFact), and a subtype's rule true proves it is that
// subtype (ruleCallFacts).
func (c *checker) callFacts(funcNode, arg ast.Node, truth bool) []subtypeFact {
	if c.isIterIsEmpty(funcNode) {
		if truth {
			return nil
		}
		return c.holdsFact(c.narrowableBinding(arg))
	}
	if !truth {
		return nil
	}
	return c.ruleCallFacts(funcNode, arg)
}

// patternFacts answers what pattern, matched against the binding subject,
// proves of it where it matched (truth) or did not: what the check that
// asks the same of the binding proves, through the functions that read
// that check (comparedFact, holdsFact).
//
//   - a number or string literal `k` is `subject == k`;
//   - a bracket pattern with no element and no `..`, which only an empty
//     value matches, is `subject == []`;
//   - a pattern only a value that holds something matches (a bracket
//     pattern with an element, a map pattern with a key, a string prefix
//     with text) proves where it matched what `subject != []` does. Where
//     it did not match it proves nothing: the value may hold something
//     the pattern does not take;
//   - `A or B` is the `or` of its alternatives, so where it did not match
//     neither did;
//   - `S(p)` that tests the subtype S's rules (SubtypePatterns) proves the
//     subject is an S where it matched, and where it did not, what a range
//     can say (subtypeFacts); `S[a, ..]`, `S{k => v}` and `S{x:, y:}`
//     prove it where they matched (namedShapeFacts);
//   - `P as name` is P.
//
// Any other pattern proves nothing. A fact is of a binding whose type is
// the collection or number itself, so a pattern over a variant or a
// distinct type, which names it (`.Items[x, ..]`, `Path[a, ..]`), proves
// nothing either.
func (c *checker) patternFacts(subject *Symbol, pattern ast.Node, truth bool) []subtypeFact {
	if subject == nil {
		return nil
	}
	// Whether the subject holds something here.
	holds := false
	switch p := ast.WithoutAs(pattern).(type) {
	case *ast.OrPattern:
		if truth {
			return nil
		}
		var facts []subtypeFact
		for _, alt := range p.Alternatives {
			facts = mergeSubtypeFacts(facts, c.patternFacts(subject, alt, false))
		}
		return facts
	case *ast.IntLit, *ast.FloatLit, *ast.DecimalLit, *ast.PercentLit, *ast.StringLit:
		return c.comparedFact(subject, p, "==", truth)
	case *ast.EnumPattern:
		if sp, ok := c.fa.SubtypePattern(p); ok && sp.Tests {
			return c.subtypeFacts(subject, sp.Subtype, truth)
		}
	case *ast.ListPattern:
		if sp, ok := c.fa.SubtypePattern(p); ok && sp.Tests {
			return c.namedShapeFacts(subject, sp, truth, len(p.Heads)+len(p.Tails) > 0)
		}
		if len(p.Heads)+len(p.Tails) > 0 {
			holds = truth
		} else if p.TailSpread == nil {
			holds = !truth
		}
	case *ast.MapPattern:
		if sp, ok := c.fa.SubtypePattern(p); ok && sp.Tests {
			return c.namedShapeFacts(subject, sp, truth, len(p.Entries) > 0)
		}
		holds = truth && len(p.Entries) > 0
	case *ast.StructPattern:
		if sp, ok := c.fa.SubtypePattern(p); ok && sp.Tests {
			return c.namedShapeFacts(subject, sp, truth, false)
		}
	case *ast.Binary:
		// `"prefix" + rest`.
		lit, ok := p.Left.(*ast.StringLit)
		holds = truth && ok && p.Op == "+" && lit.Value != ""
	}
	if !holds {
		return nil
	}
	return c.holdsFact(subject)
}

// namedShapeFacts is what `S[a, ..]`, `S{k => v}` or `S{x:, y:}`, a bracket
// or brace pattern that tests the rules of the subtype sp names, proves of
// subject: where it matched, that subject is an S, and that it holds
// something when the pattern takes an element or an entry (takes). Where it
// did not match it proves nothing, since the rules, the shape or a field's
// pattern may have failed.
func (c *checker) namedShapeFacts(subject *Symbol, sp SubtypePattern, truth, takes bool) []subtypeFact {
	if !truth {
		return nil
	}
	facts := c.subtypeFacts(subject, sp.Subtype, true)
	if takes {
		facts = mergeSubtypeFacts(facts, c.holdsFact(subject))
	}
	return facts
}

// subtypeFacts is what a test of whether sym is an s, a subtype of its
// base, proves of it where the test passed (truth) or did not. Where it
// passed, sym is an s. Where it did not, it proves something only when s's
// rules are a range (provableTarget, typeRange) whose other values are one
// range too (outside): a value that is no NonNegativeInt is below zero, and
// one that is no NonZeroInt is zero. A Float that may be NaN fails every
// such test, so nothing is proved of it.
func (c *checker) subtypeFacts(sym *Symbol, s Type, truth bool) []subtypeFact {
	if sym == nil || s == nil {
		return nil
	}
	if truth {
		return []subtypeFact{{sym: sym, is: s}}
	}
	fam := familyOfBase(SubtypeBase(s))
	if fam == nil || !provableTarget(s, fam) {
		return nil
	}
	if fam == floatFamily && !c.bindingRange(sym, fam).known {
		return nil
	}
	in, exact := typeRange(s, fam)
	if !exact {
		return nil
	}
	out, ok := outside(fam, in)
	if !ok {
		return nil
	}
	return []subtypeFact{{sym: sym, fam: fam, rng: out}}
}

// holdsFact is the fact that sym, a List, Vector, Map, Set or String, or a
// user's subtype of one, holds something, or nil for a binding of any
// other type, for one whose type says so already and for no binding.
func (c *checker) holdsFact(sym *Symbol) []subtypeFact {
	if sym == nil || !c.mayHoldNothing(c.bindingType(sym)) {
		return nil
	}
	return []subtypeFact{{sym: sym, nonEmpty: true}}
}

// mayHoldNothing reports whether t is a List, Vector, Map, Set or String,
// or a subtype of one, whose type does not say its values hold something:
// a fact that one does says more of it. A std non-empty subtype, and a
// subtype below one, is not.
func (c *checker) mayHoldNothing(t Type) bool {
	return !nonEmptyByType(t) && c.nonEmptySubtypeOf(SubtypeBase(t)) != nil
}

// comparedFact is what `sym op other` proves of the binding sym where it
// is truth, or nil: whether sym holds something, when other is a literal
// that says so (holdsProved), or a range, when other is a constant of
// sym's numeric base (comparisonFactOf).
func (c *checker) comparedFact(sym *Symbol, other ast.Node, op string, truth bool) []subtypeFact {
	if sym == nil {
		return nil
	}
	if c.holdsProved(other, op, truth) {
		return c.holdsFact(sym)
	}
	if f, ok := c.comparisonFactOf(sym, other, op, truth); ok {
		return []subtypeFact{f}
	}
	return nil
}

// mergeSubtypeFacts joins two lists of facts, one fact per binding.
func mergeSubtypeFacts(a, b []subtypeFact) []subtypeFact {
	out := append([]subtypeFact(nil), a...)
	for _, f := range b {
		merged := false
		for i := range out {
			if out[i].sym == f.sym {
				if f.fam != nil {
					if out[i].fam == nil {
						out[i].fam, out[i].rng = f.fam, f.rng
					} else if out[i].fam == f.fam {
						out[i].rng = meet(f.fam, out[i].rng, f.rng)
					}
				}
				out[i].nonEmpty = out[i].nonEmpty || f.nonEmpty
				if f.is != nil {
					if out[i].is == nil {
						out[i].is = f.is
					} else {
						out[i].is = subtypeMeet(out[i].is, f.is)
					}
				}
				merged = true
				break
			}
		}
		if !merged {
			out = append(out, f)
		}
	}
	return out
}

// narrowableBinding is the parameter or local binding n reads by name, or
// nil.
func (c *checker) narrowableBinding(n ast.Node) *Symbol {
	id, ok := ungroupExpr(n).(*ast.Ident)
	if !ok || c.fa == nil {
		return nil
	}
	sym := c.fa.References[Pos{Line: id.Line, Col: id.Col}]
	if sym == nil || sym.Resolved != nil || (sym.Kind != SymbolParam && sym.Kind != SymbolBinding) {
		return nil
	}
	return sym
}

// bindingType is sym's type where the checker is: narrowed, or declared.
func (c *checker) bindingType(sym *Symbol) Type {
	if t, ok := c.narrowed[sym]; ok {
		return t
	}
	return sym.Type
}

// isIterIsEmpty reports whether callee names std's `Iter.empty?`, by the
// declaration it reaches (stdFuncNamed).
func (c *checker) isIterIsEmpty(callee ast.Node) bool {
	return c.fa.stdFuncNamed(callee) == iterOwnerFunc("empty?")
}

// holdsProved reports whether `x op other` being truth proves x holds
// something, whatever x is: other is an empty literal, `[]`, `{}` or `""`,
// and x differs from it (`x != []` true, `x == []` false), or other is a
// literal that holds something (literalHoldsSomething) and x equals it
// (`x == "a"` true, `x != "a"` false).
func (c *checker) holdsProved(other ast.Node, op string, truth bool) bool {
	if op != "==" && op != "!=" {
		return false
	}
	equal := (op == "==") == truth
	if emptyLiteral(other) {
		return !equal
	}
	switch ungroupExpr(other).(type) {
	case *ast.ListLit, *ast.MapLit, *ast.StringLit, *ast.StringInterp:
		return equal && c.literalHoldsSomething(other)
	}
	return false
}

// emptyLiteral reports whether n is `[]`, `{}` or `""`.
func emptyLiteral(n ast.Node) bool {
	switch l := ungroupExpr(n).(type) {
	case *ast.ListLit:
		return l.TypeName == nil && len(l.Items) == 0 && len(l.Spreads) == 0
	case *ast.MapLit:
		return l.TypeName == nil && len(l.Entries) == 0 && len(l.Spreads) == 0
	case *ast.StringLit:
		return l.Value == "" && !l.Triple
	}
	return false
}

// comparisonFactOf is what `sym op other` proves where it is truth, with
// sym a binding of Int, Float, Decimal or Duration, possibly one of their
// subtypes, and other a constant of its base: an expression whose range is
// one value (a literal, possibly negated, or a binding of one). The
// comparison states a range: `x > k` is (k, +inf), `x <= k` is (-inf, k],
// `x == k` is k alone, and `x != k` excludes k. A false comparison of an
// Int, Decimal or Duration is its opposite one true. A Float comparison
// but `!=` is false for NaN, so a true one proves what it says and that x
// is no NaN, and of a false one only `x != k` false, which is `x == k`,
// proves anything, unless x's range already rules NaN out; `x != 0.0` true
// proves nothing of a Float that may be NaN, since NaN is no NonZeroFloat.
func (c *checker) comparisonFactOf(sym *Symbol, other ast.Node, op string, truth bool) (subtypeFact, bool) {
	fam := familyOfBase(SubtypeBase(c.bindingType(sym)))
	if fam == nil {
		return subtypeFact{}, false
	}
	k, ok := c.exprRange(other, fam).isPoint()
	if !ok {
		return subtypeFact{}, false
	}
	// A Float binding with a range of its own is no NaN, and compares as
	// an ordered value.
	ordered := fam != floatFamily || c.bindingRange(sym, fam).known
	if !truth {
		if !ordered && op != "!=" {
			return subtypeFact{}, false
		}
		op = negatedComparison(op)
	} else if !ordered && op == "!=" {
		return subtypeFact{}, false
	}
	r := fullRange()
	switch op {
	case ">":
		r.lo = rbound{v: k, open: true}
	case ">=":
		r.lo = closedBound(k)
	case "<":
		r.hi = rbound{v: k, open: true}
	case "<=":
		r.hi = closedBound(k)
	case "==":
		r = pointRange(k)
	case "!=":
		r.excl = k
	default:
		return subtypeFact{}, false
	}
	r.typed = true
	return subtypeFact{sym: sym, fam: fam, rng: r.normalize(fam)}, true
}

// mirroredComparison is op with its operands swapped: `0 < x` is `x > 0`.
func mirroredComparison(op string) string {
	switch op {
	case "<":
		return ">"
	case "<=":
		return ">="
	case ">":
		return "<"
	case ">=":
		return "<="
	}
	return op
}

// negatedComparison is the comparison true where op is false, on values
// that are totally ordered: `not (x < 0)` is `x >= 0`.
func negatedComparison(op string) string {
	switch op {
	case "==":
		return "!="
	case "!=":
		return "=="
	case "<":
		return ">="
	case "<=":
		return ">"
	case ">":
		return "<="
	case ">=":
		return "<"
	}
	return op
}

// subtypeProved is the type of a binding of type t that f proves a subtype
// of its base, with what t already says (subtypeMeet), or nil when f proves
// no subtype of t's base.
func subtypeProved(t Type, f subtypeFact) Type {
	if t == nil || f.is == nil || !TypesIdentical(SubtypeBase(t), SubtypeBase(f.is)) {
		return nil
	}
	return subtypeMeet(t, f.is)
}

// narrowedSubtype is the type f gives its binding, whose type is t, and
// the range it has there, or nil when f narrows neither. A binding proven a
// subtype of its base is that subtype with what t already says
// (subtypeProved), and has the range the subtype states. A List, Vector,
// Map, Set or String that holds something is its std non-empty subtype,
// and a user's subtype of one keeps its type and holds something, which
// its range records (famRange.nonEmpty). A numeric fact meets
// the binding's range, and the binding is the narrowest std numeric subtype
// the range proves when that is below its type and the type is the base or
// a std subtype of its family (a user's subtype keeps its type, since no
// std subtype is below it). The type rests on what the range has that rests
// on something other than literals: a binding whose range is its literals'
// (`x = 3`, or an element of `[1, 2, 3]`, spec §4 *Value ranges*) is typed
// by what its type states met with f, so `if x > 2 then return ...` leaves x
// an Int, as it was, though its range is 1 to 2, and the range it has there
// still rests on literals.
func (c *checker) narrowedSubtype(t Type, f subtypeFact) (Type, *famRange) {
	var nt Type
	if m := subtypeProved(t, f); m != nil && !TypesIdentical(m, resolveTypeVar(t)) {
		nt, t = m, m
	}
	if f.nonEmpty {
		if ne := c.nonEmptySubtypeOf(t); ne != nil {
			nt = ne
		} else if c.mayHoldNothing(t) {
			// A user's subtype of a collection or String keeps its type,
			// as one of a number does, and holds something.
			return nt, &famRange{nonEmpty: true}
		}
		return nt, nil
	}
	fam := familyOfBase(SubtypeBase(t))
	if fam == nil || (f.fam != nil && f.fam != fam) {
		return nt, nil
	}
	// What the fact says of the value's range: its own, and what a subtype
	// it proves states.
	said := numRange{}
	if f.fam != nil {
		said = f.rng
	}
	if nt != nil {
		stated, _ := typeRange(f.is, fam)
		said = meet(fam, stated, said)
	}
	if !said.known {
		return nt, nil
	}
	br := c.bindingRange(f.sym, fam)
	r := meet(fam, br, said)
	tr := r
	if br.known && !br.typed {
		// The range keeps resting on literals, so a later fact narrows
		// the binding's type from what this one proves, not from them.
		stated, _ := typeRange(t, fam)
		tr = meet(fam, stated, said)
		r.typed = false
	}
	fr := &famRange{fam: fam, r: r}
	if _, exact := fam.facts(t); !exact {
		return nt, fr
	}
	if st := c.typeForRange(fam, tr, t); !TypesIdentical(st, t) {
		nt = st
	}
	return nt, fr
}

// outside is the range of the values of fam that are not in r, when they
// are one range: those below r's lower bound when r states nothing else,
// those above its upper bound, or zero alone when r is every value off
// zero. ok is false for an r whose other values are two ranges, as those of
// 1 to 65535 are.
func outside(fam *numericFamily, r numRange) (numRange, bool) {
	if !r.known || r.excl != nil {
		return numRange{}, false
	}
	out := fullRange()
	switch {
	case !r.lo.inf && r.hi.inf:
		if r.nonZero && !r.positive() {
			return numRange{}, false
		}
		out.hi = rbound{v: r.lo.v, open: !r.lo.open}
	case r.lo.inf && !r.hi.inf:
		if r.nonZero && (r.hi.v.Sign() > 0 || (r.hi.v.Sign() == 0 && !r.hi.open)) {
			return numRange{}, false
		}
		out.lo = rbound{v: r.hi.v, open: !r.hi.open}
	case r.lo.inf && r.hi.inf && r.nonZero:
		out = pointRange(new(big.Rat))
	default:
		return numRange{}, false
	}
	out.typed = true
	return out.normalize(fam), true
}

// nonEmptySubtypeOf is the std non-empty subtype of t, a List, Vector,
// Map, Set or String that is no subtype, at t's type arguments, or nil:
// what a check that it is not empty narrows a binding of t to, and what a
// value of t that holds something is (holdsSomething).
func (c *checker) nonEmptySubtypeOf(t Type) Type {
	t = resolveTypeVar(t)
	if t == nil || subtypeOf(t) != nil {
		return nil
	}
	var origin, name string
	var args []Type
	switch tt := t.(type) {
	case *ListType:
		origin, name, args = "std/lists", "NonEmptyList", []Type{tt.Elem}
	case *MapType:
		origin, name, args = "std/maps", "NonEmptyMap", []Type{tt.Key, tt.Val}
	case *PrimitiveType:
		if tt != TypeString {
			return nil
		}
		origin, name = "std/strings", "NonEmptyString"
	default:
		if elem, ok := vectorElemType(t); ok {
			origin, name, args = "std/vectors", "NonEmptyVector", []Type{elem}
		} else if elem, ok := setElemType(t); ok {
			origin, name, args = "std/sets", "NonEmptySet", []Type{elem}
		} else {
			return nil
		}
	}
	decl := c.stdSubtypeDecl(origin, name)
	if decl == nil || len(decl.TypeParamDefs) != len(args) {
		return nil
	}
	if len(args) == 0 {
		return decl
	}
	inst := c.freshDistinct(decl, nil)
	inst.TypeArgs = args
	if !TypesIdentical(SubtypeBase(inst), t) {
		return nil
	}
	return inst
}

// stdSubtypeDecl is the std subtype name declared in the std file origin,
// looked up as numericFamilyType looks up a numeric one, or nil.
func (c *checker) stdSubtypeDecl(origin, name string) *DistinctType {
	is := func(t Type) *DistinctType {
		dt, ok := t.(*DistinctType)
		if !ok || !dt.Subtype || dt.Intersection || dt.Origin != origin || dt.Name != name {
			return nil
		}
		return dt
	}
	if fa := c.fa.Program().File(origin); fa != nil && fa.ModuleScope != nil {
		if sym := fa.ModuleScope.LookupLocal(name); sym != nil {
			if dt := is(sym.Type); dt != nil {
				return dt
			}
		}
	}
	if c.reg != nil {
		return is(c.reg.Lookup(name))
	}
	return nil
}

// bindFacts gives sym, a name a pattern binds, what facts prove of the
// value it is bound to, for as long as it lives: facts are of sym, or of
// another binding of the same value. The name's type is the subtype they
// prove (narrowedSubtype) and its range is kept as a binding's value's is
// (bindRange). A nil sym, a discard's, takes nothing.
func (c *checker) bindFacts(sym *Symbol, facts []subtypeFact) {
	if sym == nil || sym.Type == nil {
		return
	}
	for _, f := range facts {
		f.sym = sym
		nt, fr := c.narrowedSubtype(sym.Type, f)
		if nt != nil {
			sym.Type = nt
		}
		if fr != nil {
			if c.symRanges == nil {
				c.symRanges = map[*Symbol]famRange{}
			}
			c.symRanges[sym] = *fr
		}
	}
}

// narrowSubtypes narrows the bindings facts name until the returned func
// runs, which restores what they held before.
func (c *checker) narrowSubtypes(facts []subtypeFact) func() {
	type saved struct {
		sym        *Symbol
		t          Type
		r          famRange
		hadT, hadR bool
		setT, setR bool
	}
	var prev []saved
	for _, f := range facts {
		t := c.bindingType(f.sym)
		if t == nil {
			continue
		}
		nt, fr := c.narrowedSubtype(t, f)
		if nt == nil && fr == nil {
			continue
		}
		s := saved{sym: f.sym}
		s.t, s.hadT = c.narrowed[f.sym]
		s.r, s.hadR = c.symRanges[f.sym]
		if nt != nil {
			if c.narrowed == nil {
				c.narrowed = map[*Symbol]Type{}
			}
			c.narrowed[f.sym] = nt
			s.setT = true
		}
		if fr != nil {
			if c.symRanges == nil {
				c.symRanges = map[*Symbol]famRange{}
			}
			c.symRanges[f.sym] = *fr
			s.setR = true
		}
		prev = append(prev, s)
	}
	return func() {
		for i := len(prev) - 1; i >= 0; i-- {
			s := prev[i]
			if s.setT {
				if s.hadT {
					c.narrowed[s.sym] = s.t
				} else {
					delete(c.narrowed, s.sym)
				}
			}
			if s.setR {
				if s.hadR {
					c.symRanges[s.sym] = s.r
				} else {
					delete(c.symRanges, s.sym)
				}
			}
		}
	}
}

// withCondition runs check with the bindings cond narrows where it is
// truth narrowed.
func (c *checker) withCondition(cond ast.Node, truth bool, check func()) {
	if cond == nil {
		check()
		return
	}
	restore := c.narrowSubtypes(c.condFacts(cond, truth))
	defer restore()
	check()
}

// ifProves answers what n's test proves of bindings where it passed
// (truth) or did not: what its condition does (condFacts), or for `if
// Pattern = value` what the pattern does of a value that is a parameter or
// local binding read by name (patternFacts). A bare `if` stage of a pipe
// tests the piped value, no binding, and proves nothing.
func (c *checker) ifProves(n *ast.If, truth bool) []subtypeFact {
	switch {
	case n.Cond == nil:
		return nil
	case n.CondPattern != nil:
		return c.patternFacts(c.narrowableBinding(n.Cond), n.CondPattern, truth)
	}
	return c.condFacts(n.Cond, truth)
}

// factsAfter answers what holds of bindings after stmt, a statement before
// a block's end, has run and the block goes on: after an `if` whose first
// branch leaves, its test did not pass (ifProves), and after one whose
// `else` leaves, it did; after an `else if` chain with no final `else`
// whose branches all leave, no test passed, each read where the ones before
// it did not (factsWhere); after `assert c`, c is true,
// and after `refute c` false; after `Pattern = value else ...` and `assert
// Pattern = value`, the pattern matched (patternFacts). A binding's `else`
// that gives a fallback goes on where the pattern did not match, and
// proves nothing by it: a fallback stands in for a variant's payload
// (bindingFallbackPayload), and a variant pattern proves nothing.
func (c *checker) factsAfter(stmt ast.Node) []subtypeFact {
	if es, ok := stmt.(*ast.ExprStmt); ok {
		stmt = es.Expr
	}
	switch n := ungroupExpr(stmt).(type) {
	case *ast.Assertion:
		if n.Check || n.Expr == nil {
			return nil
		}
		return c.condFacts(n.Expr, !n.Refute)
	case *ast.PatternBinding:
		return c.patternFacts(c.narrowableBinding(n.Value), n.Pattern, true)
	case *ast.PatternDestructure:
		return c.patternFacts(c.narrowableBinding(n.Value), n.Pattern, true)
	case *ast.If:
		if blk, ok := n.Else.(*ast.Block); ok {
			switch {
			case c.blockLeaves(n.Then):
				return c.ifProves(n, false)
			case c.blockLeaves(blk):
				return c.ifProves(n, true)
			}
			return nil
		}
		var facts []subtypeFact
		for _, link := range ifChainLinks(n) {
			if !c.blockLeaves(link.Then) {
				return nil
			}
			facts = c.factsWhere(facts, func() []subtypeFact {
				return c.ifProves(link, false)
			})
		}
		if !ifChainLacksElse(n) {
			return nil
		}
		return facts
	}
	return nil
}

// blockLeaves reports whether block, checked, never finishes: its last
// expression is `return`, `break`, `continue`, a trap or another
// expression of type Infallible.
func (c *checker) blockLeaves(block *ast.Block) bool {
	tail := tailExpr(block)
	return tail != nil && isInfallibleLike(c.fa.ExprTypes[tail])
}

// blockNarrowings narrows, for the rest of a block, what stmt proves
// (factsAfter), appending what restores it to undo.
func (c *checker) blockNarrowings(stmt ast.Node, undo []func()) []func() {
	facts := c.factsAfter(stmt)
	if len(facts) == 0 {
		return undo
	}
	return append(undo, c.narrowSubtypes(facts))
}

// undoNarrowings runs undo last first.
func undoNarrowings(undo []func()) {
	for i := len(undo) - 1; i >= 0; i-- {
		undo[i]()
	}
}
