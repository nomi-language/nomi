package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// A call to a generic `fn` another user file declares: `span.ident(4)`, or
// `ident(4)` after `import span.{ident}`.
//
// The instance is built where the declaration lives, by the declaring file's
// gen, as an instance of another file's generic TYPE is (foreigngeneric.go):
// the body resolves its names in its own file's scope, so only that file's gen
// can lower it. The call site reads the type arguments the checker
// instantiated the call at (calleeTypeArgs) in its own kinds, where a type
// parameter of an enclosing instance still resolves, and hands them to the
// owner through importKind. The owner interns the instance at them in its
// own table (resolveMonoInstance), and the call
// site translates the instance's signature back, as siblingSignature does for
// a monomorphic `fn`. The call names the instance's symbol in the owner's
// table, which is how a cross-file call links (irSiblingCalleeSym).
//
// The owner may have finished its own module walk before a later file asks
// for an instance, so GenerateIR builds late instances once every walk is
// done (irFlushLateInstances).

// siblingGenericInstance resolves ref, a call's callee or a function used
// as a value (`Iter.map(xs, span.ident)`), to unit `to`'s generic `fn` f:
// the instance's parameter and result kinds in this gen, and its callee
// symbol. The type arguments are the ones the checker instantiated ref at
// (calleeTypeArgs), read in this gen's kinds and imported into the
// owner's. ok is false when the owner cannot build the instance.
func (g *gen) siblingGenericInstance(ref ast.Node, to int, f *fileFunc) ([]kind, kind, *ir.Symbol, bool) {
	no := func() ([]kind, kind, *ir.Symbol, bool) { return nil, kindInvalid, nil, false }
	if f == nil || !f.generic || f.decl == nil || g.reg == nil || to < 0 || to >= len(g.reg.gens) {
		panic("irbuild: siblingGenericInstance: callers pass a generic fileFunc with a valid unit")
	}
	owner := g.reg.gens[to]
	if owner == nil || owner == g {
		panic("irbuild: siblingGenericInstance: the owner unit is another file's gen")
	}
	sig := owner.sigByDecl[f.decl]
	if sig == nil {
		panic("irbuild: siblingGenericInstance: the owner declares a signature for every generic fn it declares")
	}
	tpl := owner.irMonoTemplate(sig)
	if tpl == nil {
		panic("irbuild: siblingGenericInstance: a generic owner func always has a mono template")
	}
	here, types, ok := g.calleeTypeArgs(ref, tpl.params)
	if !ok {
		return no()
	}
	args, ok := owner.importKinds(here)
	if !ok {
		return no()
	}
	return g.siblingResolve(owner, tpl, f, args, types)
}

// importKinds is importKind over ks.
func (g *gen) importKinds(ks []kind) ([]kind, bool) {
	out := make([]kind, len(ks))
	for i, k := range ks {
		ik, ok := g.importKind(k)
		if !ok {
			return nil, false
		}
		out[i] = ik
	}
	return out, true
}

// siblingResolve is owner's instance of tpl at args, its signature
// translated back into this gen's kinds.
func (g *gen) siblingResolve(owner *gen, tpl *monoTemplate, f *fileFunc, args []kind, types []analysis.Type) ([]kind, kind, *ir.Symbol, bool) {
	no := func() ([]kind, kind, *ir.Symbol, bool) { return nil, kindInvalid, nil, false }
	// The chain is measured from the caller's instance, so two files whose
	// generics instantiate each other at growing arguments still meet
	// monoInstCap.
	prevDepth := owner.monoDepth
	owner.monoDepth = g.monoDepth
	inst, why, _ := owner.resolveMonoInstance(tpl, args, types, f.decl.Name)
	owner.monoDepth = prevDepth
	if why != "" || inst == nil {
		return no()
	}
	params := make([]kind, len(inst.sig.params))
	for i, p := range inst.sig.params {
		ip, ok := g.importKind(p)
		if !ok {
			return no()
		}
		params[i] = ip
	}
	res, ok := g.importKind(inst.sig.result)
	if !ok {
		return no()
	}
	return params, res, owner.irFunctionCallee(inst.sig), true
}

// siblingInstanceImplPlan resolves an impl call whose receiver d mirrors
// another file's generic instance (`Debug.inspect(span.Span{...})`, or
// `Display.to_string` over one): the impl the owner built for that instance,
// its signature imported here, called by the symbol the owner interned. The
// owner's gen lowers the body (flushGenericImpls), as it does for the
// instance's own uses.
func (bl *irScalarBuilder) siblingInstanceImplPlan(t *ast.Call, args irQualArgs, d *typeDef, method, iface string) *irQualPlan {
	g := bl.g
	src := d.instOrigin
	if src == nil {
		// This file's own instance, whose impl another file writes.
		src = d
	}
	owner, impl := g.instanceImplAnywhere(src, iface, method)
	if impl == nil || !impl.lowerable {
		return nil
	}
	if impl.items[method] == nil {
		// `Wrap.map(w, f)` over another file's `Wrap<Int>`: a member with
		// its own type parameters, instantiated by the owner.
		return bl.siblingMethodPlan(t, args, owner, impl, method)
	}
	return bl.siblingInstanceItemPlan(t, args, owner, impl, impl.items[method])
}

// siblingInstanceItemPlan is the call t of it, the function of impl that
// owner, another gen, registered for a generic instance: its signature
// imported here, called by the symbol the owner interned.
func (bl *irScalarBuilder) siblingInstanceItemPlan(t *ast.Call, args irQualArgs, owner *gen, impl *implDef, it *implItem) *irQualPlan {
	g := bl.g
	if !impl.lowerable || it == nil || !it.lowerable || irImplSource(it) == nil || len(it.params) < len(t.Args) {
		return nil
	}
	params := make([]kind, len(it.params))
	for i, p := range it.params {
		ip, ok := g.importKind(p)
		if !ok {
			return nil
		}
		params[i] = ip
	}
	result, ok := g.importKind(it.result)
	if !ok {
		return nil
	}
	var filled *irQualArgs
	if bl.g.leavesDefaults(t, len(params)) {
		// `Box.grow(b, fn x, n -> x + n)` omitting a parameter the
		// declaring file defaults, before the trailing callback or after
		// the written operands: each written operand at the slot a direct
		// call gives it, the rest from their defaults, lowered with the
		// declaring file's names.
		if namedArgNode(t.Args) != nil {
			return nil
		}
		fd := irImplSource(it)
		if erased, changed := bl.qualEraseSlotted(t, args, params, fd.Params); changed {
			args = erased
		}
		full, ok := bl.filledOperands(t, args, params, fd.Params, owner.instImplHome(impl, it))
		if !ok {
			return nil
		}
		filled = &full
		args = full
		t = &ast.Call{Func: t.Func, Args: make([]ast.Node, len(full.temps)), Line: t.Line, Col: t.Col}
	}
	if !bl.qualSignature(t, args, params, result) {
		return nil
	}
	name := impl.recv.nomi() + "." + it.name
	return &irQualPlan{token: it, name: name, result: result, sym: owner.irImplSym(it), args: filled}
}

// siblingMethodInstance is the instance owner builds of block d's withheld
// member w for the call t, at the type arguments the checker instantiated
// t at, read in this gen's kinds and imported into the owner's.
func (g *gen) siblingMethodInstance(t *ast.Call, owner *gen, d *implDef, method string, w withheldMember) *implItem {
	here, types, ok := g.calleeTypeArgs(t.Func, w.typeParamNames())
	if !ok {
		return nil
	}
	there, ok := owner.importKinds(here)
	if !ok {
		return nil
	}
	return owner.methodInstance(d, method, w, there, types)
}

// siblingMethodPlan resolves a call to a generic impl function another file
// declares (`leaf.Box.ident(6)`, `Wrap.map(w, f)` over another file's
// `Wrap<Int>`): block d of owner withheld it (implDef.withheldMember), so the
// owner builds the instance, as siblingGenericInstance has it build a generic
// `fn`. The call site reads the type arguments the checker instantiated the
// call at in its own kinds and hands them to the owner through importKind;
// the owner interns the instance in its own table (methodInstance) and
// queues its body, which
// irFlushLateInstances builds if the owner's walk is already done. The call
// names the instance's symbol in the owner's table.
func (bl *irScalarBuilder) siblingMethodPlan(t *ast.Call, args irQualArgs, owner *gen, d *implDef, method string) *irQualPlan {
	g := bl.g
	if owner == nil || owner == g || d == nil {
		return nil
	}
	w, ok := d.withheldMember(method)
	if !ok {
		return nil
	}
	it := g.siblingMethodInstance(t, owner, d, method, w)
	if it == nil || !it.lowerable {
		return nil
	}
	params := make([]kind, len(it.params))
	for i, p := range it.params {
		ip, ok := g.importKind(p)
		if !ok {
			return nil
		}
		params[i] = ip
	}
	res, ok := g.importKind(it.result)
	if !ok {
		return nil
	}
	var filled *irQualArgs
	if args.ok && bl.g.leavesDefaults(t, len(params)) {
		// `Box.pad("p")` omitting a parameter the declaring file defaults,
		// filled as qualSiblingIfaceImplPlan fills a monomorphic member's.
		if namedArgNode(t.Args) != nil {
			return nil
		}
		full, ok := bl.filledOperands(t, args, params, w.params, owner.methodInstHome(it))
		if !ok {
			return nil
		}
		filled = &full
		args = full
		t = &ast.Call{Func: t.Func, Args: make([]ast.Node, len(full.temps)), Line: t.Line, Col: t.Col}
	}
	if widened, changed := bl.qualWidenEmbeds(t, args, params); changed {
		// `sql.Statement.values(ids)`: the list enters its `Iter<T>`
		// parameter as the sequence.
		filled = &widened
		args = widened
	}
	if !bl.qualSignature(t, args, params, res) {
		return nil
	}
	name := d.recv.nomi() + "." + it.name
	return &irQualPlan{token: it, name: name, result: res, args: filled, sym: owner.irImplSym(it)}
}

// methodInstHome is where a call in another file of it, an instance g
// builds of a withheld member (siblingMethodInstance), fills the
// parameters it leaves out: the accessors g builds for that instance
// (methodInstAccessors), under the instance's frame.
func (g *gen) methodInstHome(it *implItem) defaultHome {
	site := &implMemberSite{instAccessors: func() *ir.Symbol { return g.methodInstAccessors(it) }}
	return site.defaultHome(g)
}
