package irbuild

import (
	"slices"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// A call to a generic `fn` another user file declares: `span.ident(4)`, or
// `ident(4)` after `import span.{ident}`.
//
// The instance is built where the declaration lives, by the declaring file's
// gen, as an instance of another file's generic TYPE is (foreigngeneric.go):
// the body resolves its names in its own file's scope, so only that file's gen
// can lower it. The call site reads the checker's instantiated signature in
// its own kinds, where a type parameter of an enclosing instance still
// resolves, and hands those kinds to the owner through importKind. The owner
// solves its template's type arguments against its own annotations and
// interns the instance in its own table (resolveMonoInstance), and the call
// site translates the instance's signature back, as siblingSignature does for
// a monomorphic `fn`. The call names the instance's symbol in the owner's
// table, which is how a cross-file call links (irSiblingCalleeSym).
//
// The owner may have finished its own module walk before a later file asks
// for an instance, so GenerateIR builds late instances once every walk is
// done (irFlushLateInstances).

// siblingGenericInstance resolves the call t to unit `to`'s generic `fn` f:
// the instance's parameter and result kinds in this gen, and its callee
// symbol. ok is false when the owner cannot build the instance.
func (g *gen) siblingGenericInstance(t *ast.Call, to int, f *fileFunc) ([]kind, kind, *ir.Symbol, bool) {
	no := func() ([]kind, kind, *ir.Symbol, bool) { return nil, kindInvalid, nil, false }
	if f == nil || !f.generic || f.decl == nil || g.reg == nil || to < 0 || to >= len(g.reg.gens) {
		return no()
	}
	owner := g.reg.gens[to]
	if owner == nil || owner == g {
		return no()
	}
	sig := owner.funcs[f.decl.Name]
	if sig == nil || sig.decl != f.decl {
		return no()
	}
	tpl := owner.irMonoTemplate(sig)
	if tpl == nil || len(t.Args) > len(tpl.decl.Params) {
		return no()
	}
	// A call may omit defaulted parameters or name its arguments: the
	// checker's instantiated signature has every parameter either way.
	here, result, ok := g.checkedMonoCallKinds(t, len(tpl.decl.Params))
	if ok {
		return g.siblingInstanceAt(owner, tpl, f, here, result)
	}
	// A hole the checker left open (`cnt([])`): filled here, as a call to
	// this file's own generic is (checkedMonoTypeArgsFilled), and solved
	// in the owner.
	args, ok := g.solveFilled(t, tpl, func(tpl *monoTemplate, here []kind, result kind) ([]kind, bool) {
		return g.siblingSolve(owner, tpl, here, result)
	})
	if !ok {
		return no()
	}
	return g.siblingResolve(owner, tpl, f, args)
}

// siblingGenericRef is siblingGenericInstance for a REFERENCE to unit `to`'s
// generic `fn` f (`Iter.map(xs, span.ident)`): the instance the checker
// instantiated the reference at (funcref.go's checkedRefKinds).
func (g *gen) siblingGenericRef(ref ast.Node, to int, f *fileFunc) ([]kind, kind, *ir.Symbol, bool) {
	no := func() ([]kind, kind, *ir.Symbol, bool) { return nil, kindInvalid, nil, false }
	if f == nil || !f.generic || f.decl == nil || g.reg == nil || to < 0 || to >= len(g.reg.gens) {
		return no()
	}
	owner := g.reg.gens[to]
	if owner == nil || owner == g {
		return no()
	}
	sig := owner.funcs[f.decl.Name]
	if sig == nil || sig.decl != f.decl {
		return no()
	}
	tpl := owner.irMonoTemplate(sig)
	if tpl == nil {
		return no()
	}
	here, result, ok := g.checkedRefKinds(ref, len(tpl.decl.Params))
	if !ok {
		return no()
	}
	return g.siblingInstanceAt(owner, tpl, f, here, result)
}

// siblingInstanceAt asks owner for the instance of tpl at the parameter and
// result kinds here, which are this gen's, and translates its signature back.
func (g *gen) siblingInstanceAt(owner *gen, tpl *monoTemplate, f *fileFunc, here []kind, result kind) ([]kind, kind, *ir.Symbol, bool) {
	args, ok := g.siblingSolve(owner, tpl, here, result)
	if !ok {
		return nil, kindInvalid, nil, false
	}
	return g.siblingResolve(owner, tpl, f, args)
}

// siblingSolve solves owner's template tpl at the parameter and result
// kinds here, which are this gen's: the type arguments, in owner's kinds.
func (g *gen) siblingSolve(owner *gen, tpl *monoTemplate, here []kind, result kind) ([]kind, bool) {
	there := make([]kind, len(here))
	for i, k := range here {
		ik, ok := owner.importKind(k)
		if !ok {
			return nil, false
		}
		there[i] = ik
	}
	// kindInvalid: sentinel — an open result solves nothing on either side.
	if result != kindInvalid {
		ik, ok := owner.importKind(result)
		if !ok {
			return nil, false
		}
		result = ik
	}
	return owner.monoSolve(tpl, there, result)
}

// siblingResolve is owner's instance of tpl at args, its signature
// translated back into this gen's kinds.
func (g *gen) siblingResolve(owner *gen, tpl *monoTemplate, f *fileFunc, args []kind) ([]kind, kind, *ir.Symbol, bool) {
	no := func() ([]kind, kind, *ir.Symbol, bool) { return nil, kindInvalid, nil, false }
	// The chain is measured from the caller's instance, so two files whose
	// generics instantiate each other at growing arguments still meet
	// monoInstCap.
	prevDepth := owner.monoDepth
	owner.monoDepth = g.monoDepth
	inst, why, _ := owner.resolveMonoInstance(tpl, args, f.decl.Name)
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
	it := impl.items[method]
	if it == nil || !it.lowerable || irImplSource(it) == nil || len(it.params) < len(t.Args) {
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
	if len(t.Args) < len(params) {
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
		temps, slots, mobile, ok := slottedOperands(t, args, params, fd.Params)
		if !ok {
			return nil
		}
		// An interface default the block inherits: callDefaults fills its
		// parameter defaults under the interface's file's names, whichever
		// file declares the block (ifaceslotdefault.go).
		inherited := false
		if len(slots) > 0 {
			_, inherited = g.ifaceParamDefault(fd.Params[slots[0]].Default)
		}
		if !inherited && !bl.siblingDefaultsAgree(&fileFunc{name: method, params0: fd.Params}, owner, slots) {
			// A default naming what this file cannot: the declaring gen
			// builds an accessor for each, at this instance's type
			// arguments (instimplaccessor.go).
			name := impl.recv.nomi() + "." + it.name
			callee := owner.instImplAccessorsFor(impl, it, name)
			if callee == nil || !bl.siblingFill(t, owner, callee, instImplDecl(fd, name), params, temps, mobile) {
				return nil
			}
			full := irQualArgs{temps: temps, kinds: append([]kind(nil), params...), mobile: make([]bool, len(temps)), ok: true}
			if !bl.qualSignature(&ast.Call{Func: t.Func, Args: make([]ast.Node, len(temps)), Line: t.Line, Col: t.Col}, full, params, result) {
				return nil
			}
			return &irQualPlan{token: it, name: name, result: result, sym: owner.irCalleeSym(it, name), args: &full}
		}
		if unit := slices.Index(g.reg.gens, owner); unit >= 0 && owner != g && !inherited {
			defer g.lowerNamesFrom(unit)()
		}
		if !bl.callDefaults(&fnSig{decl: fd, params: params}, temps) {
			return nil
		}
		full := irQualArgs{temps: temps, kinds: append([]kind(nil), params...), mobile: make([]bool, len(temps)), ok: true}
		filled = &full
		args = full
		t = &ast.Call{Func: t.Func, Args: make([]ast.Node, len(temps)), Line: t.Line, Col: t.Col}
	}
	if !bl.qualSignature(t, args, params, result) {
		return nil
	}
	name := impl.recv.nomi() + "." + it.name
	return &irQualPlan{token: it, name: name, result: result, sym: owner.irCalleeSym(it, name), args: filled}
}

// siblingMethodInstance is the instance owner builds of block d's withheld
// member w for the call t, read in this gen's kinds and imported into the
// owner's. A call whose checked signature left a type argument open is
// instantiated at the holes filled (filledMethodInstance).
func (g *gen) siblingMethodInstance(t *ast.Call, owner *gen, d *implDef, method string, w withheldMember) *implItem {
	if len(w.tps) == 0 {
		// kindInvalid: sentinel — a member with no type parameters of its own solves nothing.
		return owner.methodInstance(d, method, w, nil, kindInvalid)
	}
	if here, res, ok := g.checkedMonoCallKinds(t, len(w.params)); ok {
		there := make([]kind, len(here))
		for i, k := range here {
			ik, ok := owner.importKind(k)
			if !ok {
				return nil
			}
			there[i] = ik
		}
		// kindInvalid: sentinel — a result the checker left open solves nothing.
		result := kindInvalid
		// kindInvalid: sentinel — checkedMonoCallKinds' open result.
		if res != kindInvalid {
			ik, ok := owner.importKind(res)
			if !ok {
				return nil
			}
			result = ik
		}
		if it := owner.methodInstance(d, method, w, there, result); it != nil {
			return it
		}
	}
	if ft := g.checkedCallSignature(t); ft != nil && irUnsolvedType(ft) {
		// `boxes.Box.flat(Box.Full(None))`.
		return g.filledMethodInstance(owner, d, method, w, ft)
	}
	return nil
}

// siblingMethodPlan resolves a call to a generic impl function another file
// declares (`leaf.Box.ident(6)`, `Wrap.map(w, f)` over another file's
// `Wrap<Int>`): block d of owner withheld it (implDef.withheldMember), so the
// owner builds the instance, as siblingGenericInstance has it build a generic
// `fn`. The call site reads the checker's instantiated signature in its own
// kinds and hands them to the owner through importKind; the owner solves the
// member's type parameters against its own annotations (methodInstance),
// interns the instance in its own table and queues its body, which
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
	if args.ok && len(args.temps) < len(params) {
		// `Box.pad("p")` omitting a parameter the declaring file defaults,
		// filled as qualSiblingIfaceImplPlan fills a monomorphic member's.
		if namedArgNode(t.Args) != nil {
			return nil
		}
		f := &fileFunc{name: method, params0: w.params, defaults: true}
		name := d.recv.nomi() + "." + it.name
		site := &implMemberSite{fn: f, symName: name, instAccessors: func() *ir.Symbol { return owner.methodInstAccessors(it, name) }}
		full, ok := bl.siblingDefaultArgs(t, args, site, params, owner)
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
	return &irQualPlan{token: it, name: name, result: res, args: filled, sym: owner.irCalleeSym(it, name)}
}
