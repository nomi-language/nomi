package analysis

import (
	"fmt"
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
)

// Checking values into subtypes (subtype.go). A literal of the base
// written where a distinct subtype is expected is that subtype, and
// the compiler evaluates the rules on it when it builds the program; any
// other value of the base is an error that names `option_from`.

// SubtypeLiteral is a literal checked as a subtype
// (FileAnalysis.SubtypeLiterals).
type SubtypeLiteral struct {
	// Type is the subtype the literal is.
	Type Type
	// Steps are the subtypes whose rules the literal must satisfy, in
	// the order SubtypeChecks gives, Type last: the order a diagnostic
	// finds the first rule that fails in. A validated struct is its own
	// one step.
	Steps []SubtypeStep
}

// SubtypeStep is one subtype a SubtypeLiteral is checked against and
// its generated `option_from`, whose Some or None says whether the literal
// satisfies its rule and every rule of its ancestors.
type SubtypeStep struct {
	Type       Type
	OptionFrom ast.Node
	// Check is set for a generic subtype, whose `option_from` is
	// instantiated per type arguments, for a checked `type`, and for a
	// step whose `option_from` reads another value than the `option_from` of the
	// literal's own type does: the call `Type.option_from(v)` at the
	// literal's type arguments, checked as written in the literal's file,
	// whose argument is the identifier SubtypeLiteralName standing for
	// the literal's value at the type the step reads (subtypeCheckCall).
	// Nil otherwise: every step with OptionFrom set reads one value, the one
	// the literal's own type's `option_from` reads.
	Check ast.Node
	// Via are the types between the literal's type and Type, along the
	// first path of parents and wrapped types that reaches it
	// (subtypeVia): for `Top` over `Mid` over `Low`, the step Low has Via
	// [Mid], and for `subtype Low Held` over `type Held Span when ...`,
	// the step Span has Via [Held]. Empty for Type itself and its parents.
	// For a step with Of set, the path starts at Of.
	Via []Type
	// Of is the subtype the literal's head names when Type is a rule of
	// that subtype's chain which a value of the literal's type need not
	// satisfy: `S3["a", "b"]` given to `Over(...)` over `type Over S when
	// ...`, with S3 a subtype of S, is checked against S3's rule as the S3
	// it says it is. Nil for a rule of the literal's own type.
	Of Type
	// Record, for a validated struct's step, is the struct literal whose
	// fields are the record the struct's rule is checked on: the literal
	// itself, or the struct literal under the call forms the literal is
	// written with, `{low: 2, high: 3}` in `Held({low: 2, high: 3})` where
	// a subtype of `type Held Span when ...` is expected. Nil for every
	// other step.
	Record *ast.StructLit
}

// subtypeLiteral reports whether n, ungrouped, is a literal a subtype
// position checks at compile time: a number, a negated number, a string
// with no `${...}`, a codepoint, `True` or `False`, or a typed literal with
// no `${...}` (`Duration"15m"`), whose value the compiler builds already.
func subtypeLiteral(n ast.Node) bool {
	switch v := ungroupExpr(n).(type) {
	case *ast.IntLit, *ast.FloatLit, *ast.DecimalLit, *ast.PercentLit, *ast.StringLit, *ast.CodepointLit:
		return true
	case *ast.TaggedString:
		for _, part := range v.Parts {
			if _, slot := part.(*ast.StringExpr); slot {
				return false
			}
		}
		return true
	case *ast.Unary:
		if v.Op != "-" {
			return false
		}
		switch v.Right.(type) {
		case *ast.IntLit, *ast.FloatLit, *ast.DecimalLit, *ast.PercentLit:
			return true
		}
	case *ast.TypeIdent:
		return v.Name == "True" || v.Name == "False"
	}
	return false
}

// checkSubtypeLiteral checks node, a literal, where the subtype dt is
// expected: against dt's base, as the literal it is, and records it for the
// compile-time check of dt's rules (FileAnalysis.SubtypeLiterals). The
// literal is a dt.
//
// The base of a subtype of a `type` is that type, so the literal is the
// type's own (writesBaseLiteral): `Ids[1, 2]`, `Ids([1, 2])` and
// `UserId(5)` are checked as the `Ids` or `UserId` they build and then
// against dt's rules. A named literal with a part that is no literal is
// the error every literal of a subtype written from parts draws
// (checkLiteralRule), and one the type's own check refused is not
// reported again.
//
// The base of a subtype of a struct or an enum is that struct or enum, so
// the literal is a struct literal or a variant (writesBaseLiteral):
// `Point{x: 1, y: 2}` and `.Circle(1.0)` are checked as the Point or Shape
// they build and then against dt's rules.
func (c *checker) checkSubtypeLiteral(node ast.Node, dt *DistinctType) Type {
	if g, grouped := node.(*ast.GroupedExpr); grouped && !subtypeLiteral(node) {
		// A literal written from parts in parentheses is the literal inside
		// them, checked and recorded there, as checkNodeExpecting descends
		// through them where a subtype is expected (`x: Tight = ({low: 4,
		// high: 3})`): `Held(({low: 4, high: 3}))` is `Held({low: 4, high:
		// 3})`, whose struct's own record the type's then replaces.
		ty := c.checkSubtypeLiteral(g.Expr, dt)
		c.fa.recordExprType(g, c.fa.ExprTypes[g.Expr])
		return ty
	}
	return c.checkSubtypeLiteralAs(node, dt, func(base Type) Type { return c.checkNodeExpecting(node, base) })
}

// checkSubtypeLiteralAs is checkSubtypeLiteral with asBase, which checks
// node as a literal of dt's base and answers its type. A struct literal
// headed by dt's own name is checked there as the unnamed literal where
// the base is expected (checkStructLit).
func (c *checker) checkSubtypeLiteralAs(node ast.Node, dt *DistinctType, asBase func(base Type) Type) Type {
	base := subtypeBaseOf(dt)
	if subtypeOf(base) != nil {
		// The chain reaches no base: a parent that names no type, or a
		// declaration cycle, each reported where it is declared. Checking
		// the literal against the base would expect dt again, so it is
		// checked as itself, and no rule runs on it.
		c.checkNode(node)
		return dt
	}
	mark := len(c.errors)
	before := c.fa.SubtypeLiterals[node]
	ty := asBase(base)
	// The record the literal's check as the base made of it: of the type
	// dt is built from, or of a subtype below it that the literal's head
	// names.
	own := c.fa.SubtypeLiterals[node]
	if own == before {
		own = nil
	}
	line, col := startOf(node)
	fits := true
	switch {
	case ty == nil:
	case containsTypeVar(base) || ContainsTypeParam(base):
		// A generic call's `FewIds<T>` given `Ids["a"]`: the literal
		// solves the type's arguments (distinctLiteralType). A literal of
		// a subtype below the base, `S["a"]` where a `type Over<T> S<T>`
		// is built, solves them at the ancestor the base is (isAlready).
		fits = c.unify(base, ty, map[*TypeParam_]Type{}) == nil || containsTypeVar(base) && c.isAlready(base, ty)
	default:
		fits = c.argMatchesParam(ty, base, c.site(line, col, RecordingKindCallSite))
	}
	if !fits {
		c.addMismatchAt(node, dt, ty, fmt.Sprintf("type mismatch: expected %s, got %s", typeAsWritten(dt, dt), formatTypeForError(ty)))
		return dt
	}
	if subtypeLiteral(node) {
		c.recordSubtypeLiteral(node, dt)
		return dt
	}
	if ty == nil || len(c.errors) > mark || IsSynthesizedLine(line) {
		return dt
	}
	built := c.distinctLiteralType(dt, base, ty)
	if bdt := subtypeOf(built); bdt != nil {
		dt = bdt
	}
	// A literal of dt written from its parts, checked against the type's
	// rules and then dt's (literalChecks). Its record replaces the one the
	// type's own check made (own), on this node for a named literal (`Few[1,
	// 2]`, `Ordered(1, 2)`) and on the argument for the call form
	// (`Few([1, 2])`), so each rule is checked once. A rule of that record
	// which dt's checks do not hold, of a subtype the literal names, stays
	// in the new one (recordSubtypeChecks).
	var bad ast.Node
	if call, isCall := ungroupExpr(node).(*ast.Call); isCall {
		// The record the call form made of its argument is of the type it
		// names: the `type` dt is built from, or a subtype the literal says
		// it is.
		of := c.calleeDistinct(call.Func)
		for _, arg := range call.Args {
			for _, at := range []ast.Node{arg, ungroupExpr(arg)} {
				rec := c.fa.SubtypeLiterals[at]
				if rec == nil || of == nil {
					continue
				}
				if d, ok := resolveTypeVar(rec.Type).(*DistinctType); ok && sameNominalIdentity(d.Origin, d.Name, of.Origin, of.Name) {
					delete(c.fa.SubtypeLiterals, at)
					own = rec
				}
			}
		}
	} else {
		bad = c.nonLiteralPart(node)
	}
	if lit, isStruct := ungroupExpr(node).(*ast.StructLit); isStruct {
		// The struct the literal builds, which its checked type, the
		// subtype, does not name.
		if st, ok := resolveTypeVar(ty).(*StructType); ok {
			c.recordTargetStruct(lit, st)
		}
	}
	c.checkLiteralRule(node, dt, bad, own)
	return built
}

// writesBaseLiteral reports whether node is written as a literal of what
// the subtype dt narrows or the `type` dt wraps, by a form that names what
// it builds:
//
//   - a `type` (literalTypeOf): the type's name in front of a bracket or a
//     brace (`Ids[1, 2]`, `Kvs{"a" => 1}`, `Kvs{}`), or called on literals,
//     which is its call form and, over a tuple, its named literal
//     (`Ids([1, 2])`, `UserId(5)`, `Pair(1, "x")`);
//   - a struct: a struct literal that is no update, headed by the struct's
//     name or by no name (`Point{x: 1, y: 2}`, `{x: 1, y: 2}`);
//   - an enum: one of its variants, with literal payloads when it is called
//     (`.Dot`, `Shape.Dot`, `.Circle(1.0)`, `Shape.Square{side: 1.0}`).
//
// A subtype's literal is its base's, so such a node where dt is expected is
// checked against dt's rules (checkSubtypeLiteral), and so is one given to
// the call form of a subtype or of a `type` with a rule in its chain
// (subtypeCtorArg, checkedCtorArg). A call on a computed value is no
// literal, and is the value of the base it is anywhere. False for a dt over
// any other type, whose literals name no type, for a struct literal headed
// by dt's own name, which its own check makes the unnamed one
// (checkStructLit), and for a literal in parentheses, which is
// checked as the literal inside them.
func (c *checker) writesBaseLiteral(node ast.Node, dt *DistinctType) bool {
	switch base := resolveTypeVar(subtypeBaseOf(dt)).(type) {
	case *StructType:
		lit, ok := node.(*ast.StructLit)
		if !ok || lit.Spread != nil || len(lit.Positional) > 0 {
			return false
		}
		if lit.TypeName == nil {
			return true
		}
		named, ok := c.structLitHead(lit).(*StructType)
		return ok && sameNominalIdentity(named.Origin, named.Name, base.Origin, base.Name)
	case *EnumType:
		et, variant := c.variantLiteral(node)
		return variant && (et == nil || sameNominalIdentity(et.Origin, et.Name, base.Origin, base.Name))
	}
	base := literalTypeOf(dt)
	if base == nil {
		return false
	}
	named := c.literalNames(node)
	return named != nil && !named.Subtype && sameNominalIdentity(named.Origin, named.Name, base.Origin, base.Name)
}

// literalNames is the `type` or the subtype the literal node says it
// builds, by a form that names it: the name in front of a bracket or a
// brace (`Ids[1, 2]`, `Kvs{"a" => 1}`, `Kvs{}`), or the name called on
// literals, which is its call form and, over a tuple, its named literal
// (`Ids([1, 2])`, `UserId(5)`, `Pair(1, "x")`). The two spellings name one
// literal. Nil for a literal with no such name, for a call on a computed
// value, which is no literal, and for a literal in parentheses.
func (c *checker) literalNames(node ast.Node) *DistinctType {
	var named *DistinctType
	switch n := node.(type) {
	case *ast.ListLit:
		if n.TypeName != nil {
			_, named = c.headNames(n.TypeName, n.Line, n.Col)
		}
	case *ast.MapLit:
		if n.TypeName != nil {
			_, named = c.headNames(n.TypeName, n.Line, n.Col)
		}
	case *ast.StructLit:
		if n.TypeName != nil && len(n.Fields) == 0 && len(n.Positional) == 0 && n.Spread == nil {
			_, named = c.headNames(n.TypeName, n.Line, n.Col)
		}
	case *ast.Call:
		if c.nonLiteralPart(n) == nil {
			named = c.calleeDistinct(n.Func)
		}
	}
	return named
}

// structLitHead is the type the name in front of the struct literal lit
// names, without reporting anything about it, or nil.
func (c *checker) structLitHead(lit *ast.StructLit) Type {
	if lit.TypeName == nil {
		return nil
	}
	if _, dot := lit.TypeName.(*ast.DotVariantType); dot {
		return nil
	}
	named, err := ResolveTypeExpr(lit.TypeName, c.reg, nil, c.fa)
	if err != nil {
		return nil
	}
	return resolveTypeVar(named)
}

// variantLiteral reports whether n is written as a variant of an enum whose
// every payload is a literal (nonLiteralPart): a dot-leading variant, a
// variant named bare or through its enum, either of them called on
// literals, or a struct-shaped variant's brace literal. et is the enum the
// name says, nil for a dot-leading variant, whose enum is its position's.
func (c *checker) variantLiteral(n ast.Node) (et *EnumType, ok bool) {
	switch v := n.(type) {
	case *ast.DotVariant, *ast.TypeIdent, *ast.FieldAccess:
		return c.namesVariant(v)
	case *ast.Call:
		if et, ok = c.namesVariant(v.Func); ok && c.firstNonLiteralPart(v.Args) != nil {
			return nil, false
		}
		return et, ok
	case *ast.StructLit:
		if v.TypeName == nil || v.Spread != nil {
			return nil, false
		}
		if _, dot := v.TypeName.(*ast.DotVariantType); dot {
			return nil, true
		}
		mark, undeterminedMark := len(c.errors), len(c.undetermined)
		et, _, _, ok = c.resolveVariantPrefixInValuePos(v.TypeName, v.Line, v.Col)
		c.errors, c.undetermined = c.errors[:mark], c.undetermined[:undeterminedMark]
		return et, ok && et != nil
	}
	return nil, false
}

// namesVariant reports whether n names a variant of an enum: a dot-leading
// `.Circle`, whose enum its position gives (et is nil), or a name the file
// resolved to a variant, bare or through its enum (`None`, `Shape.Circle`).
func (c *checker) namesVariant(n ast.Node) (et *EnumType, ok bool) {
	if _, dot := n.(*ast.DotVariant); dot {
		return nil, true
	}
	ref, isName := typeNameRefOf(n)
	if !isName || c.fa == nil {
		return nil, false
	}
	sym := c.fa.References[ref.pos]
	for sym != nil && sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym == nil || sym.Kind != SymbolEnumVariant {
		return nil, false
	}
	return enumOfVariantSymbol(sym), true
}

// calleeDistinct is the distinct type or subtype a call's callee names,
// `Ids` in `Ids([1, 2])` and `ids.Ids` in `ids.Ids([1, 2])`, or nil for
// any other callee.
func (c *checker) calleeDistinct(callee ast.Node) *DistinctType {
	dt, _ := c.calleeType(callee).(*DistinctType)
	return dt
}

// calleeType is the type a call's callee names, `Span` in `Span({...})`
// and `ids.Ids` in `ids.Ids([1, 2])`, or nil for any other callee.
func (c *checker) calleeType(callee ast.Node) Type {
	ref, ok := typeNameRefOf(callee)
	if !ok {
		return nil
	}
	_, named, ok := c.namedType(ref)
	if !ok {
		return nil
	}
	return named
}

// recordSubtypeLiteral notes that the literal node is checked as the
// subtype t, and makes a hover on it say so.
func (c *checker) recordSubtypeLiteral(node ast.Node, t Type) {
	c.recordSubtypeChecks(node, t, SubtypeChecks(t), nil)
}

// recordSubtypeChecks is recordSubtypeLiteral for the literal node of t
// checked against checks, the types of SubtypeChecks(t) whose rules no
// other record under node checks. own is the record this one replaces, the
// one the literal's check as what t is built from made of it, or nil.
//
// A literal headed by the name of a subtype below what t is built from
// says it is that subtype, and its own record holds the rules of that
// subtype's chain. Those that are none of checks stay, each a step Of the
// subtype, so the literal satisfies every rule it names: `Over(S3["a",
// "b"])` over `type Over S when ...` is checked as an S, an S3 and an
// Over. own's steps come first, in their order, since a subtype's
// `option_from` checks its ancestors' rules too and the first step that fails
// is the one a diagnostic names. A validated struct's step keeps the struct
// literal own's names (SubtypeStep.Record), which node, a call form on it,
// is not.
func (c *checker) recordSubtypeChecks(node ast.Node, t Type, checks []Type, own *SubtypeLiteral) {
	if c.fa.SubtypeLiterals == nil {
		c.fa.SubtypeLiterals = map[ast.Node]*SubtypeLiteral{}
	}
	sameRule := func(a, b Type) bool {
		ao, an := ruleOwnerName(a)
		bo, bn := ruleOwnerName(b)
		return an != "" && sameNominalIdentity(ao, an, bo, bn)
	}
	var steps []SubtypeStep
	if own != nil {
		for _, s := range own.Steps {
			step := SubtypeStep{Type: s.Type, Record: s.Record}
			if !slices.ContainsFunc(checks, func(check Type) bool { return sameRule(check, s.Type) }) {
				if step.Of = s.Of; step.Of == nil {
					step.Of = own.Type
				}
			}
			steps = append(steps, step)
		}
	}
	for _, check := range checks {
		if !slices.ContainsFunc(steps, func(s SubtypeStep) bool { return sameRule(s.Type, check) }) {
			steps = append(steps, SubtypeStep{Type: check})
		}
	}
	rec := &SubtypeLiteral{Type: t}
	// What t's own `option_from` reads, which the steps called by name read
	// with it.
	reads := subtypeBaseOf(resolveTypeVar(t))
	// Each parent's rules before t's own (SubtypeChecks), so the first
	// rule that fails is the one the diagnostic names.
	for i, step := range steps {
		check, from := step.Type, t
		if step.Of != nil {
			from = step.Of
		}
		step.Via = subtypeVia(from, check)
		if lit, isStruct := ungroupExpr(node).(*ast.StructLit); isStruct && step.Record == nil && IsValidatedStruct(check) {
			// The struct's own check of the literal records it here; a
			// record that replaces that one carries it (own).
			step.Record = lit
		}
		dt := subtypeOf(check)
		if dt == nil || len(dt.TypeArgs) == 0 {
			// A checked `type`'s `option_from` is its OptionFrom impl's, which a
			// call written in this file reaches (subtypeCheckCall).
			dt = checkedDistinctOf(check)
		} else if dt.Intersection {
			dt = nil
		}
		// The steps whose `option_from` is called by name are called on one
		// value, the one t's own reads. A step that reads another is a call
		// of its own too, on the value it reads: a validated struct's reads
		// the record of its fields, where a subtype of the struct reads the
		// struct, and a subtype under a `type` reads what the type wraps,
		// where a subtype of the type reads the type (`subtype Sub Over`
		// over `type Over S when ...` over `subtype S List<String> when
		// ...`: S's reads the list and Sub's the Over).
		stepReads := subtypeBaseOf(resolveTypeVar(check))
		apart := reads != nil && stepReads != nil && !TypesIdentical(stepReads, reads)
		if apart || dt != nil && (len(dt.TypeArgs) > 0 || !dt.Subtype) {
			var refused *TypeError
			_, owner := ruleOwnerName(check)
			step.Check, refused = c.subtypeCheckCall(node, check, i)
			if step.Check == nil {
				line, col := startOf(node)
				if refused != nil {
					// The check call does not type: what it reported, at
					// the literal, since its own nodes stand where no
					// source is.
					e := *refused
					e.Line, e.Col, e.EndLine, e.EndCol = line, col, 0, 0
					c.report(e)
				} else if line > 0 && !IsSynthesizedLine(line) {
					// No declaration to check it through: never silently
					// unchecked.
					c.report(TypeError{Line: line, Col: col, Message: fmt.Sprintf(
						"this %s literal cannot be checked when the program is compiled: the program has no declaration of %s to check it through",
						formatTypeForError(t), owner)}.WithHint(fmt.Sprintf(
						"build the value with `%s.option_from(...)`", owner)))
				}
				return
			}
		} else if origin, nominal := nominalOrigin(check); nominal {
			if sym := c.lookupTypeMethodSymbol(check.String(), "option_from", origin); sym != nil {
				step.OptionFrom = sym.Node
			}
		}
		rec.Steps = append(rec.Steps, step)
	}
	c.fa.SubtypeLiterals[node] = rec
	line, col := startOf(node)
	if !subtypeLiteral(node) {
		// A literal written from parts has the hover of its type, and a
		// variant its own.
		return
	}
	if line <= 0 || IsSynthesizedLine(line) {
		return
	}
	c.fa.References[Pos{Line: line, Col: col}] = &Symbol{
		Name: subtypeLiteralText(node),
		Kind: SymbolLiteral,
		Pos:  Pos{Line: line, Col: col},
		Type: t,
		Doc:  fmt.Sprintf("checked as %s %s when the program is compiled: `%s`", ArticleFor(typeName(t)), typeName(t), SubtypeRule(t)),
		Span: len(subtypeLiteralText(node)),
	}
}

// OpenLiteralCode tags the error for a literal checked as a type with a rule
// whose type arguments name a type parameter of the declaration the literal
// is written in.
const OpenLiteralCode = "literal-of-open-type"

// refuseOpenSubtypeLiterals reports each recorded literal whose type names a
// type parameter, once every body of the file is checked and its variables
// are solved, and drops its record. A rule is checked per instance, at the
// literal's type arguments, and a literal has one check, made where it is
// written: `Short[]` as a `Short<T>` in the body of `fn empty<T>`, in a
// generic type's rule or as the default of a generic struct's field has no
// type arguments to check it at.
func (c *checker) refuseOpenSubtypeLiterals() {
	if c.fa == nil {
		return
	}
	var open []ast.Node
	for node, rec := range c.fa.SubtypeLiterals {
		if firstTypeParam(rec.Type) != nil {
			open = append(open, node)
		}
	}
	slices.SortFunc(open, func(a, b ast.Node) int {
		al, ac := startOf(a)
		bl, bc := startOf(b)
		if al != bl {
			return al - bl
		}
		return ac - bc
	})
	for _, node := range open {
		t := resolveSolvedVars(c.fa.SubtypeLiterals[node].Type)
		delete(c.fa.SubtypeLiterals, node)
		line, col := startOf(node)
		tp := firstTypeParam(t)
		e := TypeError{Line: line, Col: col, Code: OpenLiteralCode, Message: fmt.Sprintf(
			"this %s literal cannot be checked when the program is compiled: `%s` is a type parameter, which stands for another type at each use, and a rule is checked at the literal's type arguments",
			formatTypeForError(t), tp.Name_)}.Spanning(node)
		if _, owner := ruleOwnerName(t); owner != "" {
			e = e.WithHint(fmt.Sprintf("build the value with `%s.option_from(...)`, an `Option<%s>`, which checks the rule when the program runs", owner, formatTypeForError(t)))
		}
		c.report(e)
	}
}

// firstTypeParam is the first type parameter t names, through solved
// variables, or nil.
func firstTypeParam(t Type) *TypeParam_ {
	var found *TypeParam_
	walkType(t, func(p Type) bool {
		if tp, ok := p.(*TypeParam_); ok && found == nil {
			found = tp
		}
		return found == nil
	})
	return found
}

// ruleOwnerName is the declaring file and the name of t, a type whose
// `option_from` checks a rule: a subtype, a `type` with a rule in its chain or
// a validated struct. The name is empty for any other type and for an
// intersection, which no declaration names.
func ruleOwnerName(t Type) (origin, name string) {
	switch tt := resolveTypeVar(t).(type) {
	case *DistinctType:
		if !tt.Intersection {
			return tt.Origin, tt.Name
		}
	case *StructType:
		return tt.Origin, tt.Name
	}
	return "", ""
}

// subtypeDeclSymbol is the symbol that declares t, a type with a rule
// (ruleOwnerName): the one this file binds to its name, or, where the
// file binds the name to nothing or to another type, the declaring file's
// own. A literal is checked against t whatever this file names, so the
// check call's owner is resolved through it rather than through a name in
// scope.
func (c *checker) subtypeDeclSymbol(t Type) *Symbol {
	origin, name := ruleOwnerName(t)
	declares := func(got Type) bool {
		o, n := ruleOwnerName(got)
		return n != "" && sameNominalIdentity(o, n, origin, name)
	}
	if declares(c.reg.Lookup(name)) {
		if sym := c.fa.ModuleScope.Lookup(name); sym != nil {
			return sym
		}
	}
	home := c.fa.Program().File(origin)
	if home == nil || home.ModuleScope == nil {
		return nil
	}
	sym := home.ModuleScope.LookupLocal(name)
	if sym == nil || !declares(sym.Type) {
		return nil
	}
	return sym
}

// SubtypeLiteralName is the identifier a generic subtype's check
// call (SubtypeStep.Check) passes the literal's value through: a name
// no source can write.
const SubtypeLiteralName = "subtype literal"

// subtypeCheckCall is the call `Name.option_from(v)` that checks the
// literal node against t, a generic subtype, a checked `type` or a
// validated struct (ruleOwnerName), its step-th check, at t's type
// arguments, typed as a call written in this file would be, with v
// (SubtypeLiteralName) what t's `option_from` reads (subtypeBaseOf). Its
// owner is t's declaration (subtypeDeclSymbol), recorded at the owner's
// node, so the call needs no name of this file. Its nodes stand at the
// literal's line and at columns below zero, unique per literal and step,
// where no source token is, so its records collide with none. Nil when
// there is no such call, and with the first error the call reported when
// it does not check (a type argument that breaks a bound of t's `where`).
func (c *checker) subtypeCheckCall(node ast.Node, t Type, step int) (ast.Node, *TypeError) {
	_, name := ruleOwnerName(t)
	if c.fa == nil || name == "" {
		return nil, nil
	}
	line, col := startOf(node)
	if line <= 0 || IsSynthesizedLine(line) {
		return nil, nil
	}
	typeSym := c.subtypeDeclSymbol(t)
	if typeSym == nil {
		return nil, nil
	}
	at := -(col*64 + step*4)
	owner := &ast.TypeIdent{Name: name, Line: line, Col: at - 1}
	value := identExpr(SubtypeLiteralName, line, at-3)
	call := &ast.Call{Func: fieldAccess(owner, "option_from", line, at-2), Args: []ast.Node{value}, Line: line, Col: at}
	c.fa.References[Pos{Line: line, Col: at - 1}] = typeSym
	base := subtypeBaseOf(resolveTypeVar(t))
	c.fa.References[Pos{Line: line, Col: at - 3}] = &Symbol{Name: SubtypeLiteralName, Kind: SymbolBinding, Type: base, Pos: Pos{Line: line, Col: at - 3}}
	mark, undeterminedMark := len(c.errors), len(c.undetermined)
	got := c.checkNode(call)
	var refused *TypeError
	if len(c.errors) > mark {
		e := c.errors[mark]
		refused = &e
	}
	c.errors, c.undetermined = c.errors[:mark], c.undetermined[:undeterminedMark]
	if refused != nil || got == nil {
		return nil, refused
	}
	return call, nil
}

// SubtypeRuleCheck is a generic subtype's rule as its declaration
// checks it for effects (FileAnalysis.SubtypeRuleChecks). Type is the
// subtype. Tries are the calls `Name.option_from(v)` its declaration
// typed, each at one set of type arguments, in order; the IR builder
// lowers each. Empty when none checks;
// vmhost still checks every impl of its bounds' interfaces and every
// instance of its `option_from` the program has.
type SubtypeRuleCheck struct {
	Type  *DistinctType
	Tries []SubtypeRuleTry
}

// SubtypeRuleTry is one call of a SubtypeRuleCheck, whose argument
// is the identifier SubtypeLiteralName, of type Arg.
type SubtypeRuleTry struct {
	Check ast.Node
	Arg   Type
}

// ruleWitnesses are the types tried, in order, as every type argument of a
// generic subtype whose rule its declaration checks for effects, after
// its bounds' interfaces: one of them meets most bounds a rule needs
// (Comparable, Hashable, Display).
func ruleWitnesses() []Type {
	return []Type{TypeInt, TypeString, TypeFloat, TypeBool, TypeUnit}
}

// boundWitness is the type that stands for tp at a generic subtype's
// declaration check: a value of its bound's interface, or of the
// conjunction of its bounds, which any implementor can be, or Int for a
// parameter with no bound.
func boundWitness(tp *TypeParam_) Type {
	switch len(tp.Bounds) {
	case 0:
		return TypeInt
	case 1:
		return tp.Bounds[0]
	}
	return NewConjunction(tp.Bounds)
}

// recordSubtypeRuleCheck types, for the generic subtype n, the call
// `Name.option_from(v)` at the type arguments its declaration is checked at,
// and records them (FileAnalysis.SubtypeRuleChecks). The IR builder
// lowers each and vmhost refuses the rule when one can reach an effect, so
// a rule is checked whether or not a literal of it is, as a non-generic
// one is through its `option_from`.
//
// The first try gives each parameter the interface of its bounds
// (boundWitness), which meets them whichever they are, so a rule whose
// bounds only the program's own types meet is checked too. A call of a
// bound's function on a value of interface type dispatches, and the VM's
// effect walk reaches every implementation of a dispatched function the
// program has. The second gives every parameter the first of
// ruleWitnesses that checks, for a rule whose first instance the machine
// cannot run (`a <= b` on two interface values). vmhost
// adds every impl of a bound's interface and every instance of the rule's
// `option_from` the program has (irbuild.SubtypeRuleSite).
//
// Each try's nodes stand at the `when` keyword's line, at columns below
// every literal check's (subtypeCheckCall).
func (c *checker) recordSubtypeRuleCheck(n *ast.TypeDef) {
	if c.fa == nil || n.Rule == nil || len(n.TypeParams) == 0 || n.RuleLine <= 0 || IsSynthesizedLine(n.RuleLine) {
		return
	}
	dt := subtypeOf(c.reg.Lookup(n.Name))
	if dt == nil {
		dt = checkedDistinctOf(c.reg.Lookup(n.Name))
	}
	if dt == nil || dt.Inner == nil || len(dt.TypeParamDefs) == 0 || subtypeOf(subtypeBaseOf(dt)) != nil {
		return
	}
	if strings.HasPrefix(dt.Origin, "std/") {
		// The IR builder checks the rules of a program's own files only.
		return
	}
	typeSym := c.fa.ModuleScope.Lookup(n.Name)
	if typeSym == nil {
		return
	}
	rc := &SubtypeRuleCheck{Type: dt}
	if c.fa.SubtypeRuleChecks == nil {
		c.fa.SubtypeRuleChecks = map[*ast.TypeDef]*SubtypeRuleCheck{}
	}
	c.fa.SubtypeRuleChecks[n] = rc
	line := n.RuleLine
	try := func(i int, subs map[*TypeParam_]Type) bool {
		arg := Substitute(subtypeBaseOf(dt), subs)
		at := -(1<<20 + n.RuleCol*64 + i*4)
		owner := &ast.TypeIdent{Name: n.Name, Line: line, Col: at - 1}
		value := identExpr(SubtypeLiteralName, line, at-3)
		call := &ast.Call{Func: fieldAccess(owner, "option_from", line, at-2), Args: []ast.Node{value}, Line: line, Col: at}
		c.fa.References[Pos{Line: line, Col: at - 1}] = typeSym
		c.fa.References[Pos{Line: line, Col: at - 3}] = &Symbol{Name: SubtypeLiteralName, Kind: SymbolBinding, Type: arg, Pos: Pos{Line: line, Col: at - 3}}
		mark, undeterminedMark := len(c.errors), len(c.undetermined)
		c.ruleWitness = i == 0
		got := c.checkNode(call)
		c.ruleWitness = false
		failed := len(c.errors) > mark
		c.errors, c.undetermined = c.errors[:mark], c.undetermined[:undeterminedMark]
		if failed || got == nil {
			return false
		}
		rc.Tries = append(rc.Tries, SubtypeRuleTry{Check: call, Arg: arg})
		return true
	}
	at := func(each func(*TypeParam_) Type) map[*TypeParam_]Type {
		subs := map[*TypeParam_]Type{}
		for _, tp := range dt.TypeParamDefs {
			subs[tp] = each(tp)
		}
		// A bound may name another parameter (`T: Into<U>`).
		for tp, t := range subs {
			subs[tp] = Substitute(t, subs)
		}
		return subs
	}
	i := 0
	try(i, at(boundWitness))
	bounded := slices.ContainsFunc(dt.TypeParamDefs, func(tp *TypeParam_) bool { return len(tp.Bounds) > 0 })
	for _, witness := range ruleWitnesses() {
		if !bounded {
			// The first try was at Int already.
			break
		}
		i++
		if try(i, at(func(*TypeParam_) Type { return witness })) {
			break
		}
	}
}

// subtypeVia answers the types strictly between from and to, whose rule a
// literal of from is checked against, along the first path that reaches
// it: from a subtype to each of its parents, taken in the order they are
// written, and from a `type` with a rule in its chain (checkedDistinctOf)
// to what it wraps. So `subtype Low Held` over `type Held Span when ...`
// reaches Span through Held.
func subtypeVia(from, to Type) []Type {
	var path []Type
	var walk func(t Type, depth int) bool
	walk = func(t Type, depth int) bool {
		if depth > maxSubtypeChain {
			return false
		}
		next := SubtypeParents(t)
		if checked := checkedDistinctOf(t); checked != nil {
			next = []Type{DistinctInner(checked)}
		}
		for _, p := range next {
			if TypesIdentical(p, to) {
				return true
			}
			path = append(path, p)
			if walk(p, depth+1) {
				return true
			}
			path = path[:len(path)-1]
		}
		return false
	}
	if TypesIdentical(from, to) || !walk(from, 0) {
		return nil
	}
	return path
}

// typeName is t's name as a diagnostic spells it.
func typeName(t Type) string {
	if t == nil {
		return ""
	}
	return t.String()
}

// subtypeLiteralText is how a diagnostic and a hover spell the literal.
func subtypeLiteralText(n ast.Node) string {
	return RenderLiteral(n)
}

// RenderLiteral spells a literal as the source writes it.
func RenderLiteral(n ast.Node) string {
	return strings.Join(strings.Fields(format.RenderNode(n)), " ")
}

// ruleCallForm reports whether the call form of dt checks its one argument
// itself (callFormArg): dt is a subtype, or a `type` with a rule in its
// chain, over some type.
func ruleCallForm(dt *DistinctType) bool {
	return dt.Inner != nil && (dt.Subtype || checkedDistinctOf(dt) != nil)
}

// callSpelling is a call form as the program wrote it, for the messages
// about it: label is the type's name or the variant that spells it (`Few`,
// `ids.Few`, `Held.Few`), call is what follows it, `(...)` or, piped, `()`,
// and enum is the enum whose variant label is, nil for the type's own name.
type callSpelling struct {
	label, call string
	enum        *EnumType
}

// callFormArg checks arg, the one argument of the call form of dt
// (ruleCallForm): the argument of the prefix call, `Port(8080)`, and the
// value piped into the stage, `8080 |> Port()`, which is that argument
// (spec §8 *Pipes*), through the type's own name or a variant that embeds
// it, as form spells it. It checks arg itself, so its caller has not.
func (c *checker) callFormArg(arg ast.Node, dt *DistinctType, form callSpelling) {
	if dt.Subtype {
		c.subtypeCtorArg(arg, dt, form)
		return
	}
	c.checkedCtorArg(arg, dt, form)
}

// subtypeCtorArg checks the one argument of a distinct subtype's call
// form, `Port(8080)`: a literal is checked as a dt; any other value is an
// error naming `option_from`, since its rules would have to run when the
// program does.
func (c *checker) subtypeCtorArg(arg ast.Node, dt *DistinctType, form callSpelling) {
	if subtypeLiteral(arg) {
		c.checkSubtypeLiteral(arg, dt)
		return
	}
	// `FewIds(Ids[1, 2])`, `Admin(UserId(5))`: a literal of the `type` dt
	// narrows is dt's literal, as it is where a dt is expected.
	if c.writesBaseLiteral(ungroupExpr(arg), dt) || literalOfParts(arg) {
		// `Pair([3, 4])`, `Asc((1, 2))`, `Wide(0..10)`, `Right(Point{x: 1,
		// y: 2})`: a collection, tuple, range or struct literal builds the
		// subtype as it does where one is expected, and its check there
		// records it or reports its first part that is no literal.
		argTy := c.checkNodeExpecting(arg, dt)
		if argTy != nil && !c.isAlready(dt, argTy) {
			if base := subtypeBaseOf(dt); c.unifyInto(base, argTy, nil) != nil {
				// A literal of another shape than the base's, on its extent
				// (callFormRefusal).
				c.addMismatchAt(arg, dt, argTy, fmt.Sprintf("type mismatch: expected %s, got %s", typeAsWritten(dt, dt), formatTypeForError(argTy)))
				return
			}
			c.report(c.callFormRefusal(arg, dt, argTy, form))
		}
		return
	}
	// The argument is a value of the base, which types what takes its type
	// from its position: `Round(.Circle(r))` names Shape's variant.
	argTy := c.checkNodeExpecting(arg, subtypeBaseOf(dt))
	if argTy == nil {
		// The argument has an error of its own (`Port(&1)` outside a
		// capture), and no type to say anything more about.
		return
	}
	if c.isAlready(dt, argTy) {
		// `Port(port)`: already a Port.
		return
	}
	if proven := c.provenSubtype(arg, argTy, dt); proven != nil {
		// `Port(n)` after `if n >= 1 and n <= 65535`: its range proves
		// the rule (ranges.go).
		c.fa.recordExprType(arg, proven)
		return
	}
	c.report(c.callFormRefusal(arg, dt, argTy, form))
}

// callFormRefusal is the error for arg, a value of type got that the call
// form of dt, a subtype or a `type` with a rule in its chain, does not
// take, with the call form spelled as form. It stands on arg's extent, from
// where the argument starts, as an argument of the wrong type does: the
// refusal of `Small(n)` in `Percent(Small(n))` is at `Small(n)`, not at a
// position inside it. A value that is a dt
// already, computed or a literal of dt, has nothing to be built from: the
// error says the call is not needed (callFormNotNeeded), where a subtype's
// call form takes such a value as the position that expects the subtype
// does (subtypeCtorArg). A value computed when the program runs is the
// error that names `option_from` (subtypeNeedsCheck, checkedNeedsCheck). A
// literal (nonLiteralPart) is computed by nothing: it is a literal of
// another type than dt's literal is written as, and the error says so and
// names that type, `Smallest(Small(5))` over `subtype Smallest Small when
// ...` and `Admin(Other(5))` over a subtype of `type UserId Int`.
func (c *checker) callFormRefusal(arg ast.Node, dt *DistinctType, got Type, form callSpelling) TypeError {
	line, col := startOf(arg)
	if c.isAlready(dt, got) {
		return callFormNotNeeded(arg, got, form, fmt.Sprintf("%s(<%s>)", form.label, formatTypeForError(DistinctInner(dt))))
	}
	c.solveCallForm(dt, got)
	if need := resolveSolvedVars(literalWrittenAs(dt)); need != nil && c.nonLiteralPart(arg) == nil && !TypesIdentical(need, got) {
		e := TypeError{Line: line, Col: col, Message: fmt.Sprintf("%s(...) takes a literal of %s, and `%s` is a literal of %s",
			form.label, typeAsWritten(dt, need), RenderLiteral(arg), formatTypeForError(got))}
		if hint, ok := c.subtypeMismatchHint(dt, got); ok {
			e = e.WithHint(hint)
		}
		return e.Spanning(arg)
	}
	if dt.Subtype {
		return subtypeNeedsCheck(line, col, dt, got, form.label+form.call).Spanning(arg)
	}
	return checkedNeedsCheck(line, col, dt, got, form.label, arg).Spanning(arg)
}

// callFormNotNeeded is the error for arg, a value of type got, given to a
// call form that builds a got: the call form of a `type` with a rule in its
// chain or of a validated struct, which takes a literal, given a value that
// is one already. The call builds nothing the value is not, and the
// `option_from` every other refusal names takes what the type is built from,
// so the help says to use the value. Through an enum that embeds the type
// (form.enum) it is the error every embedded spelling draws for a value
// already built, which says the value widens (alreadyBuiltMessage); forms
// is how that message spells the constructions the variant takes. It
// stands on arg's extent, as every refusal of a call form's argument does
// (callFormRefusal).
func callFormNotNeeded(arg ast.Node, got Type, form callSpelling, forms string) TypeError {
	name, text := formatTypeForError(got), RenderLiteral(arg)
	if form.enum != nil {
		return errAt(arg, alreadyBuiltMessage(form.label, form.enum, name, forms))
	}
	written := form.label + form.call
	remove := written
	if form.call == "()" {
		remove = "|> " + written
	}
	return errAt(arg, fmt.Sprintf("%s is not needed: `%s` is already %s %s",
		written, text, ArticleFor(name), name)).WithHint(fmt.Sprintf("remove `%s` and use `%s` as it is", remove, text))
}

// solveCallForm solves the type arguments the call form of dt left open
// from got, the type of the value it was given and refuses, so that the
// refusal names the instance the program wrote: `Tiny(Short(["a"]))` over
// `subtype Tiny<T> Short<T>` takes a literal of List<String>. The value is
// matched against dt and each type dt is built from, down to its base, at
// its own type or at the ancestor of it that the layer declares
// (isAlready). An argument it does not solve is spelled by its parameter
// (typeAsWritten).
func (c *checker) solveCallForm(dt *DistinctType, got Type) {
	if got == nil {
		return
	}
	var layer Type = dt
	for depth := 0; depth <= maxSubtypeChain && containsTypeVar(layer); depth++ {
		if c.isAlready(layer, got) {
			return
		}
		d, ok := resolveTypeVar(layer).(*DistinctType)
		if !ok || d.Inner == nil {
			return
		}
		layer = DistinctInner(d)
	}
}

// typeAsWritten spells t, a type a message names beside the call form of
// dt, with each type argument of dt that nothing solved as the parameter
// it stands for: `Short<T>`, as the declaration writes it, and never
// `Short<_>`. A solved argument is its solution.
func typeAsWritten(dt *DistinctType, t Type) string {
	if len(dt.TypeArgs) != len(dt.TypeParamDefs) {
		return formatTypeForError(resolveSolvedVars(t))
	}
	return formatTypeForError(mapOpenVars(t, func(v *TypeVar) Type {
		for i, arg := range dt.TypeArgs {
			if open, isVar := resolveTypeVar(arg).(*TypeVar); isVar && open == v {
				return dt.TypeParamDefs[i]
			}
		}
		return nil
	}, true, 0))
}

// literalWrittenAs is the type a literal of t is a literal of: the `type`
// a subtype narrows or a `type` wraps (literalTypeOf), whose literal names
// it, and for any other subtype or checked `type` the base at the end of
// its chain (subtypeBaseOf), an Int for `subtype Smallest Small when ...`
// over a subtype of Int.
func literalWrittenAs(t *DistinctType) Type {
	if named := literalTypeOf(t); named != nil {
		return named
	}
	return subtypeBaseOf(t)
}

// isAlready reports whether a value of have is a value of want, the type a
// call form builds or the subtype a `type` wraps, so that the call form
// takes it with no check. A generic want whose type arguments the
// construction has not solved (freshDistinct) is solved from the value, as
// a constructor's argument solves them: with `xs` a `Short<String>`,
// `Short(xs)` and `xs |> Plain()` over `type Plain<T> Short<T>` are a
// `Short<String>` and a `Plain<String>`. The value may be of a subtype
// below want, which is matched at the ancestor of want's declaration.
func (c *checker) isAlready(want, have Type) bool {
	if !containsTypeVar(want) {
		return TypeAssignable(want, have)
	}
	for _, t := range append([]Type{have}, SubtypeAncestors(have)...) {
		if sameTypeShape(want, t) && c.unifyInto(want, t, nil) == nil {
			return true
		}
	}
	return false
}

// literalOfParts reports whether n, ungrouped, is a literal written from
// parts, which builds the type its position expects: a list, vector, set,
// map, tuple or range literal, or a struct literal that is no update.
func literalOfParts(n ast.Node) bool {
	switch v := ungroupExpr(n).(type) {
	case *ast.ListLit, *ast.MapLit, *ast.TupleLit, *ast.RangeLit:
		return true
	case *ast.StructLit:
		return v.Spread == nil
	}
	return false
}

// checkedKindText names what dt is in a diagnostic: "a subtype" or "a
// validated type".
func checkedKindText(dt *DistinctType) string {
	if dt.Subtype {
		return "a subtype"
	}
	return "a validated type"
}

// checkedCtorArg checks the one argument of the call form of a checked
// distinct type (checkedDistinctOf), `Email("a@b.c")` or `UserId(5)`: a
// literal is checked against the type's rules when the program is
// compiled, a value already of a `type`'s inner subtype passes when the
// type adds no rule, and any other value is an error naming `option_from`.
// The literal of a `type` over another `type` is that type's own, as a
// subtype's is (writesBaseLiteral): `Outer(Inner(5))`.
func (c *checker) checkedCtorArg(arg ast.Node, dt *DistinctType, form callSpelling) {
	if name, _ := c.opaqueOutside(dt); name != "" {
		// The call form is refused as construction (checkOpaqueConstructor),
		// which ends the form's check and drops every error below
		// (endRefused). What the refusal does not undo is the literal's
		// record: a literal argument would be recorded for dt's rules, with
		// a check call of `dt.option_from` that is refused in its turn, at the
		// literal, for a form that builds nothing. So the argument is
		// checked as the expression it is and nothing is recorded.
		c.checkNode(arg)
		return
	}
	inner := DistinctInner(dt)
	if subtypeLiteral(arg) {
		c.checkSubtypeLiteral(arg, dt)
		return
	}
	named := c.literalNames(ungroupExpr(arg))
	if named != nil && sameNominalIdentity(named.Origin, named.Name, dt.Origin, dt.Name) {
		// `Few(Few[1])`, `Few(Few([1]))`: a literal of dt itself is a dt
		// already, as a computed one is, and no literal of what dt is built
		// from.
		if argTy := c.checkNode(arg); argTy != nil {
			c.report(c.callFormRefusal(arg, dt, argTy, form))
		}
		return
	}
	// A literal that names a subtype is one literal in its two spellings,
	// `S3["a"]` and `S3(["a"])`, and `Small(5)` for a subtype of no
	// collection: a literal of the subtype's base that says it is that
	// subtype, checked here as the literal written from its parts is.
	if literalOfParts(arg) || named != nil && named.Subtype {
		if dt.Rule == "" {
			// `Ids([1, 2])` over `NonEmptyList<Int>`: the literal is the
			// inner subtype's, checked as one.
			if argTy := c.checkNodeExpecting(arg, inner); argTy != nil && !c.isAlready(inner, argTy) {
				c.report(c.callFormRefusal(arg, dt, argTy, form))
			}
			return
		}
		if bad := c.nonLiteralPart(arg); bad != nil {
			c.solveCallForm(dt, c.checkNode(arg))
			line, col := startOf(bad)
			c.reportNoLiteral(bad, checkedNeedsCheck(line, col, dt, nil, form.label, arg))
			return
		}
		// Checked as a literal of dt is, which solves dt's type arguments
		// from it (`Loud(["a"])` is a Loud<String>).
		c.checkSubtypeLiteral(arg, dt)
		return
	}
	if c.writesBaseLiteral(ungroupExpr(arg), dt) {
		// `Outer(Inner(5))`, `B(Few([1]))`, `Tight(Ordered(1, 2))`, `M(Kvs{})`:
		// a literal of the `type` dt wraps is the literal dt's call form
		// takes, as it is the literal of a subtype of that type.
		c.checkSubtypeLiteral(arg, dt)
		return
	}
	argTy := c.checkNode(arg)
	if argTy == nil {
		return
	}
	if dt.Rule == "" && c.isAlready(inner, argTy) {
		// `UserId(p)` with p a PositiveInt: already checked.
		return
	}
	c.report(c.callFormRefusal(arg, dt, argTy, form))
}

// checkedNeedsCheck is the error for a computed value given to the call
// form of a checked distinct type: it names `T.option_from` on the argument.
func checkedNeedsCheck(line, col int, dt *DistinctType, got Type, label string, arg ast.Node) TypeError {
	argText := RenderLiteral(arg)
	inner := typeAsWritten(dt, DistinctInner(dt))
	var msg string
	switch {
	case dt.Rule != "":
		what := "a value"
		if got != nil {
			what = ArticleFor(formatTypeForError(got)) + " " + formatTypeForError(got)
		}
		msg = fmt.Sprintf("%s(...) takes a literal: %s is a validated type, and %s computed when the program runs may not satisfy its rule `%s`",
			label, dt.Name, what, dt.Rule)
	default:
		msg = fmt.Sprintf("%s(...) takes a literal or %s %s: %s wraps the subtype %s, and %s %s computed when the program runs may not be one",
			label, ArticleFor(inner), inner, dt.Name, inner, ArticleFor(formatTypeForError(got)), formatTypeForError(got))
	}
	return TypeError{Line: line, Col: col, Message: msg}.WithHint(fmt.Sprintf(
		"check the value with `%s.option_from(%s)`, an `Option<%s>`", dt.Name, argText, typeAsWritten(dt, dt)))
}

// subtypeNeedsCheck is the error for a value of a subtype's base, or
// of an ancestor, where the subtype is expected: its rules are checked
// only on a literal, so the value goes through `option_from`, or through the
// subtype's pattern, which tests them.
func subtypeNeedsCheck(line, col int, dt *DistinctType, got Type, what string) TypeError {
	msg := fmt.Sprintf("%s takes a literal: %s is a subtype, and %s %s computed when the program runs may not satisfy its rule",
		what, dt.Name, ArticleFor(formatTypeForError(got)), formatTypeForError(got))
	if what == "" {
		msg = fmt.Sprintf("type mismatch: expected %s, got %s", dt.Name, formatTypeForError(got))
	}
	return TypeError{Line: line, Col: col, Message: msg}.WithHint(fmt.Sprintf(
		"check the value with `%s.option_from(...)`, which is `Some` %s", dt.Name, optionFromSomeWhen(dt))).WithHint(subtypePatternHint(dt, "it"))
}

// optionFromSomeWhen says when dt's option_from answers Some: when its rule
// holds, or, for a subtype with no rule of its own (`subtype Pixels
// PositiveInt and Int64`), when the value is each of its parents.
func optionFromSomeWhen(dt *DistinctType) string {
	if dt.Rule == "" {
		return fmt.Sprintf("when it is each of %s, and `None` when not", subtypeParentsText(dt))
	}
	return fmt.Sprintf("when it satisfies `%s` and `None` when not", dt.Rule)
}

// opaqueBuildHelp is the help that says how this file gets a value of t
// when it may not write the form a help would name, and whether t is such a
// type. Every help that names a way to build a value asks it first:
//
//   - t is opaque outside this file (opaqueOutside): its call form, its
//     literal, its variants and its `option_from` are its file's, so the help
//     points at the functions that file exports;
//   - t is a subtype of a `type` that is opaque outside this file, or a
//     `type` with a rule built from one (literalTypeOf): t's literal is that
//     type's, which this file cannot write, so a value one of that file's
//     functions answered is checked with t's `option_from`.
func (c *checker) opaqueBuildHelp(t Type) (string, bool) {
	if name, home := c.opaqueOutside(t); name != "" {
		// `e: Email = s` outside email.nomi.
		return fmt.Sprintf("%s is opaque outside %s: build one with a function that file exports", name, home), true
	}
	dt, _ := resolveTypeVar(t).(*DistinctType)
	if dt == nil || dt.Intersection || !dt.Subtype && checkedDistinctOf(dt) == nil {
		return "", false
	}
	under := literalTypeOf(dt)
	if under == nil {
		return "", false
	}
	_, home := c.opaqueOutside(under)
	if home == "" {
		return "", false
	}
	// `Mine(5)` and `Few(5)` over an opaque Secret of another file.
	is := fmt.Sprintf("is built from %s %s", ArticleFor(under.Name), under.Name)
	if dt.Subtype {
		is = "is a subtype of " + under.Name
	}
	return fmt.Sprintf("%s %s, which is opaque outside %s: get %s %s from a function that file exports, and check it with `%s.option_from(...)`",
		dt.Name, is, home, ArticleFor(under.Name), under.Name, dt.Name), true
}

// subtypeMismatchHint is the help for `type mismatch: expected Port, got
// Int`: a value of a subtype's base or ancestor goes through option_from. It
// names only forms this file can write (opaqueBuildHelp).
func (c *checker) subtypeMismatchHint(want, have Type) (string, bool) {
	if cd := checkedDistinctOf(want); cd != nil && have != nil && !containsTypeVar(have) {
		under := literalTypeUnder(cd, have)
		direct := TypesIdentical(subtypeBaseOf(cd), have) || TypesIdentical(DistinctInner(cd), have)
		if direct || under != nil {
			if help, ok := c.opaqueBuildHelp(cd); ok {
				return help, true
			}
		}
		if direct {
			return fmt.Sprintf("%s is a new type, which nothing converts to; build one with `%s(...)` from a literal, or check a value with `%s.option_from(...)`",
				cd.Name, cd.Name, cd.Name), true
		}
		if under != nil {
			// `Outer(5)` over `type Inner Int`: an Int is no Inner.
			return fmt.Sprintf("%s is built from %s %s, so its call form takes %s's literal: write `%s(%s(...))`, or check %s %s with `%s.option_from(...)`",
				cd.Name, ArticleFor(under.Name), under.Name, under.Name, cd.Name, under.Name, ArticleFor(under.Name), under.Name, cd.Name), true
		}
	}
	dt := subtypeOf(want)
	if dt == nil || have == nil || containsTypeVar(have) {
		return "", false
	}
	if dt.Intersection {
		// The members have's type does not give it, named when it gives
		// the others: an Even where `Even and Port` is expected lacks Port.
		var lacks, tests []string
		parents := SubtypeParents(dt)
		for _, p := range parents {
			if !TypesIdentical(have, p) && !subtypeWidensTo(have, p) {
				lacks = append(lacks, ArticleFor(formatTypeForError(p))+" "+formatTypeForError(p))
				tests = append(tests, "value is "+subtypeOf(p).Name+"(_)")
			}
		}
		which := ""
		if len(lacks) > 0 && len(lacks) < len(parents) {
			which = fmt.Sprintf(", and %s %s need not be %s", ArticleFor(formatTypeForError(have)), formatTypeForError(have), strings.Join(lacks, " or "))
		}
		// A test per member narrows the value to each, and what they prove
		// meets; `option_from` on one member answers a value that is no longer
		// the others.
		return fmt.Sprintf("a value is %s when it is each of them%s: test it with a pattern for each it is not yet, as in `if %s`, which narrows it, or pass a subtype below all of them",
			dt.Name, which, strings.Join(tests, " and ")), true
	}
	if base := literalTypeUnder(dt, have); base != nil {
		if help, ok := c.opaqueBuildHelp(dt); ok {
			return help, true
		}
		// `Admin(5)` over `type UserId Int`: an Int is no UserId.
		return fmt.Sprintf("%s is a subtype of %s, so its literal is %s's: write `%s(...)`, or check %s %s with `%s.option_from(...)`",
			dt.Name, base.Name, base.Name, base.Name, ArticleFor(base.Name), base.Name, dt.Name), true
	}
	for _, anc := range SubtypeAncestors(dt) {
		// A generic call's NonEmptyList<T> given a List<String>: the
		// ancestor at the argument's type arguments is the value's type.
		args := map[*TypeParam_]Type{}
		matchTypeParams(anc, have, args)
		if TypesIdentical(anc, have) || len(args) > 0 && TypesIdentical(Substitute(anc, args), have) {
			return fmt.Sprintf("%s is a subtype of %s; check the value with `%s.option_from(...)`, which is `Some` %s",
				dt.Name, subtypeParentsText(dt), dt.Name, optionFromSomeWhen(dt)), true
		}
	}
	return "", false
}

// literalTypeUnder answers the `type` whose literal builds a t
// (literalTypeOf) when have is what that type wraps or is built from, or
// what the literal of that is built from in its turn, at any depth: an Int
// where an `Admin` or an `Outer` over `type UserId Int` is wanted, and a
// List<String> where `Top` over `type Outer Sub when ...` is wanted, with
// Sub a subtype of a `type` over a list. Neither is a literal of t, and t's
// call form takes the literal of the type answered. Nil otherwise.
func literalTypeUnder(t *DistinctType, have Type) *DistinctType {
	base := literalTypeOf(t)
	layer := base
	for depth := 0; layer != nil && depth <= maxSubtypeChain; depth++ {
		if TypesIdentical(DistinctInner(layer), have) || TypesIdentical(subtypeBaseOf(layer), have) {
			return base
		}
		layer = literalTypeOf(layer)
	}
	return nil
}

// checkUncheckedSubtype types the value a generated `option_from` builds once
// the rules hold: the value, of the subtype's base, as the subtype.
func (c *checker) checkUncheckedSubtype(n *ast.UncheckedSubtype) Type {
	t := c.reg.Lookup(n.Subtype)
	if dt, ok := t.(*DistinctType); ok && len(dt.TypeParamDefs) > 0 {
		// A generic subtype at fresh type arguments, which the value
		// solves: built from xs, a List<Int>, it is a NonEmptyList<Int>.
		t = c.freshDistinct(dt, nil)
	}
	base := subtypeBaseOf(t)
	if base == nil {
		c.checkNode(n.Value)
		return nil
	}
	have := c.checkNodeExpecting(n.Value, base)
	if have != nil && c.unifyInto(base, have, nil) != nil {
		line, col := startOf(n.Value)
		c.addError(line, col, fmt.Sprintf("type mismatch: expected %s, got %s", formatTypeForError(base), formatTypeForError(have)))
	}
	// The IR builder builds the value by this type: a generic validated
	// type at the arguments solved here.
	return resolveSolvedVars(t)
}

// checkSubtypeRule types a generated `option_from`'s call of its rule: the
// rule, a `(P) -> Bool`, applied to the value, a P, is a Bool.
func (c *checker) checkSubtypeRule(n *ast.SubtypeRule) Type {
	rule := c.checkNode(n.Rule)
	ft, ok := rule.(*FuncType)
	if !ok || len(ft.Params) != 1 {
		c.checkNode(n.Value)
		return TypeBool
	}
	have := c.checkNodeExpecting(n.Value, ft.Params[0])
	if dt := subtypeOf(have); dt != nil && dt.Inner == nil {
		// A subtype a parent cycle left with no parent, reported at
		// its declaration.
		return TypeBool
	}
	if have != nil && c.unifyInto(ft.Params[0], have, nil) != nil {
		line, col := startOf(n.Value)
		c.addError(line, col, fmt.Sprintf("type mismatch: expected %s, got %s", formatTypeForError(ft.Params[0]), formatTypeForError(have)))
	}
	return TypeBool
}

// checkSubtypeParentCheck types a generated `option_from`'s check against
// the subtype's parent: the parent's own `option_from` when the parent is a
// subtype, and `Some(value)` when it is the base. Only the one that
// applies is checked, and which one is recorded for the IR builder. The
// parent's type expression is resolved, and so recorded, whether or not the
// front end wrote an `option_from` call for it: a tuple or function type names
// no subtype and has none.
func (c *checker) checkSubtypeParentCheck(n *ast.SubtypeParentCheck, expected Type) Type {
	viaSubtype := false
	if n.Parent != nil {
		if parent, err := c.resolveBodyType(n.Parent); err == nil && n.Subtype != nil && subtypeOf(parent) != nil {
			viaSubtype = true
			// A parent over another base is reported at the declaration
			// (checkSubtypeParents); its check is not typed again here.
			if call, ok := n.Subtype.(*ast.Call); ok && len(call.Args) == 1 {
				if have := c.checkNode(call.Args[0]); have != nil && !TypesIdentical(SubtypeBase(parent), SubtypeBase(have)) {
					viaSubtype = false
				}
			}
		}
	}
	if c.fa.SubtypeParents == nil {
		c.fa.SubtypeParents = map[*ast.SubtypeParentCheck]bool{}
	}
	c.fa.SubtypeParents[n] = viaSubtype
	if viaSubtype {
		return c.checkNodeExpecting(n.Subtype, expected)
	}
	return c.checkNodeExpecting(n.Plain, expected)
}

// SubtypeParentChoice answers the expression a generated `option_from`'s
// parent check stands for (checkSubtypeParentCheck).
func SubtypeParentChoice(fa *FileAnalysis, n *ast.SubtypeParentCheck) ast.Node {
	if fa != nil && fa.SubtypeParents[n] {
		return n.Subtype
	}
	return n.Plain
}

// validateSubtypeDecls reports the subtype declarations among a
// file's nodes that the language rules out: an opaque one, whose point is
// that its base is visible; a generic validated struct; one written inside
// a body; and an
// enum variant that embeds one (spec §4 *Subtypes*).
func (b *builder) validateSubtypeDecls(nodes []ast.Node) {
	add := func(line, col int, msg string) {
		b.file.TypeErrors = append(b.file.TypeErrors, TypeError{Line: line, Col: col, Message: msg})
	}
	subtypes := map[string]bool{}
	for _, node := range nodes {
		switch d := node.(type) {
		case *ast.TypeDef:
			if !d.Subtype {
				continue
			}
			subtypes[d.Name] = true
			if d.Opaque {
				add(d.Line, d.Col, fmt.Sprintf("a subtype cannot be opaque: `%s`'s values are values of its parent, which every file sees; drop `opaque`, or declare a new type, `opaque type %s ...`, and check values in its constructor", d.Name, d.Name))
			}
		case *ast.StructDef:
			if d.Rule != nil && len(d.TypeParams) > 0 {
				add(d.TypeParams[0].Line, d.TypeParams[0].Col, fmt.Sprintf("a validated struct takes no type parameters: `%s`'s rule is checked on values of one struct; a generic subtype narrows a type, `subtype %s<T> ...` with a `when` rule", d.Name, d.Name))
			}
		}
	}
	for _, node := range nodes {
		switch d := node.(type) {
		case *ast.EnumDef:
			for _, v := range d.Variants {
				if v.Kind == "embedded" && subtypes[TypeExprBaseName(v.EmbeddedTypeExpr)] {
					add(v.Line, v.Col, fmt.Sprintf("an enum cannot embed the subtype `%s`: its values are values of its parent; embed that type, or declare a variant over it", TypeExprBaseName(v.EmbeddedTypeExpr)))
				}
			}
		case *ast.FuncDef, *ast.TestDecl, *ast.ImplBlock:
			ast.Inspect(node, func(n ast.Node) bool {
				switch inner := n.(type) {
				case *ast.TypeDef:
					if inner.Subtype {
						add(inner.Line, inner.Col, fmt.Sprintf("a subtype is declared at the top of a file: move `%s` out of the body", inner.Name))
					} else if inner.Rule != nil {
						add(inner.RuleLine, inner.RuleCol, fmt.Sprintf("a type with a rule is declared at the top of a file: move `%s` out of the body", inner.Name))
					}
				case *ast.StructDef:
					if inner.Rule != nil {
						add(inner.RuleLine, inner.RuleCol, fmt.Sprintf("a struct with a rule is declared at the top of a file: move `%s` out of the body", inner.Name))
					}
				}
				return true
			})
		}
	}
}

// checkBodyTypesOverSubtypes reports a `type` inside a body whose inner
// type resolves to a subtype, `type Local PositiveInt`. Such a type is a
// validated type, built only through `option_from`, which is a generated impl
// block, and an impl cannot stand in a body; so it is declared at the top
// of a file, as a subtype and a type with a rule are
// (validateSubtypeDecls). Whether the inner type is a subtype is known
// only once names resolve, which is why this is the checker's and not the
// builder's.
func (c *checker) checkBodyTypesOverSubtypes(nodes []ast.Node) {
	for _, node := range nodes {
		switch node.(type) {
		case *ast.FuncDef, *ast.TestDecl, *ast.ImplBlock:
		default:
			continue
		}
		ast.Inspect(node, func(n ast.Node) bool {
			td, ok := n.(*ast.TypeDef)
			if !ok || td.Subtype || td.Rule != nil {
				return true
			}
			sym := c.fa.Definitions[Pos{Line: td.Line, Col: td.Col}]
			if sym != nil && checkedDistinctOf(sym.Type) != nil {
				c.addError(td.Line, td.Col, fmt.Sprintf(
					"a type over a subtype is declared at the top of a file: move `%s` out of the body, so that it has `%s.option_from`",
					td.Name, td.Name))
			}
			return true
		})
	}
}

// checkSubtypeParents reports a subtype of several parents
// (`subtype PositiveInt NonNegativeInt and NonZeroInt when ...`) whose parents
// do not all reach one base, the type its values are at run time, or that
// names one parent twice.
func (c *checker) checkSubtypeParents(n *ast.TypeDef) {
	if !n.Subtype {
		return
	}
	dt := subtypeOf(c.reg.Lookup(n.Name))
	if dt == nil || dt.Inner == nil {
		return
	}
	if c.checkSubtypeHasARule(n, dt) || len(n.MoreParents) == 0 {
		return
	}
	first := DistinctInner(dt)
	firstBase := SubtypeBase(first)
	if subtypeOf(firstBase) != nil {
		// A chain with no base is reported where it is declared.
		return
	}
	seen := []Type{first}
	for _, te := range n.MoreParents {
		parent, err := ResolveTypeExpr(te, c.reg, nil, nil)
		if err != nil {
			continue
		}
		line, col := typeExprPos(te, n.Line, n.Col)
		dup := false
		for _, s := range seen {
			dup = dup || TypesIdentical(s, parent)
		}
		if dup {
			c.addError(line, col, fmt.Sprintf("`%s` names the parent %s twice", n.Name, formatTypeForError(parent)))
			continue
		}
		seen = append(seen, parent)
		base := SubtypeBase(parent)
		if subtypeOf(base) != nil || TypesIdentical(base, firstBase) {
			continue
		}
		c.report(TypeError{Line: line, Col: col, Message: fmt.Sprintf(
			"the parents of %s narrow different types: %s is %s %s and %s is %s %s",
			n.Name, formatTypeForError(first), ArticleFor(formatTypeForError(firstBase)), formatTypeForError(firstBase),
			formatTypeForError(parent), ArticleFor(formatTypeForError(base)), formatTypeForError(base))}.WithHint(
			"a subtype's value is one value at run time, its parents' base, so every parent narrows the same type"))
	}
}

// checkSubtypeHasARule reports a subtype that narrows nothing, and
// answers whether it did: one with no rule anywhere in its chain,
// `subtype Celsius Float` or `subtype Item Priced and Costed`, and one of a
// single parent with no `when` of its own, `subtype Small Digit`, whose
// values are its parent's. A subtype narrows with its own `when`, or as the
// intersection of two or more parents with a rule among them. A `where`
// bounds type arguments, not values, so it narrows nothing either. Each is
// the type it names under another name, which is a typealias.
func (c *checker) checkSubtypeHasARule(n *ast.TypeDef, dt *DistinctType) bool {
	if n.Rule != nil {
		return false
	}
	ruleless := len(SubtypeChecks(dt)) == 0
	if !ruleless && len(n.MoreParents) > 0 {
		return false
	}
	parents := []string{n.InnerTypeExpr.TypeString()}
	for _, p := range n.MoreParents {
		parents = append(parents, p.TypeString())
	}
	target := strings.Join(parents, " and ")
	head := n.Name
	if len(n.TypeParams) > 0 {
		var names []string
		for _, tp := range n.TypeParams {
			names = append(names, tp.Name)
		}
		head += "<" + strings.Join(names, ", ") + ">"
	}
	where := ""
	if len(n.WhereClauses) > 0 {
		var parts []string
		for _, wc := range n.WhereClauses {
			var bounds []string
			for _, b := range wc.Bounds {
				bounds = append(bounds, b.TypeString())
			}
			parts = append(parts, wc.Name+": "+strings.Join(bounds, " and "))
		}
		where = " where " + strings.Join(parts, ", ")
	}
	msg := fmt.Sprintf("a subtype with no rule has the same values as %s: `%s` adds no `when`, and nothing it narrows has one", target, n.Name)
	if !ruleless {
		msg = fmt.Sprintf("a subtype of one parent with no rule of its own has the same values as %s: `%s` adds no `when`", target, n.Name)
	}
	c.report(TypeError{Line: n.Line, Col: n.Col, Message: msg}.WithHint(fmt.Sprintf(
		"name it with `typealias %s %s%s`, declare a new type with `type %s %s end`, or give the subtype a rule with `when`",
		head, target, where, head, target)))
	return true
}

// checkSubtypeImpl reports an interface impl whose receiver is a
// distinct subtype: the subtype's value is its base's at run time,
// so it has its base's impls and none of its own (subtype.go). An
// inherent block, and the `option_from` generated for it, are allowed.
func (c *checker) checkSubtypeImpl(n *ast.ImplBlock) {
	if n.Interface == nil && !IsSynthesizedLine(n.Line) && n.Receiver != nil {
		// The generated function's name is taken.
		if recv, err := ResolveTypeExpr(n.Receiver, c.reg, nil, nil); err == nil && IsSubtype(recv) {
			for _, item := range n.Items {
				if fd, ok := item.(*ast.FuncDef); ok && fd.Name == "option_from" {
					c.addError(fd.Line, fd.Col, fmt.Sprintf("`%s.%s` is generated for `%s`; name this function otherwise", recv, fd.Name, recv))
				}
			}
		}
	}
	if n.Interface == nil || n.Receiver == nil {
		return
	}
	if !IsSynthesizedLine(n.Line) && implInterfaceName(c.fa, n.Interface) == "OptionFrom" {
		if c.reportSuppliedOptionFrom(n) {
			return
		}
	}
	line, col := n.Line, n.Col
	if IsSynthesizedLine(line) && n.SynthOriginLine > 0 {
		line, col = n.SynthOriginLine, n.SynthOriginCol
	}
	iface := implInterfaceName(c.fa, n.Interface)
	if gt, generic := n.Interface.(*ast.GenericType); generic {
		// `impl Add<Port, Int> for Int`: the impl would be selected at
		// run time by Port's base, where the base's own impl already is.
		// The right operand of `/`, `remainder`, `<<<` and `>>>` may be a
		// subtype (operandSubtypeInterfaces): `impl Divide<NonZeroInt, Int> for Int`
		// states which divisors the operator takes.
		for i, arg := range gt.Params {
			if i == 0 && operandSubtypeInterfaces[iface] {
				continue
			}
			if at, err := ResolveTypeExpr(arg, c.reg, nil, nil); err == nil && subtypeOf(at) != nil {
				c.report(TypeError{Line: line, Col: col, Message: fmt.Sprintf(
					"an impl's interface cannot take the subtype `%s` as an argument: `%s` is %s %s at run time, so the impl is %s's",
					at, at, ArticleFor(formatTypeForError(SubtypeBase(at))), formatTypeForError(SubtypeBase(at)), formatTypeForError(SubtypeBase(at)))}.WithHint(fmt.Sprintf(
					"a %s passes wherever %s %s is expected, so the impl at %s serves it already",
					at, ArticleFor(formatTypeForError(SubtypeBase(at))), formatTypeForError(SubtypeBase(at)), formatTypeForError(SubtypeBase(at)))))
				return
			}
		}
	}
	recv, err := ResolveTypeExpr(n.Receiver, c.reg, nil, nil)
	if err != nil {
		return
	}
	dt := subtypeOf(recv)
	if dt == nil {
		return
	}
	c.report(TypeError{Line: line, Col: col, Message: fmt.Sprintf(
		"a subtype implements no interface of its own: `%s` is %s %s at run time and has %s's impls",
		dt.Name, ArticleFor(formatTypeForError(SubtypeBase(dt))), formatTypeForError(SubtypeBase(dt)), formatTypeForError(SubtypeBase(dt)))}.WithHint(fmt.Sprintf(
		"to give `%s` behavior of its own, write functions in `impl %s`; for a type with its own `%s`, declare a distinct type, `type %s %s`, and check values in its constructor",
		dt.Name, dt.Name, iface, dt.Name, formatTypeForError(dt.Inner))))
}

// subtypeLiteralsTakeExpected reports whether a call's arguments hold a
// literal that the expected type, which has a subtype in it, would check
// as that subtype: `Some(22)` expected to be an `Option<Port>`. The call
// seeds its type parameters from the expected type, as it does for a number
// literal (numberLiteralsTakeExpected).
func (c *checker) subtypeLiteralsTakeExpected(args []ast.Node, expected Type) bool {
	if !subtypeInType(expected) {
		return false
	}
	for _, a := range args {
		if c.holdsSubtypeLiteral(a) {
			return true
		}
	}
	return false
}

// holdsSubtypeLiteral reports whether n is a literal a subtype
// position checks, or a collection, tuple or map literal or a call's
// argument list with one inside. An empty collection literal, `[]` or
// `{}`, is one: a subtype position checks it as a whole, and its rule
// may refuse it (checkCollectionSubtypeLit).
func (c *checker) holdsSubtypeLiteral(n ast.Node) bool {
	if subtypeLiteral(n) {
		return true
	}
	switch v := ungroupExpr(n).(type) {
	case *ast.NamedArg:
		return c.holdsSubtypeLiteral(v.Value)
	case *ast.ListLit:
		if len(v.Items) == 0 && len(v.Spreads) == 0 {
			return true
		}
		for _, item := range v.Items {
			if c.holdsSubtypeLiteral(item) {
				return true
			}
		}
	case *ast.TupleLit:
		for _, item := range v.Items {
			if c.holdsSubtypeLiteral(item) {
				return true
			}
		}
	case *ast.MapLit:
		if len(v.Entries) == 0 && len(v.Spreads) == 0 {
			return true
		}
		for _, e := range v.Entries {
			if c.holdsSubtypeLiteral(e.Key) || c.holdsSubtypeLiteral(e.Value) {
				return true
			}
		}
	case *ast.RangeLit:
		return c.nonLiteralPart(v) == nil
	case *ast.StructLit:
		if v.Spread != nil {
			return false
		}
		for _, f := range v.Fields {
			if c.holdsSubtypeLiteral(f.Value) {
				return true
			}
		}
		return len(v.Fields) == 0
	case *ast.DotVariant:
		return true
	case *ast.Call:
		for _, a := range v.Args {
			if c.holdsSubtypeLiteral(a) {
				return true
			}
		}
	}
	return false
}

// subtypeInType reports whether ty is a distinct subtype or holds one
// at any depth.
func subtypeInType(ty Type) bool {
	return typeHolds(ty, func(t Type) bool {
		d, ok := t.(*DistinctType)
		return ok && d.Subtype
	})
}

// checkCollectionSubtypeLit checks n, a list, vector, set, map, tuple or
// range literal the checker typed as ty, when ty is a distinct subtype or
// a `type` with a rule in its chain, which the literal builds: `[1, 2]`
// where a NonEmptyList or a `type Ids NonEmptyList<Int>` is expected, and
// the named `Ids[1, 2]` (checkLiteralRule). ty is the answer either way.
func (c *checker) checkCollectionSubtypeLit(n ast.Node, ty Type) Type {
	dt := subtypeOf(ty)
	if dt == nil {
		dt = checkedDistinctOf(ty)
	}
	if dt != nil {
		c.checkLiteralRule(n, dt, c.nonLiteralPart(n), nil)
	}
	return ty
}

// checkLiteralRule checks n, a literal of dt made of parts: a list,
// vector, set, map, tuple or range literal the checker typed as dt, a
// subtype or a `type` with a rule in its chain, or the call that builds a
// type over a tuple from the tuple's elements, `Asc(1, 2)`. bad is its
// first part that is no literal (nonLiteralPart), nil when every part is
// one. own is the record the new one replaces (recordSubtypeChecks), nil
// for none.
//
// A literal whose every element, key, value and endpoint is a literal,
// through nested collection and tuple literals, is recorded for the
// compile-time check of its rules, as a validated struct's literal is. A
// literal of NonEmptyList, NonEmptyVector, NonEmptyMap or NonEmptySet, or
// of a `type` over one that adds no rule, that holds something by its
// shape (literalHoldsSomething) needs no literal parts: its shape proves
// the rule. Any other is an error naming `option_from`, since its rules would
// have to run when the program does.
func (c *checker) checkLiteralRule(n ast.Node, dt *DistinctType, bad ast.Node, own *SubtypeLiteral) {
	if line, _ := startOf(n); IsSynthesizedLine(line) {
		return
	}
	if bad == nil {
		c.recordSubtypeChecks(n, dt, literalChecks(dt), own)
		return
	}
	// The one rule a `type` over a subtype with no rule of its own has to
	// keep is that subtype's.
	holds := dt
	if !dt.Subtype && dt.Rule == "" {
		holds = subtypeOf(DistinctInner(dt))
	}
	if isStdNonEmptyCollection(holds) {
		if c.literalHoldsSomething(n) {
			// `[a, b]` as a NonEmptyList: the literal's shape proves
			// the rule, whatever its elements are.
			return
		}
		// Only spreads, none of which holds something: `[..xs]`.
		line, col := startOf(n)
		c.report(TypeError{Line: line, Col: col, Message: fmt.Sprintf(
			"`%s` may be empty, and a %s holds something: none of its spreads holds something, and it writes no element",
			RenderLiteral(n), holds.Name)}.WithHint(fmt.Sprintf(
			"write an element beside the spread, spread a %s, or check the value with `%s.option_from(...)`, an `Option<%s>`",
			holds.Name, dt.Name, formatTypeForError(dt))))
		return
	}
	parts, part := "elements", RenderLiteral(bad)
	switch v := ungroupExpr(n).(type) {
	case *ast.RangeLit:
		parts = "endpoints"
	case *ast.StructLit:
		// The field whose value holds the part, as a validated struct's
		// literal names it (checkStructSubtypeLit).
		parts = "fields"
		for _, f := range v.Fields {
			if c.nonLiteralPart(f.Value) != nil {
				part = f.Name
				break
			}
		}
	}
	checks := "which checks `" + dt.Rule + "`"
	switch {
	case dt.Rule != "":
	case dt.Subtype:
		checks = "which is `Some` " + optionFromSomeWhen(dt)
	default:
		checks = "which checks the rules of " + formatTypeForError(DistinctInner(dt))
	}
	line, col := startOf(bad)
	e := TypeError{Line: line, Col: col, Message: fmt.Sprintf(
		"%s is %s: a literal of it is checked when the program is compiled, so each of its %s is a literal, and `%s` is not",
		dt.Name, checkedKindText(dt), parts, part)}.WithHint(fmt.Sprintf(
		"build %s %s from values known only when the program runs with `%s.option_from(...)`, an `Option<%s>`, %s",
		ArticleFor(dt.Name), dt.Name, dt.Name, formatTypeForError(dt), checks))
	if dt.Subtype && !dt.Intersection {
		e = e.WithHint(subtypePatternHint(dt, "a value"))
	}
	c.reportNoLiteral(bad, e)
}

// subtypePatternHint is the help that names the pattern which tests what,
// "it" or "a value", against the rules of the subtype dt (spec §4
// *Subtype patterns*).
func subtypePatternHint(dt *DistinctType, what string) string {
	return fmt.Sprintf("or test %s with the pattern `%s(name)`: in a `case` arm, as `if %s(name) = value`, or as `value is %s(_)`", what, dt.Name, dt.Name, dt.Name)
}

// reportNoLiteral reports e, which says that part, a part of a literal the
// compiler checks, is no literal, unless an error stands at part already:
// at its own position or where it starts, which is where a call form's
// refusal of it stands (callFormRefusal). The call form of a type with a
// rule reports its own computed argument (checkedCtorArg, subtypeCtorArg),
// and the literal that call is a part of finds the same part
// (nonLiteralPart): `[Small(n)]` where a subtype of `List<Small>` is
// expected is Small's one error at `n`.
func (c *checker) reportNoLiteral(part ast.Node, e TypeError) {
	line, col := startOf(part)
	start := TypeError{Line: line, Col: col}.Spanning(part)
	for _, prior := range c.errors {
		if prior.Line == line && prior.Col == col || prior.Line == start.Line && prior.Col == start.Col {
			return
		}
	}
	c.report(e)
}

// firstNonLiteralPart is the first of parts, or the first part of one of
// them, that is no literal a subtype position checks (nonLiteralPart), or
// nil when every one is.
func (c *checker) firstNonLiteralPart(parts []ast.Node) ast.Node {
	for _, part := range parts {
		if bad := c.nonLiteralPart(part); bad != nil {
			return bad
		}
	}
	return nil
}

// stdNonEmptySubtypes are the std subtypes whose only rule is that the
// value holds something, by declaring file and name: a collection's
// (true) and the String's (false).
var stdNonEmptySubtypes = map[[2]string]bool{
	{"std/lists", "NonEmptyList"}:     true,
	{"std/vectors", "NonEmptyVector"}: true,
	{"std/maps", "NonEmptyMap"}:       true,
	{"std/sets", "NonEmptySet"}:       true,
	{"std/strings", "NonEmptyString"}: false,
}

// isStdNonEmpty reports whether dt is one of stdNonEmptySubtypes, at any
// type arguments. A subtype declared over one of them is not: its own
// rule says more.
func isStdNonEmpty(dt *DistinctType) bool {
	if dt == nil || !dt.Subtype || dt.Intersection {
		return false
	}
	_, ok := stdNonEmptySubtypes[[2]string{dt.Origin, dt.Name}]
	return ok
}

// isStdNonEmptyCollection reports whether dt is NonEmptyList,
// NonEmptyVector, NonEmptyMap or NonEmptySet, at any type arguments.
func isStdNonEmptyCollection(dt *DistinctType) bool {
	return isStdNonEmpty(dt) && stdNonEmptySubtypes[[2]string{dt.Origin, dt.Name}]
}

// nonEmptyByType reports whether a value of t holds something because of
// its type: t is a std non-empty subtype of a List, Vector, Map, Set or
// String, or a subtype below one.
func nonEmptyByType(t Type) bool {
	for _, s := range subtypeChain(t) {
		if isStdNonEmpty(subtypeOf(s)) {
			return true
		}
	}
	return false
}

// holdsSomething reports whether the value of n, a checked expression,
// holds at least one element or character (spec §4 *Literals and
// `option_from`*): its type is non-empty (nonEmptyByType), it is a
// literal that holds something (literalHoldsSomething), a read of a
// binding whose value proved it (bindRange), or a block whose last
// expression, or an `if` or `case` whose every branch that finishes,
// holds something. A binding with no type written and a `once` keep what
// this answers of their values, a literal's spreads are judged by it, and
// so is the argument of a length or size (callRange).
func (c *checker) holdsSomething(n ast.Node) bool {
	if c.fa == nil || n == nil {
		return false
	}
	g := ungroupExpr(n)
	if nonEmptyByType(c.fa.ExprTypes[n]) || nonEmptyByType(c.fa.ExprTypes[g]) {
		return true
	}
	switch v := g.(type) {
	case *ast.ListLit, *ast.MapLit, *ast.StringLit, *ast.StringInterp:
		return c.literalHoldsSomething(g)
	case *ast.Ident:
		sym := c.fa.References[Pos{Line: v.Line, Col: v.Col}]
		return sym != nil && c.symRanges[sym].nonEmpty
	case *ast.Block:
		return c.holdsSomething(tailExpr(v))
	}
	branches, ok := valueBranches(g)
	if !ok {
		return false
	}
	finishing, ok := c.finishingBranches(branches)
	if !ok || len(finishing) == 0 {
		return false
	}
	for _, b := range finishing {
		if !c.holdsSomething(b) {
			return false
		}
	}
	return true
}

// literalHoldsSomething reports whether the list, vector, set, map or
// string literal n, already checked, holds at least one element or
// character whatever its parts are. A collection literal does when it
// writes an element or an entry, or spreads a value that holds something
// (holdsSomething): `[..xs]` with xs a List parameter may be empty;
// `[..xs, y]`, and `[..ys]` with ys a NonEmptyList or bound to `["a"]`,
// are not. A string literal does when it writes any text, whatever its
// `${...}` parts are: `"a"` and `"a${x}"` hold something, and `""` and
// `"${x}"` may be empty.
func (c *checker) literalHoldsSomething(n ast.Node) bool {
	var spreads []ast.Spread
	switch v := ungroupExpr(n).(type) {
	case *ast.StringLit:
		return v.Value != ""
	case *ast.StringInterp:
		for _, part := range v.Parts {
			if text, ok := part.(ast.StringText); ok && text.Value != "" {
				return true
			}
		}
		return false
	case *ast.ListLit:
		if len(v.Items) > 0 {
			return true
		}
		spreads = v.Spreads
	case *ast.MapLit:
		if len(v.Entries) > 0 {
			return true
		}
		spreads = v.Spreads
	default:
		return false
	}
	for _, sp := range spreads {
		if c.holdsSomething(sp.Head) {
			return true
		}
	}
	return false
}

// nonLiteralPart is the first part of n that is no literal, or nil when n
// is a literal: the one rule for what the compiler can check when it
// builds the program. A literal is a number, string, codepoint, Bool or
// typed literal (subtypeLiteral); a list, vector, set, map, tuple or range
// literal, named or not, whose every element, key, value and endpoint is a
// literal; a struct literal, named or not, whose every field is a literal;
// a variant of an enum, called on literals when it has a payload (`.Red`,
// `Shape.Circle(1.0)`, `Some(1)`); and the call form of a `type` or a
// subtype on literals, which over a tuple is its named literal
// (`UserId(5)`, `Ids([1, 2])`, `Pair(1, "x")`). Each holds at any depth. A
// spread is never a literal, so a struct update is none; a punned field,
// `{x:}`, reads a binding; an endpoint a range leaves out (`1..`) is no
// part; and the empty map of a named type, `Kvs{}`, has none.
//
// Every position reads it: the literal where a subtype or a `type` with a
// rule is expected and its elements (checkCollectionSubtypeLit), the
// arguments of a call form (checkedCtorArg, checkTupleDistinctArgs,
// writesBaseLiteral) and a validated struct's fields
// (checkStructSubtypeLit).
func (c *checker) nonLiteralPart(n ast.Node) ast.Node {
	if subtypeLiteral(n) {
		return nil
	}
	switch v := ungroupExpr(n).(type) {
	case *ast.Call:
		if _, variant := c.namesVariant(v.Func); variant || c.calleeDistinct(v.Func) != nil {
			return c.firstNonLiteralPart(v.Args)
		}
	case *ast.ListLit:
		if len(v.Spreads) > 0 {
			return v.Spreads[0].Head
		}
		return c.firstNonLiteralPart(v.Items)
	case *ast.TupleLit:
		return c.firstNonLiteralPart(v.Items)
	case *ast.RangeLit:
		for _, end := range []ast.Node{v.Start, v.End} {
			if end == nil {
				continue
			}
			if bad := c.nonLiteralPart(end); bad != nil {
				return bad
			}
		}
		return nil
	case *ast.MapLit:
		if len(v.Spreads) > 0 {
			return v.Spreads[0].Head
		}
		for _, e := range v.Entries {
			if bad := c.nonLiteralPart(e.Key); bad != nil {
				return bad
			}
			if bad := c.nonLiteralPart(e.Value); bad != nil {
				return bad
			}
		}
		return nil
	case *ast.StructLit:
		// `Kvs{}`, the empty map of a type over one, has no part.
		if v.Spread != nil {
			return v.Spread
		}
		if len(v.Positional) > 0 {
			return n
		}
		for _, f := range v.Fields {
			if bad := c.nonLiteralPart(f.Value); bad != nil {
				return bad
			}
		}
		return nil
	case *ast.DotVariant, *ast.TypeIdent, *ast.FieldAccess:
		if _, variant := c.namesVariant(v); variant {
			return nil
		}
	}
	return n
}

// checkStructSubtypeLit checks a literal of the validated struct st:
// one whose every field is written as a literal is recorded for the
// compile-time check of its rule; any other is an error naming `option_from`,
// as is a patch, whose result could break the rule.
func (c *checker) checkStructSubtypeLit(lit *ast.StructLit, st *StructType, patch bool) {
	if IsSynthesizedLine(lit.Line) {
		return
	}
	if name, _ := c.opaqueOutside(st); name != "" {
		// The literal, the call form and the patch are refused as the
		// opaque struct's own (refuseOpaqueConstruction), which ends the
		// form's check and drops every error below (endRefused). What the
		// refusal does not undo is the record at the end: a literal of
		// literals would be recorded for the rule of a struct the form does
		// not build. So nothing is recorded.
		return
	}
	hint := fmt.Sprintf("build a %s from values known only when the program runs with `%s.option_from({...})`, an `Option<%s>`, which checks `%s`",
		st.Name, st.Name, st.Name, st.Rule)
	if patch {
		c.report(TypeError{Line: lit.Line, Col: lit.Col, Message: fmt.Sprintf(
			"a patch of the validated struct %s could break its rule `%s`", st.Name, st.Rule)}.WithHint(hint))
		return
	}
	written := map[string]bool{}
	for _, f := range lit.Fields {
		written[f.Name] = true
		if bad := c.nonLiteralPart(f.Value); bad != nil {
			line, col := startOf(f.Value)
			c.reportNoLiteral(bad, TypeError{Line: line, Col: col, Message: fmt.Sprintf(
				"%s is a validated struct: a literal of it is checked when the program is compiled, so each field is a literal, and `%s` is not", st.Name, f.Name)}.WithHint(hint))
			return
		}
	}
	for _, f := range st.Fields {
		if !written[f.Name] {
			if !f.HasDefault {
				// The struct's own check reported the field missing
				// (MissingFieldCode), and that is the one error for it.
				return
			}
			c.report(TypeError{Line: lit.Line, Col: lit.Col, Message: fmt.Sprintf(
				"%s is a validated struct: a literal of it writes every field, so its rule can be checked when the program is compiled; `%s` is missing", st.Name, f.Name)}.WithHint(hint))
			return
		}
	}
	c.recordSubtypeLiteral(lit, st)
}

// validatedStructNeedsLiteral is the error for arg, a record computed when
// the program runs, given to the call form of the validated struct st,
// which label spells: the struct's name, or `Enum.Name` through an enum
// that embeds it, on arg's extent (callFormRefusal). The help names the
// function that checks a record.
func validatedStructNeedsLiteral(arg ast.Node, st *StructType, label string) TypeError {
	return errAt(arg, fmt.Sprintf(
		"%s(...) takes a literal: %s is a validated struct, and a record computed when the program runs may not satisfy its rule", label, st.Name)).WithHint(fmt.Sprintf(
		"check the record with `%s.option_from(...)`, which is `Some` when it satisfies `%s` and `None` when not", st.Name, st.Rule))
}

// checkIntersections reports each `A and B` the file writes whose members
// are subtypes and interfaces, `NonNegativeInt and Display`, where the
// subtypes' base does not implement an interface among them: no value is
// both. The intersection of the subtypes is the type (type_resolver.go),
// so the check is here, where impls are known.
func (c *checker) checkIntersections(nodes []ast.Node) {
	for _, n := range nodes {
		if IsSynthesizedLine(n.LineNum()) {
			continue
		}
		ast.Inspect(n, func(node ast.Node) bool {
			if gt, ok := node.(*ast.GenericType); ok {
				c.checkAliasBounds(gt)
				return true
			}
			conj, ok := node.(*ast.ConjunctionType)
			if !ok {
				return true
			}
			var base Type
			var first Type
			for _, m := range conj.Members {
				t, err := ResolveTypeExpr(m, c.reg, nil, nil)
				if err == nil && subtypeOf(t) != nil {
					base, first = SubtypeBase(t), t
					break
				}
			}
			if base == nil || ContainsTypeParam(base) {
				return false
			}
			for _, m := range conj.Members {
				t, err := ResolveTypeExpr(m, c.reg, nil, nil)
				if err != nil {
					continue
				}
				for _, iface := range InterfaceMembers(t) {
					line, col := typeExprPos(m, conj.Line, conj.Col)
					if !c.typeImplementsInterface(base, iface.Name, iface.Origin, Recording{Pos: Pos{Line: line, Col: col}, Kind: RecordingKindCallSite}) {
						shown := c.shownInterfaceFor(base, iface, false)
						c.report(TypeError{Line: line, Col: col, Message: fmt.Sprintf(
							"no value is both %s and %s: %s is %s %s, and %s does not implement %s",
							formatTypeForError(first), shown, formatTypeForError(first),
							ArticleFor(formatTypeForError(base)), formatTypeForError(base), formatTypeForError(base), shown)})
					}
				}
			}
			return false
		})
	}
}

// checkAliasBounds reports a use of a generic typealias, `Sortable<Circle>`
// with `typealias Sortable<T> List<T> where T: Comparable`, whose type
// argument does not meet the alias's bound.
func (c *checker) checkAliasBounds(gt *ast.GenericType) {
	at, ok := c.reg.Lookup(gt.Name).(*AliasTemplate)
	if !ok || len(gt.Params) != len(at.Params) {
		return
	}
	for i, p := range at.Params {
		if len(p.Bounds) == 0 {
			continue
		}
		arg, err := ResolveTypeExpr(gt.Params[i], c.reg, nil, nil)
		if err != nil || ContainsTypeParam(arg) || containsTypeVar(arg) {
			continue
		}
		for _, b := range p.Bounds {
			line, col := typeExprPos(gt.Params[i], gt.Line, gt.Col)
			if !c.typeImplementsInterface(arg, b.Name, b.Origin, Recording{Pos: Pos{Line: line, Col: col}, Kind: RecordingKindGenericBoundCheck}) {
				shown := c.shownInterfaceFor(arg, b, false)
				c.report(TypeError{Line: line, Col: col, Message: fmt.Sprintf(
					"%s does not implement %s (required by `where %s: %s` on typealias %s)", arg, shown, p.Name_, shown, at.Name)}.WithHint(
					c.boundHelp(arg, b)))
			}
		}
	}
}

// reportSuppliedOptionFrom reports a hand-written `impl OptionFrom<Base> for T`
// where T is a `type` with a rule in its chain over Base: T has that impl
// because of its rule, as every distinct type satisfies `Distinct<T>`, so
// it cannot be written. An impl from another source type is the program's.
// It answers whether it reported.
func (c *checker) reportSuppliedOptionFrom(n *ast.ImplBlock) bool {
	gt, ok := n.Interface.(*ast.GenericType)
	if !ok || len(gt.Params) != 1 {
		return false
	}
	recv, err := ResolveTypeExpr(n.Receiver, c.reg, nil, nil)
	if err != nil {
		return false
	}
	checked := checkedDistinctOf(recv)
	if checked == nil {
		return false
	}
	src, err := ResolveTypeExpr(gt.Params[0], c.reg, nil, nil)
	if err != nil {
		return false
	}
	base := subtypeBaseOf(checked)
	if !TypesIdentical(src, base) {
		return false
	}
	c.report(TypeError{Line: n.Line, Col: n.Col, Message: fmt.Sprintf(
		"`OptionFrom<%s>` for %s is supplied by its rule and cannot be implemented; every `type` with a rule over %s satisfies `OptionFrom<%s>` automatically — remove this `impl OptionFrom<%s> for %s`",
		formatTypeForError(base), checked.Name, formatTypeForError(base), formatTypeForError(base), formatTypeForError(base), checked.Name)})
	return true
}
