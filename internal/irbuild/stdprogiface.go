package irbuild

import (
	"sort"
	"strconv"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// A STD INTERFACE HELD AS A VALUE, for every std interface stdiface.go has no
// rt table for: `h: Hashable = p`, `m: Matcher = "a"`, `c: Contains<Int> =
// bag`.
//
// The VM needs no rt table to dispatch: a value held as an interface is the
// concrete value itself, and a dispatched call names the interface method's
// symbol, which the program's modules map to a body per run-time type name
// (ir.Module.Implement, vm.dispatchTarget). So a std interface is lowered as
// a program interface is, with three differences:
//
//   - THE DEF IS BUILT FROM STD'S DECLARATION, in each gen that names the
//     interface, as ifaceInstAt builds a generic interface's instance: the
//     same resolveIface over the declaration, so its method kinds are this
//     gen's. It is built only when every name its signatures mention means
//     the same declaration here as in the declaring std module
//     (portableStdSignatures), so a file's own `Json` cannot stand in for
//     std's. A generic interface's def is its template, instantiated per
//     type arguments by ifaceInstAt.
//   - THE METHOD SYMBOLS ARE THE PROGRAM'S, not the gen's: no unit declares
//     the interface, so every unit interns them in the first unit's table
//     (programSymbol), keyed by the declaration and, for an instance, its
//     portable arguments. A value boxed in one file then dispatches to an
//     impl recorded in another.
//   - A STD TYPE'S IMPL is no impl block of the program. A builtin scalar's
//     std impl with a retained Nomi body (`impl Hashable for Int`,
//     `impl Contains<String> for String`) is recorded per program for each
//     scalar a value of it is boxed at, and one that is a host function
//     (`impl Matcher for String`) is called through a trampoline the program
//     builds (stdProgScalarImpls). Any other std type is not boxed, and the
//     program is refused at the boxing site.
//
// Identity is the declaration node, reached the way a program reaches it:
// the name resolves in this file's scope to an `*ast.InterfaceDef` whose
// solved type's origin is a std module, after this file's own and its
// siblings' interfaces have had their say (ifaceNamed first, as
// stdIfaceNamed asks). `std` is unforgeable as a module name
// (analysis/manifest.go), and a std module lowered with the program
// (programStdModules) is excluded: its interfaces are the program's own.
//
// Only a program's gens build these defs. The stdlib lowered once for the
// process holds no program symbol, so a shared std body taking one of these
// interfaces still declines.

// stdIfaceMethodToken is a std interface method's dispatch symbol in the
// program table: the declaration and the method's name.
type stdIfaceMethodToken struct {
	decl   *ast.InterfaceDef
	method string
}

// programSymbol interns token in the program's one table for symbols no unit
// declares: the first unit's, or this gen's when there is no program.
func (g *gen) programSymbol(token any, name string) *ir.Symbol {
	if g.reg != nil && len(g.reg.gens) > 0 && g.reg.gens[0] != nil {
		return g.reg.gens[0].irTypes().Symbol(token, name)
	}
	return g.irTypes().Symbol(token, name)
}

// stdProgMethodSym is the dispatch symbol of std interface d's method m, or
// nil when d is no std interface's def.
func (g *gen) stdProgMethodSym(d *ifaceDef, m *ifaceMethod) *ir.Symbol {
	switch {
	case d.stdOrigin == "":
		return nil
	case d.instOf != nil:
		token := instMethodToken{tpl: d.instOf, args: portableArgsKey(d.instArgs), method: m.name}
		return g.programSymbol(token, ifaceInstLabel(d)+"."+m.name)
	}
	return g.programSymbol(stdIfaceMethodToken{decl: d.decl, method: m.name}, d.nomi+"."+m.name)
}

// stdProgBuilds reports whether this gen builds defs for std interfaces:
// a program's own gens and the std modules lowered with it, never the
// stdlib lowered once for the process or a std generic instance built for
// a program, whose bodies are std's.
func (g *gen) stdProgBuilds() bool {
	return (g.stdModule == "" || g.programStd) && g.stdInstCur == nil
}

// stdProgIfaceNamed is the def of the std interface a bare name names in
// this file, or nil.
func (g *gen) stdProgIfaceNamed(name string) *ifaceDef {
	if !g.stdProgBuilds() || g.fa == nil {
		return nil
	}
	if _, local := g.ifaceNamed(name); local {
		return nil
	}
	if _, rt := g.stdIfaceNamed(name); rt {
		return nil
	}
	return g.stdProgIfaceOf(resolvedTypeSymbol(g.fa, name))
}

// stdProgQualifiedIface is the def of the std interface a module-qualified
// name (`matcher.Matcher`) names, read through the qualifier's scope, or
// nil.
func (g *gen) stdProgQualifiedIface(qualifier, name string) *ifaceDef {
	if !g.stdProgBuilds() {
		return nil
	}
	return g.stdProgIfaceOf(resolvedScopeSymbol(g.moduleScope(qualifier), name))
}

// stdProgIfaceOf is the def of the std interface sym resolves to, built on
// first use, or nil when sym is none. An interface with an rt table
// (stdiface.go), std's structural `Struct` and std's `Iter` keep their own
// representations.
func (g *gen) stdProgIfaceOf(sym *analysis.Symbol) *ifaceDef {
	if sym == nil {
		return nil
	}
	decl, isDecl := sym.Node.(*ast.InterfaceDef)
	it, isIface := sym.Type.(*analysis.InterfaceType)
	if !isDecl || !isIface || !strings.HasPrefix(it.Origin, "std/") {
		return nil
	}
	module := strings.TrimPrefix(it.Origin, "std/")
	if isProgramStd(module) || decl.Name == structIfaceName || decl.Name == "Iter" {
		return nil
	}
	if d := g.stdProgIfaces[decl]; d != nil {
		return d
	}
	g.loadStdIfaces()
	if i, rt := g.stdIfaceByName[decl.Name]; rt && stdIfaceSpecs[i].module == it.Origin {
		return nil
	}
	d := &ifaceDef{
		nomi:      decl.Name,
		decl:      decl,
		methods:   map[string]*ifaceMethod{},
		lowerable: true,
		unit:      -1,
		stdOrigin: it.Origin,
	}
	if g.stdProgIfaces == nil {
		g.stdProgIfaces = map[*ast.InterfaceDef]*ifaceDef{}
	}
	g.stdProgIfaces[decl] = d
	switch {
	case !g.portableStdSignatures(decl, module), len(decl.WhereClauses) > 0:
		// An interface-level where clause is a constraint no dispatch
		// checks, as ifaceTemplate refuses one of a program's own.
		d.lowerable, d.why = false, "std interface signature"
	case len(decl.TypeParams) > 0:
		// A template, instantiated per type arguments (stdProgInst), as
		// declareIfaces marks a program's own.
		d.lowerable, d.why, d.useSiteOnly = false, "generic interface", true
	default:
		g.resolveIface(d)
	}
	return d
}

// portableStdSignatures reports whether every name decl's functions mention
// resolves to the same declaration in this file as in the declaring std
// module, which is what lets resolveIface read the signatures here:
// portableSignatures' rule, with the std module as the owner.
func (g *gen) portableStdSignatures(decl *ast.InterfaceDef, module string) bool {
	lib := stdAnchorLib()
	if lib == nil || g.fa == nil {
		return false
	}
	owner := lib.Files[module]
	if owner == nil {
		return false
	}
	names := map[string]bool{}
	for i := range decl.Methods {
		im := &decl.Methods[i]
		for j := range im.Params {
			walkNames(im.Params[j].TypeAnnotation, names, pickAnyName)
		}
		walkNames(im.ReturnTypeExpr, names, pickAnyName)
	}
	for _, tp := range decl.TypeParams {
		delete(names, tp.Name)
	}
	for name := range names {
		there, here := resolvedTypeSymbol(owner, name), resolvedTypeSymbol(g.fa, name)
		switch {
		case there == nil && here == nil:
		case there == nil || here == nil || there.Node != here.Node:
			return false
		}
	}
	return true
}

// stdProgTemplate is the declaration of a std generic interface's template
// def, or nil.
func stdProgTemplate(d *ifaceDef) *ast.InterfaceDef {
	if d == nil || d.stdOrigin == "" || d.instOf != nil || d.why != "generic interface" {
		return nil
	}
	return d.decl
}

// stdProgInst is the std generic interface tpl's instance at subst.
func (g *gen) stdProgInst(tpl *ast.InterfaceDef, subst map[string]kind) *ifaceInst {
	if d := g.stdProgIfaces[tpl]; d == nil || stdProgTemplate(d) == nil {
		return nil
	}
	return g.ifaceInstAt(tpl, subst)
}

// stdProgIfaceForImpl is the def an impl block of a std interface binds
// into: the interface's, or for a generic one the instance at the block's
// type arguments. nil when the block's interface is none of these.
func (g *gen) stdProgIfaceForImpl(ib *ast.ImplBlock) *ifaceDef {
	var d *ifaceDef
	switch te := ib.Interface.(type) {
	case *ast.QualifiedType:
		if qualifier, name, ok := qualifiedTypeParts(te); ok {
			d = g.stdProgQualifiedIface(qualifier, name)
		} else if gt, generic := te.Member.(*ast.GenericType); generic {
			d = g.stdProgQualifiedIface(te.Module, gt.Name)
		}
	default:
		if name, named := ifaceHeaderName(te); named {
			d = g.stdProgIfaceNamed(name)
		}
	}
	if d == nil {
		return nil
	}
	if tpl := stdProgTemplate(d); tpl != nil {
		subst, why, _ := g.ifaceInstArgs(tpl, ib)
		if why != "" {
			return nil
		}
		if inst := g.stdProgInst(tpl, subst); inst != nil && inst.def.lowerable {
			return inst.def
		}
		return nil
	}
	if !d.lowerable {
		return nil
	}
	return d
}

// stdProgBinds reports whether a value of kind k may be held as std
// interface d: a program type with an impl of it that has every function
// d can dispatch on an erased receiver, or a builtin scalar whose std impl
// of every such function has a retained body or is a host function. A scalar answered yes is
// recorded, so its dispatch entries are recorded (stdProgScalarImpls).
func (g *gen) stdProgBinds(d *ifaceDef, k kind) bool {
	if _, scalar := irDispatchScalarName(k); scalar {
		for _, m := range d.order {
			// A function no erased receiver can dispatch (`find_in`'s
			// `Maybe<String>`) is refused at its call, as a program
			// interface's is, and asks nothing of the value.
			if m.dispatchable() && g.stdProgScalarFunc(d, m, k) == nil {
				return false
			}
		}
		if g.stdProgScalars == nil {
			g.stdProgScalars = map[*ifaceDef]map[kind]bool{}
		}
		if g.stdProgScalars[d] == nil {
			g.stdProgScalars[d] = map[kind]bool{}
		}
		g.stdProgScalars[d][k] = true
		return true
	}
	impl := g.implsByIface[d.nomi][k]
	if impl == nil || impl.stdIface != d {
		impl = nil
		for _, cand := range g.instImpls[d.nomi][k] {
			if cand.stdIface == d {
				impl = cand
			}
		}
	}
	if impl != nil {
		if !impl.lowerable {
			return false
		}
		for _, m := range d.order {
			if it := impl.items[m.name]; m.dispatchable() && (it == nil || !it.lowerable) {
				return false
			}
		}
		return true
	}
	// Another file's impl: the program index, keyed by the declaration and
	// the arguments. A function with a default body may be one that block
	// does not write, which no dispatch entry would answer.
	for _, m := range d.order {
		if m.dispatchable() && (m.decl == nil || m.decl.Body != nil || m.decl.Open || m.decl.Extern) {
			return false
		}
	}
	return g.impls != nil && g.impls.has[implKeyFor(d, k)]
}

// stdProgScalarFunc is std's impl of d's method m for the builtin scalar
// k, when a dispatch can reach it: a retained Nomi body, or a host function
// a trampoline calls (stdProgTrampoline). nil otherwise.
func (g *gen) stdProgScalarFunc(d *ifaceDef, m *ifaceMethod, k kind) *stdFunc {
	if g.std == nil || !m.dispatchable() || m.shape.recvAt() < 0 {
		return nil
	}
	params := stdProgScalarParams(m, k)
	f := stdPick(g.std.byIface[d.nomi+"."+m.name][k], params)
	if f == nil || f.why != "" || f.result != m.result || len(f.params) != len(params) {
		return nil
	}
	for i := range params {
		if f.params[i] != params[i] {
			return nil
		}
	}
	canon := f
	if f.canon != nil {
		canon = f.canon
	}
	if canon.irBody != nil || stdHostCall(canon) {
		return f
	}
	return nil
}

// stdProgScalarParams is m's parameter kinds with each self position k.
func stdProgScalarParams(m *ifaceMethod, k kind) []kind {
	params := make([]kind, len(m.params))
	for i := range m.params {
		if m.shape.selfTyped(i) {
			params[i] = k
			continue
		}
		params[i] = m.params[i]
	}
	return params
}

// stdHostCall reports whether a call of std function f lowers to a host
// call, the arms of stdFuncPlan that plan one.
func stdHostCall(f *stdFunc) bool {
	if f.rtCall == "" {
		return false
	}
	if irScalarHost(f) || irFrameHost(f) {
		return true
	}
	if _, ok := irExternHost(f); ok {
		return true
	}
	_, ok := irCompilerHost(f)
	return ok
}

// stdProgScalarImpls records, for each builtin scalar a value was held at as
// a std interface, std's impl of each function as that scalar's dispatch
// entry: its retained body, or a trampoline over its host function.
func (g *gen) stdProgScalarImpls() {
	type entry struct {
		method, typ, fn *ir.Symbol
	}
	var entries []entry
	for d, kinds := range g.stdProgScalars {
		for k := range kinds {
			name, _ := irDispatchScalarName(k)
			typ := g.irTypes().Symbol(irScalarTypeToken{name}, name)
			for _, m := range d.order {
				f := g.stdProgScalarFunc(d, m, k)
				method := g.stdProgMethodSym(d, m)
				if f == nil || method == nil {
					continue
				}
				var fn *ir.Symbol
				if canon := stdCanon(f); canon.irBody != nil {
					fn = canon.irBody.Sym()
				} else {
					fn = g.stdProgTrampoline(d, m, k, f)
				}
				if fn != nil {
					entries = append(entries, entry{method, typ, fn})
				}
			}
		}
	}
	// Sorted so the module's entries do not follow map order.
	sort.Slice(entries, func(i, j int) bool {
		if entries[i].method.Name() != entries[j].method.Name() {
			return entries[i].method.Name() < entries[j].method.Name()
		}
		return entries[i].typ.Name() < entries[j].typ.Name()
	})
	for _, e := range entries {
		g.irMod.Implement(e.method, e.typ, e.fn)
	}
}

// stdCanon is the declaration a std function view stands for.
func stdCanon(f *stdFunc) *stdFunc {
	if f.canon != nil {
		return f.canon
	}
	return f
}

// stdProgTrampolineToken identifies the function that dispatches std
// interface method method of decl at the builtin scalar typ to std's host
// function.
type stdProgTrampolineToken struct {
	decl   *ast.InterfaceDef
	args   string
	method string
	typ    string
}

// stdProgTrampoline builds, once per gen, the function a dispatch on a
// builtin scalar held as std interface d calls for method m when std's impl
// is a host function: it takes the method's operands and makes the host
// call a direct `String.is_contained_in(a, b)` makes. nil when it does not
// build.
func (g *gen) stdProgTrampoline(d *ifaceDef, m *ifaceMethod, k kind, f *stdFunc) *ir.Symbol {
	name, _ := irDispatchScalarName(k)
	token := stdProgTrampolineToken{decl: d.decl, args: portableArgsKey(d.instArgs), method: m.name, typ: name}
	sym := g.irCalleeSym(token, name+"."+m.name)
	if g.irModule().FuncFor(sym) != nil {
		return sym
	}
	params := stdProgScalarParams(m, k)
	declared := make([]ast.Param, len(params))
	for i := range declared {
		declared[i] = ast.Param{Name: "%" + strconv.Itoa(i), Line: 1, Col: 1}
	}
	at := &ast.Call{Line: 1, Col: 1}
	sh := g.irFuncShellAt(at, declared, irFuncSig{result: m.result}, params, sym)
	if sh == nil {
		return nil
	}
	bl := &irScalarBuilder{g: g, sh: sh, f: sh.fn, b: sh.entry, returnKind: m.result,
		bound: map[string]ir.Temp{}, boundK: map[string]kind{}}
	mobile := make([]bool, len(params))
	for i := range mobile {
		mobile[i] = true
	}
	args := irQualArgs{temps: sh.paramTemps, kinds: params, mobile: mobile, ok: true}
	at.Args = make([]ast.Node, len(params))
	p := bl.stdFuncPlan(at, args, f)
	if p == nil || !p.host {
		return nil
	}
	v, _, _, ok := bl.qualEmit(at, args, p)
	if !ok {
		return nil
	}
	bl.resultCopy(at, v)
	bl.side(sh.result, irScalarSide{k: m.result})
	bl.b.SetTerm(ir.NewReturn(g.irNodePos(at), sh.result))
	if err := g.irLint(sh.fn); err != nil {
		return nil
	}
	g.irModule().AddFunc(sh.fn)
	return sym
}

// stdProgErasedPlan dispatches an interface-qualified call
// (`Hashable.hash(h)`, `Contains.contains(c, 2)`, `matcher.Matcher.find_in(m,
// s)`) whose receiver is held as the std interface owner names, or nil. The
// operand's def is the interface's: owner names it when this file resolves
// owner to that interface (or its template), or, for a call qualified
// through the interface's module, when this file names no interface owner
// at all and the def's declaration is spelled owner.
func (bl *irScalarBuilder) stdProgErasedPlan(t *ast.Call, args irQualArgs, owner, method string) *irQualPlan {
	if !args.ok {
		return nil
	}
	named := bl.g.stdProgIfaceNamed(owner)
	for _, k := range args.kinds {
		if k.tag != tagIface || k.iface == nil || k.iface.stdOrigin == "" {
			continue
		}
		held := k.iface
		switch {
		case named == nil:
			if held.decl == nil || held.decl.Name != owner || bl.g.stdProgBareConflict(owner) {
				continue
			}
		case held != named && (held.instOf == nil || held.instOf != named.decl):
			continue
		}
		m := held.methods[method]
		if m == nil {
			return nil
		}
		return bl.erasedInterfacePlan(t, args, held, m)
	}
	return nil
}

// stdProgBareConflict reports whether this file binds name to something
// other than a std interface, which a module-qualified call's bare owner
// must then not be read as.
func (g *gen) stdProgBareConflict(name string) bool {
	if _, local := g.ifaceNamed(name); local {
		return true
	}
	return resolvedTypeSymbol(g.fa, name) != nil
}

// stdProgSolved is the def of the std interface the checker solved for a
// position the program does not annotate, or names through a module
// qualifier, or nil (stdProgIfaceAt).
func (g *gen) stdProgSolved(ty *analysis.InterfaceType) *ifaceDef {
	return g.stdProgIfaceAt(ty.Origin, ty.Name)
}

// stdProgIfaceAt is the def of the interface std module origin declares as
// name, or nil: the declaration that module's scope binds to the name. The
// origin is the identity, so no program interface of the same name can
// answer.
func (g *gen) stdProgIfaceAt(origin, name string) *ifaceDef {
	if !g.stdProgBuilds() || !strings.HasPrefix(origin, "std/") {
		return nil
	}
	lib := stdAnchorLib()
	if lib == nil {
		return nil
	}
	owner := lib.Files[strings.TrimPrefix(origin, "std/")]
	if owner == nil {
		return nil
	}
	return g.stdProgIfaceOf(resolvedScopeSymbol(owner.ModuleScope, name))
}
