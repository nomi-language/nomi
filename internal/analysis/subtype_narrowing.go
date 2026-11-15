package analysis

import "github.com/nomi-language/nomi/internal/ast"

// Narrowing to a std subtype (spec §4 *Narrowing*). A condition the checker
// recognizes proves a std subtype's rule of a parameter or local binding,
// and the binding has that subtype in the code the condition guards: the
// branch it is true in, the branch it is false in, the right operand of an
// `and` or `or`, a `case` arm's body after its guard or condition, and the
// rest of a block after an `if` whose branch leaves or after an `assert`.
// In
//
//	if d == 0 then
//	    return None
//	end
//	Some(Int.divide(n, d))
//
// `d` is a NonZeroInt on the last line. Only a fixed table of conditions
// narrows, on the std numeric subtypes of Int, Float and Decimal and on
// the non-empty subtypes of List, Vector, Map, Set and String: a
// comparison of the binding with a literal (condFacts), `Iter.is_empty`
// of it, an `==` or `!=` with an empty literal, and `not`, `and` and `or`
// of those. A user's subtype never narrows, since its rule runs only when
// the program is built. Bindings are immutable, so a narrowed binding
// holds its value everywhere in the region, a lambda's body included. A
// subtype is its base at run time, so a narrowed read is recorded with
// the subtype (FileAnalysis.ExprTypes) and lowers as any read does.

// subtypeFact is what a condition proves of one binding: the std numeric
// rules it satisfies, or that it holds something.
type subtypeFact struct {
	sym      *Symbol
	num      numericFacts
	nonEmpty bool
}

// condFacts answers what cond proves of bindings where it evaluates to
// truth, at most one fact per binding:
//
//   - `not c` proves what c proves where it has the other value;
//   - `a and b` true proves what each proves true, and `a or b` false what
//     each proves false; the other two prove nothing;
//   - `x op lit` or `lit op x`, a comparison of a binding of Int, Float
//     or Decimal with a literal of its type (comparisonFacts);
//   - `Iter.is_empty(x)` false, `x != empty` true and `x == empty` false,
//     with empty `[]`, `{}` or `""`, prove x holds something, when x is a
//     List, Vector, Map, Set or String.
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
			return mergeSubtypeFacts(c.condFacts(n.Left, truth), c.condFacts(n.Right, truth))
		case "==", "!=", "<", "<=", ">", ">=":
			if f, ok := c.emptinessFact(n, truth); ok {
				return []subtypeFact{f}
			}
			if f, ok := c.comparisonFact(n, truth); ok {
				return []subtypeFact{f}
			}
		case "|>":
			// `xs |> Iter.is_empty()`.
			if call, ok := ungroupExpr(n.Right).(*ast.Call); ok && len(call.Args) == 0 && c.isIterIsEmpty(call.Func) && !truth {
				if sym := c.narrowableBinding(n.Left); sym != nil && c.nonEmptySubtypeOf(c.bindingType(sym)) != nil {
					return []subtypeFact{{sym: sym, nonEmpty: true}}
				}
			}
		}
	case *ast.Call:
		if len(n.Args) == 1 && c.isIterIsEmpty(n.Func) && !truth {
			if sym := c.narrowableBinding(n.Args[0]); sym != nil && c.nonEmptySubtypeOf(c.bindingType(sym)) != nil {
				return []subtypeFact{{sym: sym, nonEmpty: true}}
			}
		}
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
				out[i].num.nonZero = out[i].num.nonZero || f.num.nonZero
				out[i].num.nonNegative = out[i].num.nonNegative || f.num.nonNegative
				out[i].nonEmpty = out[i].nonEmpty || f.nonEmpty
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

// isIterIsEmpty reports whether callee names std's `Iter.is_empty`. A
// program cannot declare its own `Iter`.
func (c *checker) isIterIsEmpty(callee ast.Node) bool {
	switch f := ungroupExpr(callee).(type) {
	case *ast.FieldAccess:
		if f.Field == nil || f.Field.Name != "is_empty" {
			return false
		}
		owner, ok := f.Object.(*ast.TypeIdent)
		return ok && owner != nil && owner.Name == "Iter"
	case *ast.Ident:
		sym := resolvedSymbol(c.fa.References[Pos{Line: f.Line, Col: f.Col}])
		return sym != nil && sym.Kind == SymbolFunction && sym.OwningType == "Iter" && sym.Name == "is_empty"
	}
	return false
}

// emptinessFact is what `x == empty` or `x != empty` proves, with empty
// an empty list, map or string literal on either side.
func (c *checker) emptinessFact(n *ast.Binary, truth bool) (subtypeFact, bool) {
	if n.Op != "==" && n.Op != "!=" {
		return subtypeFact{}, false
	}
	binding, other := n.Left, n.Right
	if emptyLiteral(binding) {
		binding, other = other, binding
	}
	if !emptyLiteral(other) {
		return subtypeFact{}, false
	}
	// `x != []` true, or `x == []` false.
	if (n.Op == "!=") != truth {
		return subtypeFact{}, false
	}
	sym := c.narrowableBinding(binding)
	if sym == nil || c.nonEmptySubtypeOf(c.bindingType(sym)) == nil {
		return subtypeFact{}, false
	}
	return subtypeFact{sym: sym, nonEmpty: true}, true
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

// comparisonFact is what `x op lit` proves where it is truth, with x a
// binding of Int, Float or Decimal, possibly one of their std subtypes,
// and lit a literal of its base, possibly negated, on either side. The
// literal's sign decides: `x > c` with c >= 0 and `x >= c` with c > 0
// prove positive, `x >= 0` non-negative, `x < c` with c <= 0 and `x <= c`
// with c < 0 non-zero, `x == c` what c is, and `x != 0` non-zero. A false
// comparison of an Int or Decimal is its opposite one true. A Float
// comparison but `!=` is false for NaN, so a true one proves what it says
// and that x is no NaN, and of a false one only `x != c` false, which is
// `x == c`, proves anything; `x != 0.0` proves nothing, since NaN is no
// NonZeroFloat.
func (c *checker) comparisonFact(n *ast.Binary, truth bool) (subtypeFact, bool) {
	binding, lit, op := n.Left, n.Right, n.Op
	if numericLiteral(binding) && !numericLiteral(lit) {
		binding, lit, op = lit, binding, mirroredComparison(op)
	}
	sym := c.narrowableBinding(binding)
	if sym == nil {
		return subtypeFact{}, false
	}
	fam := familyOfBase(RefinementBase(c.bindingType(sym)))
	if fam == nil || fam == durationFamily {
		return subtypeFact{}, false
	}
	sign, nan, ok := literalSign(lit, fam)
	if !ok || nan {
		return subtypeFact{}, false
	}
	if !truth {
		if fam == floatFamily && op != "!=" {
			return subtypeFact{}, false
		}
		op = negatedComparison(op)
	} else if fam == floatFamily && op == "!=" {
		return subtypeFact{}, false
	}
	var f numericFacts
	switch op {
	case ">":
		f = numericFacts{nonZero: sign >= 0, nonNegative: sign >= 0}
	case ">=":
		f = numericFacts{nonZero: sign > 0, nonNegative: sign >= 0}
	case "<":
		f = numericFacts{nonZero: sign <= 0}
	case "<=":
		f = numericFacts{nonZero: sign < 0}
	case "==":
		f = numericFacts{nonZero: sign != 0, nonNegative: sign >= 0}
	case "!=":
		f = numericFacts{nonZero: sign == 0}
	}
	if !f.any() {
		return subtypeFact{}, false
	}
	return subtypeFact{sym: sym, num: f}, true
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

// narrowedSubtype is the type f gives its binding, whose type is t, or
// nil when it narrows nothing: t must be the base or a std subtype of its
// family (a user's subtype keeps its type, since no std subtype is below
// it), and f must prove a rule t lacks.
func (c *checker) narrowedSubtype(t Type, f subtypeFact) Type {
	if f.nonEmpty {
		return c.nonEmptySubtypeOf(t)
	}
	fam := familyOfBase(RefinementBase(t))
	if fam == nil {
		return nil
	}
	have, exact := fam.facts(t)
	if !exact {
		return nil
	}
	want := numericFacts{nonZero: have.nonZero || f.num.nonZero, nonNegative: have.nonNegative || f.num.nonNegative}
	if want == have {
		return nil
	}
	return c.numericFamilyType(fam, want, nil, t)
}

// nonEmptySubtypeOf is the std non-empty subtype of t, a List, Vector,
// Map, Set or String that is no subtype, at t's type arguments, or nil.
func (c *checker) nonEmptySubtypeOf(t Type) Type {
	t = resolveTypeVar(t)
	if t == nil || refinementOf(t) != nil {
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
	inst := c.freshDistinct(decl)
	inst.TypeArgs = args
	if !TypesIdentical(RefinementBase(inst), t) {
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

// subtypeNarrowings answers the bindings facts narrow and their types
// there.
func (c *checker) subtypeNarrowings(facts []subtypeFact) map[*Symbol]Type {
	var out map[*Symbol]Type
	for _, f := range facts {
		t := c.bindingType(f.sym)
		if t == nil {
			continue
		}
		if nt := c.narrowedSubtype(t, f); nt != nil {
			if out == nil {
				out = map[*Symbol]Type{}
			}
			out[f.sym] = nt
		}
	}
	return out
}

// narrowSubtypes narrows the bindings facts name until the returned func
// runs, which restores what they held before.
func (c *checker) narrowSubtypes(facts []subtypeFact) func() {
	narrowings := c.subtypeNarrowings(facts)
	if len(narrowings) == 0 {
		return func() {}
	}
	if c.narrowed == nil {
		c.narrowed = map[*Symbol]Type{}
	}
	type saved struct {
		t   Type
		had bool
	}
	prev := make(map[*Symbol]saved, len(narrowings))
	for sym, t := range narrowings {
		old, had := c.narrowed[sym]
		prev[sym] = saved{old, had}
		c.narrowed[sym] = t
	}
	return func() {
		for sym, s := range prev {
			if s.had {
				c.narrowed[sym] = s.t
			} else {
				delete(c.narrowed, sym)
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

// factsAfter answers what holds of bindings after stmt, a statement before
// a block's end, has run and the block goes on: after an `if` whose first
// branch leaves, its condition is false, and after one whose `else`
// leaves, true; after an `else if` chain with no final `else` whose
// branches all leave, every condition is false; after `assert c`, c is
// true, and after `refute c` false.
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
	case *ast.If:
		if n.CondPattern != nil || n.Cond == nil {
			return nil
		}
		if blk, ok := n.Else.(*ast.Block); ok {
			switch {
			case c.blockLeaves(n.Then):
				return c.condFacts(n.Cond, false)
			case c.blockLeaves(blk):
				return c.condFacts(n.Cond, true)
			}
			return nil
		}
		var facts []subtypeFact
		for _, link := range ifChainLinks(n) {
			if link.CondPattern != nil || link.Cond == nil || !c.blockLeaves(link.Then) {
				return nil
			}
			facts = mergeSubtypeFacts(facts, c.condFacts(link.Cond, false))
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
