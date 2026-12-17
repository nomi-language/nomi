package analysis

import (
	"fmt"
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
)

// ElabViolation is one place where a checked file does not hand the IR
// builder a fact it needs, and the builder derives the fact itself or
// declines (VerifyElaboration).
type ElabViolation struct {
	Node ast.Node
	Line int
	Col  int
	// Construct is "call", "expr" or "implicit", with "derived " before it
	// for a node on a derive-synthesis line.
	Construct string
	// Category is a short fixed phrase, such as "call: generic callee, type
	// argument open"; the census groups by it.
	Category string
	// Text names the callee or the expression and what is wrong with it.
	Text string
}

func (v ElabViolation) String() string {
	return fmt.Sprintf("%d:%d: %s: %s", v.Line, v.Col, v.Category, v.Text)
}

// VerifyElaboration checks that the checker finished elaborating the file
// fa analyzed, whose top-level declarations are nodes, and returns every
// place it did not. It reads only what the checker recorded (ExprTypes,
// TypeExprTypes, ExpectedTypes, References and each reference's CallType and
// DispatchImpl, Calls, Operators, CallDefaults, HoleDisplays,
// UnwrapFailures, TypedLiterals, Coercions, IterViews, Conversions, the `try`
// markers) and changes nothing.
// vmhost's TestElaborationGate fails on its call and expression categories,
// in derived bodies too (the analysis package doc, "Elaboration").
//
// The invariant, for a file the checker accepted:
//
//   - Every call has a recorded callee: References holds a symbol at the
//     callee's name (the field of `T.f`, past the dot of `.V(x)`), or the
//     callee is a value expression with a closed function type. When the
//     callee's declared type mentions type parameters other than the
//     enclosing declaration's own, the callee is generic, and the call's
//     reference carries its instantiated signature (CallType). The type
//     arguments are read off that signature by matching it against the
//     declaration (matchTypeParams); each must be found, and closed. An
//     interface method is generic over its self: the call's reference
//     names the impl it reaches (DispatchImpl) or carries the signature at
//     the receiver (CallType), unless the receiver is a type parameter or
//     an interface value, which the running program dispatches.
//   - Every value expression (the positions UnresolvedExprs counts) has a
//     recorded type, and the type is closed. A call's named callee is not
//     held to this: its type is its declaration's, and the call's record
//     is its instance. Every struct, enum, distinct type and interface in
//     that type and in the type the position expects names its
//     declaration (an Origin other than OriginUnresolved), so the builder
//     finds the declaration by identity, never by the type's name.
//   - The implicit operations the builder performs on the checker's
//     decision are recorded: an operator over a value that is not a
//     primitive has the record of what it means (Operators: an impl, a
//     comparison by shape, a dispatch on two interface values, or a type
//     parameter's bound), each `try` and `must` has its marker, each call has
//     the record of what fills each of its callee's parameters, every
//     written argument placed and every parameter filled (Calls), and a
//     call that leaves defaulted parameters out has the record of what fills
//     them (CallDefaults; a pipe stage's subject fills a slot), each
//     interpolation hole has the record of how its value renders
//     (HoleDisplays), as does the error of a `must` over a Result
//     (UnwrapFailures) and of a fixed typed literal whose handler can fail
//     (TypedLiteral.Failure), and an expression of a concrete type checked against
//     an interface type has the record of the interface value it becomes
//     (Coercions), unless it is the receiver of a call of an interface
//     function. A source checked against an `Iter<T>` position, which the
//     callee receives as a view over the source, has the record of the
//     view (IterViews). An expression whose type converts to the expected
//     one below its top has the record of the conversion, each part that
//     enters an interface at a closed type (Conversions). Every impl block
//     has the record of the interface it implements, and one of a generic
//     interface of the type arguments it implements (ImplBlocks,
//     ImplBlockTypeArgs), and each of its functions with type parameters
//     of its own has the record of which stands for each of the interface
//     function's (ImplFuncTypeParams). A call of an
//     interface function the checker selected no impl for, with a
//     recorded signature, has the record of the interface instance it
//     goes through (Symbol.CallInterface).
//   - Every type expression in the file's declarations and bodies has
//     the record of the type it resolves to, or of none
//     (TypeExprTypes), apart from the heads checkTypeRecords names.
//   - Every pattern has the record of the type it matches (PatternTypes)
//     and of whether it matches every value of that type
//     (IrrefutablePatterns), every pattern that names a variant has the
//     variant's (PatternVariants), every pattern whose head names a
//     subtype has the record of it and of whether the pattern tests its
//     rules (SubtypePatterns), and every binding with an `else` has
//     the record of what its `else` may fall back to (BindingFallbacks).
//   - Every enum and distinct type declaration has the type the checker
//     built for it, an enum's with each of its variants (DeclaredType),
//     which says whether a payload or an inner type is written as its
//     parts.
//
// Closed means: no unsolved inference variable anywhere in the type, at
// any depth, and no type parameter other than the enclosing declaration's
// own (the parameters of the `fn`, impl method, interface default or
// nested `fn` whose body holds the node, and of any declaration around
// it), compared by identity as the checker compares them
// (containsForeignTypeParam). An enclosing declaration's own parameter is
// rigid: monomorphization substitutes it, so it is an answer, not a hole.
//
// The language permits an unsolved variable where no value of its type is
// ever made (undetermined.go: `[]`'s element, `Ok(1)`'s error type), and
// the checker accepts such a program and closes the variable for lowering
// (closed_vars.go, TypeVar.Closed). A closed variable is its closed type
// here. One left without a closed type is open, reported under its own
// categories ("nested unsolved variable"), apart from a variable that is
// the value's whole type or a function's parameter or result, which has no
// representation at all (UnresolvedExprs's rule).
//
// A type parameter that is not the enclosing declaration's by identity but
// has the name of one is reported apart too ("foreign type parameter named
// like an own one"): it is either a callee's parameter leaking into the
// caller, or the checker made a second pointer for the caller's own, and
// either way the builder resolves it by spelling.
//
// Nodes on derive-synthesis lines (derived impls, and the functions a
// `phrase` or `noun` expands into) are held to the same invariant, since the
// checker records them as it records written code, and are reported with
// Construct "derived ..." and the declaration around them, having no source
// position.
func VerifyElaboration(fa *FileAnalysis, nodes []ast.Node) []ElabViolation {
	vs, _ := VerifyElaborationCounting(fa, nodes)
	return vs
}

// ElabCounts is how much VerifyElaboration looked at: the denominators of a
// census. Nodes on derive-synthesis lines are counted apart.
type ElabCounts struct {
	// GenericCalls counts the calls of a generic function, method or
	// variant and of an interface method, which is generic over its self.
	Exprs, Calls, GenericCalls                      int
	DerivedExprs, DerivedCalls, DerivedGenericCalls int
}

// VerifyElaborationCounting is VerifyElaboration that also counts the
// value expressions, calls and generic calls it checked.
func VerifyElaborationCounting(fa *FileAnalysis, nodes []ast.Node) ([]ElabViolation, ElabCounts) {
	blockDebug := blockDebugImpls(fa, nodes)
	nodes = append(slices.Clone(nodes), blockDebug...)
	v := &elabVerifier{fa: fa, scopes: map[ast.Node]map[*TypeParam_]bool{}, names: map[ast.Node]map[string]bool{}, callees: map[ast.Node]bool{}, labels: map[ast.Node]string{}, blockDebug: map[*ast.ImplBlock]bool{}}
	for _, n := range blockDebug {
		if ib, ok := n.(*ast.ImplBlock); ok {
			v.blockDebug[ib] = true
		}
	}
	v.receivers = coercionReceivers(fa, nodes)
	for _, top := range nodes {
		v.assignScopes(top, nil, nil, "")
	}
	w := &unresolvedWalk{
		fa: fa, skip: map[ast.Node]bool{}, notValue: map[ast.Node]bool{},
		stage: map[ast.Node]bool{}, where: map[ast.Node]string{},
		synthesized: true,
	}
	w.each = v.visit
	v.stage = w.stage
	for _, top := range nodes {
		ast.Inspect(top, w.visit)
	}
	for _, top := range nodes {
		if ib, ok := top.(*ast.ImplBlock); ok {
			v.checkImplBlockArgs(ib)
			v.checkImplFuncTypeParams(ib)
		}
	}
	for _, top := range nodes {
		v.checkTypeRecords(top)
		if ef, ok := top.(*ast.ExternFunc); ok && !IsStdlibKey(fa.Origin) {
			if _, recorded := fa.HostJSONForms[ef]; !recorded {
				v.report(ef, "implicit", ElabHostJSONFormUnrecorded, ef.Name)
			}
		}
	}
	return v.out, v.counts
}

// ElabHostJSONFormUnrecorded is the category of a project's top-level
// `host fn` with no record of whether its signature crosses as JSON
// (FileAnalysis.HostJSONForms), which the IR builder reads to give a host
// that answers in JSON the conversions of its arguments and result.
const ElabHostJSONFormUnrecorded = "implicit: host function's JSON form not recorded"

// checkTypeRecords reports each type expression at or below n with no
// recorded type (TypeExprTypes), and each pattern with no record of the
// type it matches or the variant it names (checkPattern). The type
// expressions exempt are the positions whose meaning is recorded elsewhere
// or is no type:
//
//   - the head of a literal or a pattern (a TypeName, an EnumPattern's
//     Variant) and a DotVariantType
//     anywhere: it names a variant or the type the literal builds, which
//     the literal's ExprTypes and the pattern's PatternTypes record;
//   - a decorator's arguments: a derive is lowered to the impl block it
//     writes, whose header is checked;
//   - an impl item's ImplIface, which is its block's Interface node.
//
// A type expression that did not resolve is recorded with no type, so
// it passes.
func (v *elabVerifier) checkTypeRecords(n ast.Node) {
	switch d := n.(type) {
	case *ast.Decorator, *ast.DotVariantType:
		return
	case ast.TypeExpr:
		if _, recorded := v.fa.TypeExprTypes[d]; !recorded {
			v.report(n, "implicit", ElabTypeExprUnrecorded, fmt.Sprintf("%T %s", d, d.TypeString()))
		}
	}
	if cs, isCase := n.(*ast.Case); isCase && cs.Value == nil {
		// A `case` with no subject tests conditions: its last arm's `_`
		// matches no value.
		for _, b := range cs.Branches {
			if w, isWild := b.Pattern.(*ast.WildcardPattern); isWild {
				if v.otherwise == nil {
					v.otherwise = map[*ast.WildcardPattern]bool{}
				}
				v.otherwise[w] = true
			}
		}
	}
	v.checkPattern(n)
	v.checkDeclaredType(n)
	if pb, isBinding := n.(*ast.PatternBinding); isBinding && pb.Else != nil {
		if _, recorded := v.fa.BindingFallback(pb); !recorded {
			v.report(n, "implicit", ElabBindingFallbackUnrecorded, "PatternBinding")
		}
	}
	head := exemptHead(n)
	ast.Children(n, func(c ast.Node) {
		if c != head {
			v.checkTypeRecords(c)
		}
	})
}

// checkPattern reports n, when it is a pattern, that has no record of the
// type it matches (PatternTypes) or of whether it always matches
// (IrrefutablePatterns), or that names a variant of the enum it matches and has
// no record of which (PatternVariants), or whose head names a subtype and
// has no record of it (SubtypePatterns): a `Name(...)` pattern over an enum,
// or a subtype of one, names a variant or a subtype of the enum, over a
// distinct type it names that type or a subtype of it, and over any other
// type it names a subtype. A
// literal pattern is a value of its own type and is not held here; `Unit`
// and `self(n)`, which name no variant, need only their type.
func (v *elabVerifier) checkPattern(n ast.Node) {
	var head ast.TypeExpr
	switch p := n.(type) {
	case *ast.WildcardPattern:
		if v.otherwise[p] {
			return
		}
	case *ast.IdentPattern, *ast.AsPattern, *ast.OrPattern, *ast.TuplePattern:
	case *ast.EnumPattern:
		if _, isSelf := p.Variant.(*ast.SelfType); !isSelf && !IsUnitPattern(p) {
			head = p.Variant
		}
	case *ast.StructPattern:
		head = p.TypeName
	case *ast.ListPattern:
		head = p.TypeName
	case *ast.MapPattern:
		head = p.TypeName
	default:
		return
	}
	t, typed := v.fa.PatternTypes[n]
	if !typed {
		v.report(n, "implicit", ElabPatternUnrecorded, fmt.Sprintf("%T", n))
		return
	}
	if _, recorded := v.fa.PatternIrrefutable(n); !recorded {
		v.report(n, "implicit", ElabPatternIrrefutableUnrecorded, fmt.Sprintf("%T", n))
	}
	if head == nil {
		return
	}
	// What the pattern takes apart: a value of a subtype is its base's.
	base := resolveTypeVar(SubtypeBase(t))
	_, subtype := v.fa.SubtypePattern(n)
	if _, named := n.(*ast.EnumPattern); named && !subtype {
		switch base.(type) {
		case *EnumType, *InterfaceType, *DistinctType:
		default:
			subtype = true
			v.report(n, "implicit", ElabPatternSubtypeUnrecorded, fmt.Sprintf("%T %s", n, head.TypeString()))
		}
	}
	if _, isEnum := base.(*EnumType); isEnum && !subtype {
		if _, named := v.fa.PatternVariants[head]; !named {
			v.report(n, "implicit", ElabPatternVariantUnrecorded, fmt.Sprintf("%T %s", n, head.TypeString()))
		}
	}
}

// checkDeclaredType reports n, when it is an enum or a distinct type's
// declaration, that has no type the checker built for it
// (FileAnalysis.DeclaredType), or an enum's with a variant the type does
// not hold: the builder reads from that type whether a payload or an
// inner type is written as its parts (VariantDef.WrittenAsParts,
// DistinctType.WrittenAsParts).
func (v *elabVerifier) checkDeclaredType(n ast.Node) {
	switch d := n.(type) {
	case *ast.EnumDef:
		et, ok := v.fa.DeclaredType(d).(*EnumType)
		if !ok {
			v.report(n, "implicit", ElabDeclaredTypeUnrecorded, "enum "+d.Name)
			return
		}
		for _, dv := range d.Variants {
			if findVariant(et, dv.Name) == nil {
				v.report(n, "implicit", ElabDeclaredTypeUnrecorded, "enum "+d.Name+" variant "+dv.Name)
			}
		}
	case *ast.TypeDef:
		if _, ok := v.fa.DeclaredType(d).(*DistinctType); !ok {
			v.report(n, "implicit", ElabDeclaredTypeUnrecorded, "type "+d.Name)
		}
	}
}

// ElabDeclaredTypeUnrecorded is the category of an enum or a distinct
// type's declaration with no type the checker built for it, or an enum's
// variant that type does not hold (FileAnalysis.DeclaredType).
const ElabDeclaredTypeUnrecorded = "implicit: declared type not recorded"

// exemptHead is n's head, when n is a literal or a pattern that names
// one, or an impl item's interface, its block's node; else nil.
func exemptHead(n ast.Node) ast.Node {
	var head ast.TypeExpr
	switch d := n.(type) {
	case *ast.StructLit:
		head = d.TypeName
	case *ast.ListLit:
		head = d.TypeName
	case *ast.MapLit:
		head = d.TypeName
	case *ast.StructPattern:
		head = d.TypeName
	case *ast.ListPattern:
		head = d.TypeName
	case *ast.MapPattern:
		head = d.TypeName
	case *ast.EnumPattern:
		head = d.Variant
	case *ast.FuncDef:
		head = d.ImplIface
	case *ast.ExternFunc:
		head = d.ImplIface
	}
	if head == nil {
		return nil
	}
	return head
}

// ElabTypeExprUnrecorded is the category of a type expression with no
// record of the type it resolves to (FileAnalysis.TypeExprTypes).
const ElabTypeExprUnrecorded = "implicit: type expression's type not recorded"

// ElabPatternUnrecorded is the category of a pattern with no record of the
// type it matches (FileAnalysis.PatternTypes), and
// ElabPatternVariantUnrecorded of a pattern naming a variant with no
// record of which (FileAnalysis.PatternVariants).
const (
	ElabPatternUnrecorded        = "implicit: pattern's type not recorded"
	ElabPatternVariantUnrecorded = "implicit: pattern's variant not recorded"
	// ElabPatternSubtypeUnrecorded is the category of a pattern whose head
	// can only name a subtype, with no record of the subtype and of
	// whether the pattern tests its rules (FileAnalysis.SubtypePatterns).
	ElabPatternSubtypeUnrecorded = "implicit: pattern's subtype not recorded"
	// ElabPatternIrrefutableUnrecorded is the category of a pattern with a
	// type and no record of whether it always matches
	// (FileAnalysis.IrrefutablePatterns), and
	// ElabBindingFallbackUnrecorded of a binding with an `else` and no
	// record of what its `else` may fall back to
	// (FileAnalysis.BindingFallbacks).
	ElabPatternIrrefutableUnrecorded = "implicit: whether a pattern always matches not recorded"
	ElabBindingFallbackUnrecorded    = "implicit: binding's fallback not recorded"
)

// checkImplBlockArgs reports an interface impl block of the file's
// declarations with no record of the interface it implements
// (ImplBlockTypeArgs), and one of a generic interface with no record of
// the type arguments it implements. The universal Debug of a type
// declared in a body (FileBodies.BlockDebug) is std's Debug by
// construction and has no record.
func (v *elabVerifier) checkImplBlockArgs(ib *ast.ImplBlock) {
	if ib.Interface == nil || v.blockDebug[ib] {
		return
	}
	rec := ImplBlockTypeArgs(v.fa, ib)
	if rec == nil || rec.Interface == "" {
		v.report(ib, "implicit", ElabImplIfaceUnrecorded, "impl "+ib.Interface.TypeString())
		return
	}
	if headerWritesTypeArgs(ib.Interface) {
		return
	}
	iface := lookupInterfaceType(v.fa, nil, TypeExprBaseName(ib.Interface))
	if iface == nil || len(iface.TypeParamDefs) == 0 || len(rec.Args) == len(iface.TypeParamDefs) {
		return
	}
	v.report(ib, "implicit", ElabImplArgsUnrecorded, "impl "+ib.Interface.TypeString())
}

// checkImplFuncTypeParams reports each function of an interface's impl
// block ib that implements an interface function with type parameters of
// its own and has no record of which of its own stands for each of them
// (ImplFuncTypeParams).
func (v *elabVerifier) checkImplFuncTypeParams(ib *ast.ImplBlock) {
	if ib.Interface == nil || v.blockDebug[ib] {
		return
	}
	iface := lookupInterfaceType(v.fa, nil, TypeExprBaseName(ib.Interface))
	if iface == nil {
		return
	}
	for _, item := range ib.Items {
		fd, ok := item.(*ast.FuncDef)
		if !ok {
			continue
		}
		for i := range iface.Methods {
			if iface.Methods[i].Name != fd.Name || !ownTypeParams(iface, &iface.Methods[i]) {
				continue
			}
			if _, recorded := v.fa.ImplFuncTypeParams[fd]; !recorded {
				v.report(fd, "implicit", ElabImplFuncTypeParamsUnrecorded, "impl "+ib.Interface.TypeString()+" fn "+fd.Name)
			}
		}
	}
}

// ElabImplFuncTypeParamsUnrecorded is the category of an impl block's
// function with type parameters of its own and no record of the interface
// function's each stands for (FileAnalysis.ImplFuncTypeParams).
const ElabImplFuncTypeParamsUnrecorded = "implicit: impl function's type parameters not matched to the interface function's"

// ElabImplIfaceUnrecorded is the category of an interface impl block with
// no record of the interface it implements (FileAnalysis.ImplBlocks), and
// ElabImplArgsUnrecorded of one of a generic interface, its header writing
// no type arguments, with no record of the ones it implements.
const (
	ElabImplIfaceUnrecorded = "implicit: impl block's interface not recorded"
	ElabImplArgsUnrecorded  = "implicit: impl block's interface type arguments not recorded"
)

type elabVerifier struct {
	fa *FileAnalysis
	// blockDebug holds the universal Debug of each type declared in a body
	// (FileBodies.BlockDebug).
	blockDebug map[*ast.ImplBlock]bool
	// otherwise holds the `_` arm of each `case` with no subject, which
	// matches no value (checkPattern).
	otherwise map[*ast.WildcardPattern]bool
	// scopes is the enclosing declarations' own type parameters at each
	// node, by identity, and names the same by name.
	scopes map[ast.Node]map[*TypeParam_]bool
	names  map[ast.Node]map[string]bool
	// callees are the named callees of the calls visited: a callee's own
	// type is its declaration's, and the call's record is its instance.
	callees map[ast.Node]bool
	// labels names the declaration around each node ("impl Debug for
	// Point fn inspect"), which a report on a synthesized line, having no
	// source position, carries.
	labels map[ast.Node]string
	// stage marks the pipe stages the walk found: a stage's subject fills
	// the call's first slot.
	stage map[ast.Node]bool
	// receivers are the arguments calls of interface functions pass as
	// their receivers (coercionReceivers): checked against the interface,
	// and no coercion.
	receivers map[ast.Node]bool
	out       []ElabViolation
	counts    ElabCounts
}

// assignScopes records the type parameters in scope at n and below it.
func (v *elabVerifier) assignScopes(n ast.Node, scope map[*TypeParam_]bool, names map[string]bool, label string) {
	if n == nil {
		return
	}
	switch d := n.(type) {
	case *ast.ImplBlock:
		label = "impl "
		if d.Interface != nil {
			label += d.Interface.TypeString() + " for "
		}
		if d.Receiver != nil {
			label += d.Receiver.TypeString()
		}
	case *ast.FuncDef:
		label = strings.TrimSpace(label + " fn " + d.Name)
	case *ast.AttachedTest:
		// A `//!` test is a test of its own, checked outside the
		// declaration it is written on: none of the declaration's type
		// parameters is in scope there.
		scope, names = nil, nil
	}
	v.labels[n] = label
	if own := v.declParams(n); len(own) > 0 {
		next := map[*TypeParam_]bool{}
		nextNames := map[string]bool{}
		for p := range scope {
			next[p] = true
		}
		for name := range names {
			nextNames[name] = true
		}
		for _, p := range own {
			next[p] = true
			nextNames[p.Name_] = true
		}
		scope, names = next, nextNames
	}
	v.scopes[n] = scope
	v.names[n] = names
	ast.Children(n, func(c ast.Node) { v.assignScopes(c, scope, names, label) })
}

// declParams is the type parameters n declares, as the checker binds them
// while it checks n's body: a function's from its signature and its
// written `<...>` (declaredTypeParamsByName), an interface's own and its
// self parameter.
func (v *elabVerifier) declParams(n ast.Node) []*TypeParam_ {
	var out []*TypeParam_
	switch d := n.(type) {
	case *ast.FuncDef:
		sym := v.fa.Definitions[Pos{Line: d.Line, Col: d.Col}]
		if sym == nil {
			return nil
		}
		if ft, ok := sym.Type.(*FuncType); ok {
			for _, p := range collectTypeParamsByName(ft) {
				out = append(out, p)
			}
		}
	case *ast.ExternFunc:
		sym := v.fa.Definitions[Pos{Line: d.Line, Col: d.Col}]
		if sym == nil {
			return nil
		}
		if ft, ok := sym.Type.(*FuncType); ok {
			for _, p := range collectTypeParamsByName(ft) {
				out = append(out, p)
			}
		}
	case *ast.StructDef:
		if v.fa.ModuleScope != nil {
			if sym := v.fa.ModuleScope.Lookup(d.Name); sym != nil {
				if st, ok := sym.Type.(*StructType); ok {
					out = append(out, st.TypeParamDefs...)
				}
			}
		}
	case *ast.EnumDef:
		if v.fa.ModuleScope != nil {
			if sym := v.fa.ModuleScope.Lookup(d.Name); sym != nil {
				if et, ok := sym.Type.(*EnumType); ok {
					out = append(out, et.TypeParamDefs...)
				}
			}
		}
	case *ast.InterfaceDef:
		sym := v.fa.Definitions[Pos{Line: d.Line, Col: d.Col}]
		if sym == nil && v.fa.ModuleScope != nil {
			sym = v.fa.ModuleScope.Lookup(d.Name)
		}
		if sym == nil {
			return nil
		}
		if it, ok := sym.Type.(*InterfaceType); ok {
			out = append(out, it.TypeParamDefs...)
			if it.SelfParam != nil {
				out = append(out, it.SelfParam)
			}
			for _, m := range it.Methods {
				for _, p := range collectTypeParamsByName(&FuncType{Params: m.Params, Return: m.Return}) {
					out = append(out, p)
				}
			}
		}
	}
	return out
}

func (v *elabVerifier) report(n ast.Node, construct, category, text string) {
	line, col := nodePos(n)
	if IsSynthesizedLine(line) {
		construct = "derived " + construct
		text = v.labels[n] + ": " + text
	}
	v.out = append(v.out, ElabViolation{Node: n, Line: line, Col: col, Construct: construct, Category: category, Text: text})
}

// visit is called for every node the value walk reaches.
func (v *elabVerifier) visit(n ast.Node, value bool) {
	n = v.fa.AsTodo(n)
	if c, ok := n.(*ast.Call); ok {
		if _, named := calleeKey(c.Func); named {
			v.callees[c.Func] = true
		}
	}
	synth := IsSynthesizedLine(n.LineNum())
	if value && !v.callees[n] {
		if synth {
			v.counts.DerivedExprs++
		} else {
			v.counts.Exprs++
		}
		v.checkExpr(n)
	}
	if _, ok := n.(*ast.Call); ok {
		if synth {
			v.counts.DerivedCalls++
		} else {
			v.counts.Calls++
		}
	}
	switch n := n.(type) {
	case *ast.Call:
		v.checkCall(n)
	case *ast.Binary:
		v.checkOperator(n)
		if n.Op == "in" {
			v.checkMembership(n)
		}
	case *ast.Unary, *ast.Dbg:
		v.checkOperator(n)
	case *ast.ListLit:
		v.checkOwnTypeSpreads(n, n.Spreads)
	case *ast.MapLit:
		v.checkOwnTypeSpreads(n, n.Spreads)
	case *ast.TryOp:
		v.checkTryMarker(n, n.Line, n.Col, "`try`")
	case *ast.Unwrap:
		v.checkTryMarker(n, n.Line, n.Col, "`must`")
		v.checkUnwrapFailure(n)
	case *ast.TaggedString:
		v.checkLiteralFailure(n)
		v.checkLiteralTag(n, n)
	case *ast.StringLit:
		if twin := v.fa.TargetLiterals[n]; twin != nil {
			v.checkLiteralTag(n, twin)
		}
	case *ast.StringInterp:
		// One read as a typed literal (TargetLiterals) passes its holes to
		// the literal's handler, not through Display.
		if twin, typed := v.fa.TargetLiterals[n]; !typed {
			v.checkInterpolation(n.Parts)
		} else {
			v.checkLiteralTag(n, twin)
		}
	}
}

// checkLiteralTag holds a typed literal lit, written at n (an untagged
// literal at the twin its position reads it as), whose handler is an impl
// of `Literal` or `CheckedLiteral`, to a record of the type that impl is
// for (TypedLiteral.Tag).
func (v *elabVerifier) checkLiteralTag(n ast.Node, lit *ast.TaggedString) {
	if rec := v.fa.TypedLiterals[lit]; rec != nil && rec.Interface != "" && rec.Tag == nil {
		v.report(n, "implicit", ElabLiteralTagUnrecorded, lit.Tag+" literal")
	}
}

// checkOwnTypeSpreads holds each spread of lit, a literal whose type is a
// `type` over a collection, whose head is a value of that type, to the
// record that it spreads the collection the value wraps (OwnTypeSpreads).
func (v *elabVerifier) checkOwnTypeSpreads(lit ast.Node, spreads []ast.Spread) {
	if len(spreads) == 0 {
		return
	}
	built, ok := resolveTypeVar(v.fa.ExprTypes[lit]).(*DistinctType)
	if !ok || built.Subtype || isVectorType(built) || isSetType(built) {
		// No type over a collection: a subtype's value is its base's, and
		// std's Vector and Set are the collections themselves.
		return
	}
	for _, sp := range spreads {
		head, ok := resolveTypeVar(SubtypeBase(resolveTypeVar(v.fa.ExprTypes[sp.Head]))).(*DistinctType)
		if ok && sameDeclaration(head, built) && !v.fa.OwnTypeSpread(sp.Head) {
			v.report(sp.Head, "implicit", ElabOwnTypeSpreadUnrecorded, fmt.Sprintf("..%s in a literal of %s", head, built))
		}
	}
}

// ElabOwnTypeSpreadUnrecorded is the category of a spread whose value is
// of the `type` its literal builds with no record that it spreads the
// collection the value wraps (FileAnalysis.OwnTypeSpreads).
const ElabOwnTypeSpreadUnrecorded = "implicit: spread of the literal's own type not recorded"

// ElabLiteralTagUnrecorded is the category of a typed literal with no
// record of the type whose handler builds it (TypedLiteral.Tag).
const ElabLiteralTagUnrecorded = "implicit: typed literal's type not recorded"

// checkExpr holds a value expression to a recorded, closed type, and
// lists the interface boxing its position implies.
func (v *elabVerifier) checkExpr(n ast.Node) {
	t, ok := v.fa.ExprTypes[n]
	if !ok || t == nil {
		v.report(n, "expr", "expr: no type", exprLabel(n))
		return
	}
	if cat, why := v.openness(n, t); cat != "" {
		v.report(n, "expr", "expr: "+cat, exprLabel(n)+": "+why)
	}
	for _, rec := range []Type{t, v.fa.ExpectedTypes[n]} {
		if p := unresolvedNominal(rec); p != nil {
			v.report(n, "expr", ElabNominalUnresolved, exprLabel(n)+": "+p.String()+" in "+resolveTypeVar(rec).String())
		}
	}
	if exp, ok := v.fa.ExpectedTypes[n]; ok && exp != nil && !v.receivers[n] {
		if conj, isConj := resolveTypeVar(exp).(*ConjunctionType); isConj {
			if concreteType(t) && v.fa.Coercions[n] == nil {
				v.report(n, "implicit", ElabBoxingUnrecorded, fmt.Sprintf("%s: %s as %s", exprLabel(n), resolveTypeVar(t), conj))
			}
			return
		}
		if it, iface := resolveTypeVar(exp).(*InterfaceType); iface && concreteType(t) {
			what := fmt.Sprintf("%s: %s as %s", exprLabel(n), resolveTypeVar(t), it)
			switch {
			case isStdIterType(it):
				if v.fa.IterViews[n] == nil {
					v.report(n, "implicit", ElabIterViewUnrecorded, what)
				}
			case v.fa.Coercions[n] == nil:
				v.report(n, "implicit", ElabBoxingUnrecorded, what)
			}
		} else if !iface && concreteType(t) && conversionParts(exp, t, func(Type, Type) {}) {
			what := fmt.Sprintf("%s: %s as %s", exprLabel(n), resolveTypeVar(t), resolveTypeVar(exp))
			rec := v.fa.Conversions[n]
			switch {
			case rec == nil:
				v.report(n, "implicit", ElabConversionUnrecorded, what)
			default:
				for _, b := range rec.Boxes {
					if cat, why := v.openness(n, b.Value); cat != "" {
						v.report(n, "implicit", ElabConversionUnrecorded, what+": "+cat+": "+why)
					}
				}
			}
		}
	}
}

// ElabNominalUnresolved is the category of an expression whose type or
// expected type holds a struct, enum, distinct type or interface with no
// declaration's identity (OriginUnresolved), which the builder could only
// match to a declaration by its name.
const ElabNominalUnresolved = "expr: nominal type with no declaration (OriginUnresolved)"

// unresolvedNominal is the first nominal type in t, at any depth, whose
// Origin names no declaration, or nil.
func unresolvedNominal(t Type) Type {
	var found Type
	walkType(t, func(p Type) bool {
		if found != nil {
			return false
		}
		if origin, nominal := nominalOrigin(p); nominal && origin == OriginUnresolved {
			found = p
			return false
		}
		return true
	})
	return found
}

// ElabConversionUnrecorded is the category of an expression whose type
// converts to the expected one below its top with no record of the
// conversion, or with a part entering an interface at an open type
// (FileAnalysis.Conversions).
const ElabConversionUnrecorded = "implicit: covariant conversion not recorded"

// ElabBoxingUnrecorded is the category of an expression of a concrete type
// checked against an interface with no record of the coercion
// (FileAnalysis.Coercions).
const ElabBoxingUnrecorded = "implicit: interface boxing not recorded"

// ElabIterViewUnrecorded is the category of a source checked against an
// `Iter<T>` position with no record of the view the callee receives over
// it (FileAnalysis.IterViews).
const ElabIterViewUnrecorded = "implicit: Iter view not recorded"

// openness classifies t at n: "" when closed, else a category and the
// detail.
func (v *elabVerifier) openness(n ast.Node, t Type) (string, string) {
	if unrepresentable(t) {
		return "open type (unsolved variable as the value or a function's parameter or result)", t.String()
	}
	o := v.openParts(n, t)
	switch {
	case o.foreign != "":
		return "open type (foreign type parameter)", o.foreign + " in " + t.String()
	case o.sameName != "":
		return "open type (foreign type parameter named like an own one)", o.sameName + " in " + t.String()
	case o.unsolved:
		return "open type (nested unsolved variable)", t.String()
	}
	return "", ""
}

type openParts struct {
	unsolved          bool
	foreign, sameName string
}

// openParts walks t for unsolved variables and type parameters not in
// scope at n.
func (v *elabVerifier) openParts(n ast.Node, t Type) openParts {
	var o openParts
	scope, names := v.scopes[n], v.names[n]
	var visit func(Type) bool
	visit = func(p Type) bool {
		switch tt := p.(type) {
		case *TypeVar:
			if tt.Resolved != nil {
				break
			}
			// A variable the checker closed (closed_vars.go) is its
			// closed type.
			if tt.Closed != nil {
				walkType(tt.Closed, visit)
			} else {
				o.unsolved = true
			}
		case *TypeParam_:
			if !scope[tt] {
				if names[tt.Name_] {
					if o.sameName == "" {
						o.sameName = tt.Name_
					}
				} else if o.foreign == "" {
					o.foreign = tt.Name_
				}
			}
		}
		return true
	}
	walkType(t, visit)
	return o
}

// concreteType reports whether t is a value's own representation rather
// than an interface, a type parameter or a variable.
func concreteType(t Type) bool {
	switch resolveTypeVar(t).(type) {
	case *InterfaceType, *ConjunctionType, *TypeParam_, *TypeVar, nil:
		return false
	}
	return true
}

// calleeKey is where the checker records a call's callee, as
// attachCallType keys it, and false for a callee that is a value
// expression with no name of its own.
func calleeKey(f ast.Node) (Pos, bool) {
	switch fn := f.(type) {
	case *ast.Ident:
		return Pos{Line: fn.Line, Col: fn.Col}, true
	case *ast.TypeIdent:
		return Pos{Line: fn.Line, Col: fn.Col}, true
	case *ast.FieldAccess:
		if fn.Field != nil {
			return Pos{Line: fn.Field.Line, Col: fn.Field.Col}, true
		}
	case *ast.DotVariant:
		return Pos{Line: fn.Line, Col: fn.Col + 1}, true
	}
	return Pos{}, false
}

// calleeText is the callee as written, for a report.
func elabCalleeText(f ast.Node) string {
	switch fn := f.(type) {
	case *ast.Ident:
		return fn.Name
	case *ast.TypeIdent:
		return fn.Name
	case *ast.DotVariant:
		return "." + fn.Name
	case *ast.FieldAccess:
		if fn.Field != nil {
			return elabCalleeText(fn.Object) + "." + fn.Field.Name
		}
	case nil:
		return "?"
	}
	return f.NodeType()
}

func (v *elabVerifier) checkCall(n *ast.Call) {
	name := elabCalleeText(n.Func)
	v.checkPlacement(n, name)
	pos, named := calleeKey(n.Func)
	var sym *Symbol
	if named {
		sym = v.fa.References[pos]
	}
	if sym == nil {
		// A value callee: a lambda, a call's result, a field holding a
		// function. Its function type is the record. A name with no
		// reference is not one, except a field of a value (`r.handler(x)`).
		valueCallee := !named
		if fa, ok := n.Func.(*ast.FieldAccess); ok {
			if _, typed := v.fa.ExprTypes[fa.Object]; typed {
				valueCallee = true
			}
		}
		if ft, ok := v.fa.ExprTypes[n.Func]; ok && ft != nil && valueCallee {
			if _, isFn := resolveTypeVar(ft).(*FuncType); isFn {
				return
			}
		}
		if named {
			v.report(n, "call", "call: no recorded callee", name)
		} else {
			v.report(n, "call", "call: value callee with no function type recorded", name)
		}
		return
	}
	base := sym
	for base.Resolved != nil && base.Resolved != base {
		base = base.Resolved
	}
	switch base.Kind {
	case SymbolParam, SymbolBinding, SymbolField, SymbolOnce, SymbolCurrentValue:
		// A value call through a name: the binding's type is the record,
		// and checkExpr holds the callee expression to it.
		return
	case SymbolAssertion, SymbolTestSetup, SymbolControlFlow, SymbolTryOp:
		// A keyword form written as a call (`testing.check(c)`): its marker
		// carries what it needs.
		return
	case SymbolInterfaceMethod:
		v.checkInterfaceCall(n, name, sym)
		return
	}
	decl := base.Type
	if decl == nil {
		decl = sym.Type
	}
	if decl == nil {
		v.report(n, "call", "call: callee has no declared type", name+" ("+symbolKindName(base.Kind)+")")
		return
	}
	scope, names := v.scopes[n], v.names[n]
	var calleeParams []*TypeParam_
	declFT, _ := decl.(*FuncType)
	if declFT != nil {
		for _, p := range collectTypeParamsByName(declFT) {
			if !scope[p] {
				calleeParams = append(calleeParams, p)
			}
		}
	} else if containsTypeParamOutside(decl, scope) {
		calleeParams = []*TypeParam_{nil}
	}
	written := len(n.Args)
	if v.stage[n] {
		// A pipe stage's subject fills a slot too.
		written++
	}
	if declFT != nil && declFT.DefaultCount > 0 && written < len(declFT.Params) && v.fa.CallDefaults[n] == nil {
		v.report(n, "implicit", ElabDefaultsUnrecorded,
			fmt.Sprintf("%s: %d of %d written", name, written, len(declFT.Params)))
	}
	if rec := v.fa.CallDefaults[n]; rec != nil && len(rec.From) != len(rec.Slots) {
		// The declaration each omitted slot's default comes from.
		v.report(n, "implicit", ElabDefaultsUnrecorded,
			fmt.Sprintf("%s: %d slots, %d sources", name, len(rec.Slots), len(rec.From)))
	}
	if len(calleeParams) == 0 {
		return
	}
	if IsSynthesizedLine(n.Line) {
		v.counts.DerivedGenericCalls++
	} else {
		v.counts.GenericCalls++
	}
	kind := symbolKindName(base.Kind)
	if sym.CallType == nil {
		v.report(n, "call", "call: generic callee, no instantiation recorded", name+" ("+kind+"): "+decl.String())
		return
	}
	ct := sym.CallType
	if cat, why := v.openness(n, ct); cat != "" {
		cat = strings.Replace(cat, "open type", "type argument open", 1)
		v.report(n, "call", "call: generic callee, "+cat, name+" ("+kind+") at "+why)
		return
	}
	if _, ok := resolveTypeVar(ct).(*FuncType); declFT == nil || !ok {
		return
	}
	// Every type parameter of the callee has its argument in the record:
	// read off the signature, or, for one only a where bound names (`T` of
	// `where I: Iter<T>`), in the substitution the checker recorded.
	args := CallTypeArgs(sym)
	var missing []string
	for _, p := range calleeParams {
		if p == nil || names[p.Name_] {
			continue
		}
		if t, ok := args[p.Name_]; !ok {
			missing = append(missing, p.Name_)
		} else if cat, why := v.openness(n, t); cat != "" {
			cat = strings.Replace(cat, "open type", "type argument open", 1)
			v.report(n, "call", "call: generic callee, "+cat, name+" ("+kind+") at "+p.Name_+" = "+why)
			return
		}
	}
	if len(missing) > 0 {
		v.report(n, "call", "call: generic callee, type argument not in the recorded signature",
			fmt.Sprintf("%s (%s): %s unread from %s", name, kind, strings.Join(missing, ", "), ct))
	}
}

// ElabPlacementUnrecorded is the category of a call with no record of what
// fills each of its callee's parameters, or with a written argument the
// record places nowhere (FileAnalysis.Calls).
const ElabPlacementUnrecorded = "implicit: call's argument placement not recorded"

// ElabCalleeUnclassified is the category of a call whose record does not
// say what its callee is, or names no declaration for a callee that is
// one (ResolvedCall.Callee).
const ElabCalleeUnclassified = "implicit: call's callee not classified"

// checkPlacement holds a call to a record that places every written
// argument and classifies its callee.
func (v *elabVerifier) checkPlacement(n *ast.Call, name string) {
	rc := v.fa.Calls[n]
	if rc == nil {
		v.report(n, "implicit", ElabPlacementUnrecorded, name)
		return
	}
	for i, slot := range rc.ArgSlots(len(n.Args)) {
		if slot < 0 {
			v.report(n, "implicit", ElabPlacementUnrecorded, fmt.Sprintf("%s: argument %d fills no parameter", name, i+1))
			return
		}
	}
	for slot, s := range rc.Slots {
		if s.Fill == SlotUnfilled {
			v.report(n, "implicit", ElabPlacementUnrecorded, fmt.Sprintf("%s: parameter %d is filled by nothing", name, slot+1))
			return
		}
	}
	if len(rc.Order) != len(n.Args) {
		v.report(n, "implicit", ElabPlacementUnrecorded, fmt.Sprintf("%s: %d arguments ordered of %d", name, len(rc.Order), len(n.Args)))
	}
	if rc.NeverReturns && rc.Callee.Std != iterOwnerFunc("loop") {
		// Decided as the call is checked (loopNeverBreaks), and held here
		// to the callee the record settled on.
		v.report(n, "implicit", ElabCalleeUnclassified, name+": never returns, and its callee is not std's Iter.loop")
	}
	if rc.Unawaited && !spawnsUnitBody(v.fa, n, rc) {
		// Decided once the callee is settled (settleCallees), and held
		// here to the callee and the result the record names.
		v.report(n, "implicit", ElabCalleeUnclassified, name+": unawaited, and it is not std's Task.spawn of a Unit body")
	}
	switch rc.Callee.Kind {
	case CalleeUnknown:
		v.report(n, "implicit", ElabCalleeUnclassified, name)
	case CalleeFunction, CalleeHost, CalleeImpl, CalleeInterface, CalleeVariant, CalleeConstructor:
		if _, self := n.Func.(*ast.SelfExpr); rc.Callee.Decl == nil && !self {
			v.report(n, "implicit", ElabCalleeUnclassified, name+": no declaration")
		}
	}
	switch rc.Callee.Kind {
	case CalleeFunction, CalleeHost, CalleeImpl, CalleeInterface:
		if rc.Callee.Decl != nil && !rc.Callee.InProgram && rc.Callee.Std.IsZero() && !v.fa.programDeclares(rc.Callee.Decl) {
			v.report(n, "implicit", ElabCalleeUnclassified, name+": a std function with no std identity")
		}
		// What the call is routed by: the type or interface its function
		// is declared under.
		if base := resolveRef(rc.Callee.Ref); rc.Callee.Ref != nil && rc.Callee.Owner.Kind == QualNone &&
			(base.OwningType != "" || base.Kind == SymbolInterfaceMethod && base.OwningInterface != "") {
			v.report(n, "implicit", ElabCalleeUnclassified, name+": the owner of its function not recorded")
		}
	}
	if acc, ok := n.Func.(*ast.FieldAccess); ok && acc.Field != nil &&
		rc.Callee.Qualifier.Kind == QualNone && v.fa.qualifierOf(acc.Object).Kind != QualNone {
		v.report(n, "implicit", ElabCalleeUnclassified, name+": its qualifier not recorded")
	}
	switch q := rc.Callee.Qualifier; {
	case q.Kind == QualType && q.Decl == nil && q.Std.IsZero():
		// A type parameter whose symbol has no type reads as a type
		// with no declaration.
		v.report(n, "implicit", ElabCalleeUnclassified, name+": its qualifier names no declaration")
	case q.Kind == QualTypeParam && rc.Callee.Kind == CalleeInterface && rc.Callee.For == nil:
		// A function's, an impl block's or a generic type's parameter:
		// an instance substitutes the type the call is for.
		v.report(n, "implicit", ElabCalleeUnclassified, name+": the type parameter it is for not recorded")
	case q.Kind == QualTypeParam && rc.Callee.Kind != CalleeInterface:
		// `T.show(x)` is a call of its bound's function, which names the
		// interface an instance finds T's impl of (Callee.Owner).
		v.report(n, "implicit", ElabCalleeUnclassified, name+": the bound's function not recorded")
	}
	if _, bare := n.Func.(*ast.Ident); bare && rc.Callee.Kind == CalleeInterface &&
		rc.Callee.Owner.Kind == QualInterface && rc.Callee.For == nil {
		// `compare(b, a)` in Comparable's default `min`: for the
		// default's `self`, which an instance binds.
		v.report(n, "implicit", ElabCalleeUnclassified, name+": the type it is for not recorded")
	}
	if rc.Callee.Kind == CalleeInterface && holdsDefaultSelf(rc.Callee.For) {
		// `Shape.area(s)` on a default's `self`: for the default's
		// SelfParam, which an instance binds (selfOfDefault), not an
		// interface value.
		v.report(n, "implicit", ElabCalleeUnclassified, name+": for a default's self as an interface value")
	}
	if pos, named := calleeKey(n.Func); named && rc.Callee.Kind == CalleeInterface && rc.Callee.Ref != nil &&
		rc.Callee.Ref.CallInterface == nil && v.fa.References[pos] != nil && v.fa.References[pos].CallInterface != nil {
		// The interface instance selects among a receiver's blocks at
		// several type arguments (CalleeAt), so the record's reference
		// carries it.
		v.report(n, "implicit", ElabCallInterfaceUnrecorded, name+": the record's reference lacks the call's interface instance")
	}
	v.checkImplReached(n, rc.Callee, name)
}

// checkMembership holds a membership test `x in c` to the call it stands
// for (FileAnalysis.Memberships), which no walk reaches as a child of the
// test: checked as a written call is, and classified as a call of
// Contains's function, an impl's where the collection's type is known
// and the interface's on a type parameter.
func (v *elabVerifier) checkMembership(n *ast.Binary) {
	call := v.fa.Memberships[n]
	if call == nil {
		v.report(n, "implicit", ElabCalleeUnclassified, "`in`: no call recorded")
		return
	}
	// The call is in the test's scope.
	v.scopes[call], v.names[call], v.labels[call] = v.scopes[n], v.names[n], v.labels[n]
	v.checkCall(call)
	if rc := v.fa.Calls[call]; rc != nil {
		switch rc.Callee.Kind {
		case CalleeImpl, CalleeInterface:
		default:
			v.report(n, "implicit", ElabCalleeUnclassified, "`in`: not a call of Contains.contains?")
		}
	}
}

// ElabImplUnrecorded is the category of a call of an interface's
// function with no record of the type it is called for (Callee.For), of
// the impl block it reaches (Callee.Impl) where it reaches one, or of how
// it is answered (Callee.Form).
const ElabImplUnrecorded = "implicit: call's impl not recorded"

// checkImplReached holds a call of an interface's function, one the
// interface declares or an impl's that a block of it declares, to the
// type the call is for (Callee.For: its `self`, a type parameter's in a
// generic body) and a record of how it is answered (Callee.Form): the impl
// block it reaches, naming the function that runs, the structural answer,
// dispatch on an interface value, or, through a type parameter, each
// instance's answer (OperatorPerInstance, which CalleeAt resolves).
func (v *elabVerifier) checkImplReached(n *ast.Call, ce Callee, name string) {
	switch ce.Kind {
	case CalleeImpl:
		if ce.Impl == nil {
			v.report(n, "implicit", ElabImplUnrecorded, name+": no impl block")
			return
		}
	case CalleeInterface:
		if ce.Ref == nil {
			return
		}
	default:
		return
	}
	switch {
	case ce.For == nil:
		v.report(n, "implicit", ElabImplUnrecorded, name+": the type it is called for not recorded")
	case ce.Form == 0:
		v.report(n, "implicit", ElabImplUnrecorded, fmt.Sprintf("%s: for %s, neither an impl nor another answer", name, resolveTypeVar(ce.For)))
	}
}

// programDeclares reports whether one of the program's own files (fa, or
// another file the program reaches outside std) declares decl, a function.
func (fa *FileAnalysis) programDeclares(decl ast.Node) bool {
	if !IsStdlibKey(fa.Origin) && fa.declaresFunc(decl) {
		return true
	}
	if p := fa.Program(); p != nil {
		for _, f := range p.Files() {
			if f != nil && !IsStdlibKey(f.Origin) && f.declaresFunc(decl) {
				return true
			}
		}
	}
	return false
}

// ElabCallInterfaceUnrecorded is the category of a call of an interface
// function the checker selected no impl for, with no closed record of the
// interface instance it goes through (Symbol.CallInterface).
const ElabCallInterfaceUnrecorded = "implicit: interface instance of a dispatched call not recorded"

// ElabDefaultsUnrecorded is the category of a call that leaves a defaulted
// parameter out with no record of what fills it (FileAnalysis.CallDefaults).
const ElabDefaultsUnrecorded = "implicit: defaulted arguments filled, not recorded"

// checkInterfaceCall holds a call of an interface method to a record of
// which impl it reaches. An interface method's symbol has no type of its
// own: the call is generic over the interface's self. The checker records
// the impl it chose (DispatchImpl) or the signature at the receiver
// (CallType). With neither, a concrete receiver means the builder picks
// the impl itself; a receiver that is a type parameter or an interface
// value is dispatched when the program runs, which needs no record. The
// receiver is the first argument, or for a call with none (`T.zero()`,
// `Int.max()`) the type that qualifies it.
func (v *elabVerifier) checkInterfaceCall(n *ast.Call, name string, sym *Symbol) {
	if IsSynthesizedLine(n.Line) {
		v.counts.DerivedGenericCalls++
	} else {
		v.counts.GenericCalls++
	}
	if sym.CallType != nil {
		if cat, why := v.openness(n, sym.CallType); cat != "" {
			cat = strings.Replace(cat, "open type", "type argument open", 1)
			v.report(n, "call", "call: interface method, "+cat, name+" at "+why)
			return
		}
	}
	if sym.DispatchImpl == nil && sym.CallType != nil {
		// Dispatched where it runs: the record names the interface
		// instance the call goes through (call_interfaces.go).
		switch it := sym.CallInterface; {
		case it == nil:
			v.report(n, "implicit", ElabCallInterfaceUnrecorded, name)
		default:
			// Held to what the call's own signature is held to above.
			if cat, _ := v.openness(n, it); cat != "" {
				v.report(n, "implicit", ElabCallInterfaceUnrecorded, name+" through "+it.String())
			}
		}
	}
	if sym.DispatchImpl != nil || sym.CallType != nil {
		return
	}
	// The receiver is the argument at the method's first parameter of the
	// self type (a bare type parameter in its declaration). A method with
	// none (`check(statics)` in CheckedLiteral's default) has its receiver
	// in the type that qualifies it, or the enclosing default's own self.
	recv := interfaceSelfIndex(v.fa, sym)
	if recv < 0 || recv >= len(n.Args) {
		acc, qualified := n.Func.(*ast.FieldAccess)
		if qualified && sym.CallReceiver != "" && v.fa.qualifierOf(acc.Object).Kind != QualTypeParam {
			v.report(n, "call", "call: interface method on a concrete type, no impl recorded", name)
		}
		return
	}
	at, ok := v.fa.ExprTypes[argValue(n.Args[recv])]
	if !ok || at == nil || !concreteType(at) || !v.closed(n, at) {
		return
	}
	v.report(n, "call", "call: interface method on a concrete receiver, no impl recorded",
		fmt.Sprintf("%s on %s", name, resolveTypeVar(at)))
}

func (v *elabVerifier) closed(n ast.Node, t Type) bool {
	cat, _ := v.openness(n, t)
	return cat == ""
}

func containsTypeParamOutside(t Type, scope map[*TypeParam_]bool) bool {
	return typeHolds(t, func(p Type) bool {
		tp, ok := p.(*TypeParam_)
		return ok && !scope[tp]
	})
}

// The categories of an operator that goes through an interface
// (operatorSubject) with no record of what it means
// (FileAnalysis.Operators), by its subject's type.
const (
	ElabOperatorNominal    = "implicit: operator impl not recorded (nominal type)"
	ElabOperatorStructural = "implicit: operator over a structural type, no record"
	ElabOperatorTypeParam  = "implicit: operator over a type parameter, no record"
	// ElabOperatorForeignImpl is an operator whose record names an impl
	// whose block is not one of the operand's type's own (implBlocksOf):
	// another declaration's of its name, such as a std type's for a type
	// declared inside a body.
	ElabOperatorForeignImpl = "implicit: operator impl recorded is another type's"
)

// checkOperator holds every operator that goes through an interface (an
// arithmetic, bitwise or comparison operator, a prefix `~~~`, a `dbg`), whatever
// its operand's type, a primitive's included, to a record of what it
// means: std's impl for `Int + Int`, an impl of the operand's type, a
// comparison by shape, a dispatch on two interface values, or a type
// parameter's bound.
func (v *elabVerifier) checkOperator(n ast.Node) {
	_, _, lt, ok := operatorSubject(v.fa, n)
	if !ok {
		return
	}
	t := resolveTypeVar(ResolveClosed(lt))
	if use := v.fa.Operators[n]; use != nil {
		if use.Form == OperatorByImpl && !v.fa.ownImpl(use.Impl, t) {
			v.report(n, "implicit", ElabOperatorForeignImpl, fmt.Sprintf("%s on %s", operatorToken(n), t))
		}
		return
	}
	cat := ElabOperatorNominal
	switch t.(type) {
	case *TupleType, *AnonStructType, *ListType, *MapType, *FuncType:
		cat = ElabOperatorStructural
	case *TypeParam_:
		cat = ElabOperatorTypeParam
	}
	v.report(n, "implicit", cat, fmt.Sprintf("%s on %s", operatorToken(n), t))
}

// operatorToken is the operator a binary or unary node spells, and `dbg`.
func operatorToken(n ast.Node) string {
	switch n := n.(type) {
	case *ast.Binary:
		return n.Op
	case *ast.Unary:
		return n.Op
	case *ast.Dbg:
		return "dbg"
	}
	return ""
}

func (v *elabVerifier) checkTryMarker(n ast.Node, line, col int, what string) {
	sym := v.fa.References[Pos{Line: line, Col: col}]
	if sym == nil || sym.TryOp == nil {
		v.report(n, "implicit", "implicit: "+what+" propagation not recorded", what)
	}
}

func (v *elabVerifier) checkInterpolation(parts []ast.StringPart) {
	for _, p := range parts {
		e, ok := p.(ast.StringExpr)
		if !ok || e.Expr == nil {
			continue
		}
		t, ok := v.fa.ExprTypes[e.Expr]
		if !ok || t == nil {
			continue
		}
		if v.fa.HoleDisplays[e.Expr] == nil {
			v.report(e.Expr, "implicit", ElabDisplayUnrecorded, resolveTypeVar(t).String())
		}
	}
}

// ElabDisplayUnrecorded is the category of an interpolation hole with no
// record of how its value renders (FileAnalysis.HoleDisplays).
const ElabDisplayUnrecorded = "implicit: interpolation's Display call not recorded"

// checkUnwrapFailure holds a `must` over a Result, as its marker records it,
// to a record of how its error renders (FileAnalysis.UnwrapFailures).
func (v *elabVerifier) checkUnwrapFailure(n *ast.Unwrap) {
	sym := v.fa.References[Pos{Line: n.Line, Col: n.Col}]
	if sym == nil || sym.TryOp == nil {
		return
	}
	if !isStdType(resolveTypeVar(sym.TryOp.InputTy), stdResultType) {
		return
	}
	if v.fa.UnwrapFailures[n] == nil {
		v.report(n, "implicit", ElabFailureDisplayUnrecorded, "`must` over "+sym.TryOp.InputTy.String())
	}
}

// checkLiteralFailure holds a checked literal (CheckedLiterals), whose
// check can refuse it, and a fixed typed literal whose `Literal` handler
// returns a Result, the handler the tag's reference names, to a record of
// how the error renders (TypedLiteral.Failure).
func (v *elabVerifier) checkLiteralFailure(n *ast.TaggedString) {
	rec := v.fa.TypedLiterals[n]
	if rec != nil && v.fa.CheckedLiterals[n] && rec.Failure == nil {
		v.report(n, "implicit", ElabFailureDisplayUnrecorded, n.Tag+" checked literal")
		return
	}
	if rec == nil || rec.Interface != "Literal" || !n.Fixed() {
		return
	}
	sym := v.fa.References[Pos{Line: n.Line, Col: max(n.Col-len(n.Tag), 1)}]
	p := v.fa.Program()
	if sym == nil || sym.DispatchImpl == nil || p == nil || p.ImplIndex == nil {
		return
	}
	impl, isFn := sym.DispatchImpl.(*ast.FuncDef)
	if !isFn {
		return
	}
	ft, ok := p.ImplIndex.ImplFuncTypes[impl].(*FuncType)
	if !ok {
		return
	}
	if _, e := FixedLiteralType(true, ft.Return); e != nil && rec.Failure == nil {
		v.report(n, "implicit", ElabFailureDisplayUnrecorded, n.Tag+" literal")
	}
}

// ElabFailureDisplayUnrecorded is the category of a `must` over a Result, a
// checked literal, or a fixed typed literal whose handler can fail, with
// no record of how the error it shows renders
// (FileAnalysis.UnwrapFailures, TypedLiteral.Failure).
const ElabFailureDisplayUnrecorded = "implicit: failure's Display call not recorded"

func symbolKindName(k SymbolKind) string {
	switch k {
	case SymbolFunction:
		return "function"
	case SymbolStruct:
		return "struct"
	case SymbolEnum:
		return "enum"
	case SymbolEnumVariant:
		return "variant"
	case SymbolType:
		return "type"
	case SymbolTypeAlias:
		return "type alias"
	case SymbolInterface:
		return "interface"
	case SymbolInterfaceMethod:
		return "interface method"
	case SymbolModule:
		return "module"
	}
	return fmt.Sprintf("kind %d", k)
}
