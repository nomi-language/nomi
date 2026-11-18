package irbuild

import (
	"slices"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// dispatchedCallPlan is the plan of the qualified call t the checker left
// to dispatch where it runs (analysis.CalleeInterface with no Impl; inside
// an instance, the record at the instance's types, calleeAt) when its
// receiver is held as an interface value: a dispatch on that value's
// run-time type through the interface function the record names
// (dispatchedMethod), built by erasedInterfacePlan. A conjunction's
// receiver enters as the member that declares the function
// (conjReceiver). Nil for any other call: one whose record names a
// function, and one whose receiver is a value of a known type, which a
// later route calls statically (an interface's default lowered for one
// implementor, a value written `as` an interface, which stays the value it
// is).
func (bl *irScalarBuilder) dispatchedCallPlan(t *ast.Call, args irQualArgs) *irQualPlan {
	d, m, at := bl.dispatchedMethod(t, args)
	if m == nil {
		return nil
	}
	if irConjKind(args.kinds[at]) {
		// `Priced.price(item)` for an `item: Priced and Costed`: the
		// receiver is a Priced value already (conjunction.go).
		v, k, ok := bl.conjReceiver(t, args.temps[at], args.kinds[at], d)
		if !ok {
			return nil
		}
		args.temps = slices.Clone(args.temps)
		args.kinds = slices.Clone(args.kinds)
		args.temps[at], args.kinds[at] = v, k
	}
	return bl.erasedInterfacePlan(t, args, d, m)
}

// dispatchedMethod is, for the call t the checker left to dispatch where
// it runs, the interface its receiver is held as (d), the function of d
// the record names (m: its Decl, found by its declaration), and the
// operand at the function's receiver (at, from the placement record). A
// nil m when the record names something else, and when the receiver is
// not held as an interface value or the interface it is held as declares
// no such function.
func (bl *irScalarBuilder) dispatchedMethod(t *ast.Call, args irQualArgs) (d *ifaceDef, m *ifaceMethod, at int) {
	if !args.ok {
		return nil, nil, -1
	}
	c := bl.g.calleeAt(t)
	im, ok := c.Decl.(*ast.InterfaceMethod)
	if c.Kind != analysis.CalleeInterface || c.Impl != nil || !ok {
		return nil, nil, -1
	}
	at = bl.g.receiverArg(t, im)
	if at < 0 || at >= len(args.kinds) {
		return nil, nil, -1
	}
	for _, k := range conjMembers(args.kinds[at]) {
		if m := bl.g.recordedMethod(k.iface, c); m != nil {
			return k.iface, m, at
		}
	}
	return nil, nil, -1
}

// receiverArg is the index of the operand of t at the receiver of the
// interface function im, from the checker's placement of t's arguments
// (callPlan); -1 when im takes no receiver or no operand fills it.
func (g *gen) receiverArg(t *ast.Call, im *ast.InterfaceMethod) int {
	recv := selfShapeOf(im.Params, im.ReturnTypeExpr).recvAt()
	if recv < 0 || g.resolvedCallOf(t) == nil {
		return -1
	}
	plan, ok := g.callPlan(t, len(im.Params))
	if !ok {
		return -1
	}
	return slices.Index(plan.slots, recv)
}

// recordedMethod is d's function the record c names: its Decl, the same
// std function in another parse of its module (sameDecl), or, for a std
// interface's def (stdOrigin), the function its module declares at the
// Decl's position, as sameImplBlock matches a block: the def is resolved
// from the shared stdlib's parse of the module when it is first built, and
// a later check of the module's bodies parses it again. Nil when d declares
// no such function.
func (g *gen) recordedMethod(d *ifaceDef, c analysis.Callee) *ifaceMethod {
	im, ok := c.Decl.(*ast.InterfaceMethod)
	if d == nil || !ok {
		return nil
	}
	for _, m := range d.order {
		switch {
		case m.decl == nil:
		case m.decl == im, sameDecl(c.Decl, m.decl, c.Std, g.stdFuncIn(c.Std, m.decl)):
			return m
		case d.stdOrigin != "" && d.stdOrigin == c.Std.Module && m.decl.Line == im.Line && m.decl.Col == im.Col:
			return m
		}
	}
	return nil
}

// erasedInterfacePlan dispatches on an erased receiver: the table keyed by
// the receiver's box, every self-typed operand opened with `.V`, and every
// other operand already the method's parameter kind. The receiver is a
// temporary like any operand, so an impure final receiver (an app-field
// read) needs no forcing. A sibling file's interface dispatches through the
// declaring unit's method symbol (irIfaceMethodSym), which is the key its
// impls are recorded under. Another interface's existential declines.
func (bl *irScalarBuilder) erasedInterfacePlan(t *ast.Call, args irQualArgs, d *ifaceDef, m *ifaceMethod) *irQualPlan {
	recvAt := m.shape.recvAt()
	var filled *irQualArgs
	if args.ok && len(args.temps) == len(t.Args) && m.decl != nil && len(m.decl.Params) == len(m.params) &&
		namedArgNode(t.Args) == nil && bl.g.leavesDefaults(t, len(m.params)) {
		// `Named.greet(n)` omitting a defaulted parameter: the default of
		// the function that runs, chosen by dispatch on the receiver as
		// the function is (ifaceslotdispatch.go). Each written operand
		// goes to the slot the record gives it, so a trailing callback
		// skips a defaulted parameter before it.
		plan, _ := bl.g.callPlan(t, len(m.params))
		recvArg := slices.Index(plan.slots, recvAt)
		if recvArg < 0 {
			return nil
		}
		kinds := make([]kind, len(m.params))
		for i := range kinds {
			if m.shape.selfTyped(i) {
				kinds[i] = args.kinds[recvArg]
				continue
			}
			kinds[i] = m.params[i]
		}
		temps := make([]ir.Temp, len(kinds))
		mobile := make([]bool, len(kinds))
		for i := range temps {
			temps[i], mobile[i] = ir.NoTemp, true
		}
		for i, slot := range plan.slots {
			temps[slot] = args.temps[i]
			if i < len(args.mobile) {
				mobile[slot] = args.mobile[i]
			}
		}
		if !bl.fillCallDefaults(t, kinds, temps, nil, bl.g.slotDispatchHome(d, m, recvAt)) {
			return nil
		}
		full := irQualArgs{temps: temps, kinds: kinds, mobile: mobile, ok: true}
		filled, args = &full, full
	}
	if !m.dispatchable() || len(args.kinds) != len(m.params) ||
		(!irCallableValueKind(m.result) && m.result != kindUnit) {
		return nil
	}
	sym := bl.g.irIfaceMethodSym(d, m)
	if sym == nil {
		return nil
	}
	payload := make([]bool, len(args.kinds))
	for i, k := range args.kinds {
		if m.shape.selfTyped(i) {
			if k.tag != tagIface || k.iface != d {
				return nil
			}
			payload[i] = true
			continue
		}
		if k != m.params[i] || !irCallOperandKind(k) {
			return nil
		}
	}
	return &irQualPlan{token: m, name: d.nomi + "." + m.name, result: m.result, dispatch: true, dispatchAt: recvAt, args: filled, sym: sym}
}

// concreteInterfacePlan uses the method's self position and the local
// implementation index. An erased receiver takes erasedInterfacePlan.
func (bl *irScalarBuilder) concreteInterfacePlan(t *ast.Call, args irQualArgs, d *ifaceDef, method string) *irQualPlan {
	m := d.methods[method]
	if !args.ok || (m == nil && !d.useSiteOnly) {
		return nil
	}
	recvAt := 0
	if m != nil {
		recvAt = m.shape.recvAt()
	}
	// A generic interface (`Announcer<T>`) records no dispatch table, but a
	// call whose first operand is a concrete implementing type reaches that
	// type's impl item exactly as a plain interface's does; the item's own
	// signature is checked against the operands below.
	var recv kind
	switch ds := bl.g.defaultSelf; {
	case recvAt < 0 && m != nil && ds != nil && ds.iface == d:
		// `I.make(0)` in a default of I: no operand names the implementor,
		// and the default is being lowered for exactly one, so the call is
		// that implementor's own.
		recv = ds.recv
	case recvAt < 0 || recvAt >= len(args.kinds):
		return nil
	default:
		recv = args.kinds[recvAt]
	}
	if irConjKind(recv) && recvAt >= 0 && recvAt < len(args.temps) {
		// `Priced.price(item)` for an `item: Priced and Costed`: the
		// receiver is a Priced value already (conjunction.go).
		v, k, ok := bl.conjReceiver(t, args.temps[recvAt], recv, d)
		if !ok {
			return nil
		}
		args.temps = slices.Clone(args.temps)
		args.kinds = slices.Clone(args.kinds)
		args.temps[recvAt], args.kinds[recvAt], recv = v, k, k
	}
	if recv.tag == tagIface {
		if inst := recv.iface; inst != nil && inst.instOf != nil && inst.instOf == d.decl {
			// `Gets.got(h)` for an `h: Gets<String>`: the instance's table.
			d, m = inst, inst.methods[method]
		}
		if m == nil {
			return nil
		}
		return bl.erasedInterfacePlan(t, args, d, m)
	}
	if p := bl.defaultInstImplPlan(t, args, d, method, recv); p != nil {
		// `area(s)` or `Shape.area(s)` in this file's default, lowered for
		// another file's implementing type: that block's own function.
		return p
	}
	impl := bl.g.implsByIface[bl.g.implsKey(d)][recv]
	if impl == nil {
		if p := bl.stdRecvIfacePlan(t, args, d, method, recv); p != nil {
			// `Show.show([1, 2])`: an impl over a std container.
			return p
		}
		if defs := bl.g.instImpls[bl.g.implsKey(d)][recv]; len(defs) > 0 {
			// `Holds.holds(b, 1)` where Box implements Holds at several
			// type arguments: the call's own.
			impl, _ = bl.pickInstImpl(t, defs, method)
		}
	}
	if impl == nil {
		if p := bl.callerImplPlan(t, args, d.nomi, method, recv); p != nil {
			return p
		}
		if p := bl.stdIfacePlan(t, args, d.nomi, method); p != nil {
			return p
		}
		if recv.tag == tagNamed && recv.def != nil && d.decl != nil {
			// A sibling file's impl of this interface for a sibling type:
			// `Loud.say(things.quiet(3))`.
			return bl.qualSiblingIfaceImplPlan(t, args, recv.def, method, d.decl.Name)
		}
		return nil
	}
	if !impl.lowerable {
		return nil
	}
	it := impl.items[method]
	if it == nil {
		it = bl.genericMethodItem(t, impl, method)
	}
	if it == nil || !it.lowerable || irImplSource(it) == nil {
		return nil
	}
	var filled *irQualArgs
	if bl.g.leavesDefaults(t, len(it.params)) {
		// `Announcer.announce(b)` omitting a defaulted parameter.
		if namedArgNode(t.Args) != nil {
			return nil
		}
		full, ok := bl.filledOperands(t, args, it.params, irImplSource(it).Params, defaultHome{})
		if !ok {
			return nil
		}
		filled = &full
		args = full
		t = &ast.Call{Func: t.Func, Args: make([]ast.Node, len(full.temps)), Line: t.Line, Col: t.Col}
	}
	if !bl.qualSignature(t, args, it.params, it.result) {
		return nil
	}
	return &irQualPlan{token: it, name: d.nomi + "." + method, result: it.result, args: filled}
}

// callerImplPlan is, inside a std generic instance built for a program, the
// program's own impl of iface for a receiver the program declares:
// `Maybe.hash<Written>`'s derived body calls `Hashable.hash(w)`, and the impl
// is the user's `impl Hashable for Written`. The instance interns the
// program's kinds in the calling gen's tables, so the receiver is the kind
// that gen's impl index is keyed by; the call names the impl's body by the
// symbol its declaring gen interned.
func (bl *irScalarBuilder) callerImplPlan(t *ast.Call, args irQualArgs, iface, method string, recv kind) *irQualPlan {
	s := bl.g.stdInsts
	if s == nil || s.caller == nil || s.caller == bl.g || bl.g.stdModule == "" ||
		recv.tag != tagNamed || recv.def == nil || recv.def.decl == nil {
		return nil
	}
	var og *gen
	var d *implDef
	gens := []*gen{s.caller}
	if s.caller.reg != nil {
		gens = append(gens, s.caller.reg.gens...)
	}
	for _, g := range gens {
		if g == nil {
			continue
		}
		if impl := g.implsByIface[iface][recv]; impl != nil {
			og, d = g, impl
			break
		}
	}
	if d == nil && recv.def.foreign != "" {
		// `io.print(a.make())` where `a.Point` is declared, and its Display
		// implemented, in another file: the caller holds a MIRROR of Point,
		// and the impl is registered in the declaring file's gen against the
		// declaration's own def. The two share the declaration node.
		og, d = mirroredImpl(gens, iface, recv.def)
		if recv.def.instOrigin != nil {
			// A generic instance: every instantiation shares that node,
			// so the owner's instance def names the impl.
			og, d = s.caller.instanceImpl(recv.def, iface, method)
		}
	}
	if d == nil && recv.def.instOrigin == nil {
		// The impl is in a third file, neither the type's nor the
		// caller's, registered against that file's mirror of the type: a
		// REPL input that derives for an earlier input's type, instantiated
		// at by a later input (callerKindIface found it the same way).
		og, d = implForDecl(gens, iface, recv.def.decl)
	}
	if d == nil || !d.lowerable {
		return nil
	}
	return bl.callerItemPlan(t, args, og, d.items[method], iface+"."+method)
}

// callerItemPlan is the call t, inside a std generic instance built for a
// program, of it, an impl function og, one of the program's gens,
// registered: named by the symbol og interned for it, over the kinds the
// calling gen names its parameters and result by, which are the kinds the
// instance's operands carry. name names the call.
func (bl *irScalarBuilder) callerItemPlan(t *ast.Call, args irQualArgs, og *gen, it *implItem, name string) *irQualPlan {
	s := bl.g.stdInsts
	if s == nil || s.caller == nil || s.caller == bl.g || bl.g.stdModule == "" {
		return nil
	}
	if it == nil || it.impl == nil || !it.impl.lowerable || !it.lowerable || irImplSource(it) == nil || len(it.params) != len(args.kinds) {
		return nil
	}
	params, result := it.params, it.result
	if og != s.caller {
		// The declaring gen's kinds, named in the caller's tables, which are
		// the kinds this instance's operands carry.
		params = make([]kind, len(it.params))
		for i, p := range it.params {
			ip, ok := s.caller.importKind(p)
			if !ok {
				return nil
			}
			params[i] = ip
		}
		r, ok := s.caller.importKind(it.result)
		if !ok {
			return nil
		}
		result = r
	}
	if !bl.qualSignature(t, args, params, result) {
		return nil
	}
	return &irQualPlan{token: it, name: name, result: result, sym: og.irCalleeSym(it, it.impl.recv.nomi()+"."+it.name)}
}

// implForDecl is the one impl of iface any of gens registers for a
// non-generic type declaration decl, under whichever def of it, or nil when
// none or more than one does.
func implForDecl(gens []*gen, iface string, decl ast.Node) (*gen, *implDef) {
	var og *gen
	var found *implDef
	for _, g := range gens {
		if g == nil {
			continue
		}
		for recv, impl := range g.implsByIface[iface] {
			if recv.def == nil || recv.def.decl != decl || recv.def.instOrigin != nil || impl == found {
				continue
			}
			if found != nil {
				return nil, nil
			}
			og, found = g, impl
		}
	}
	return og, found
}

// mirroredImpl finds the impl of iface registered for the declaration a
// mirror def names, in the gen that declares it.
func mirroredImpl(gens []*gen, iface string, mirror *typeDef) (*gen, *implDef) {
	if mirror.decl == nil {
		return nil, nil
	}
	// The instances of one generic declaration share its node, so more than
	// one receiver can match. The def the mirror copies (ownerDef), or one
	// spelled as the mirror is, is the answer; otherwise only a single match
	// is, so the choice never rides on map iteration order.
	for _, g := range gens {
		if g == nil {
			continue
		}
		var only *implDef
		matches := 0
		for recv, impl := range g.implsByIface[iface] {
			if recv.def == nil || recv.def.foreign != "" || recv.def.decl != mirror.decl {
				continue
			}
			if recv.def == mirror.ownerDef || recv.def.nomi == mirror.nomi {
				return g, impl
			}
			only = impl
			matches++
		}
		if matches == 1 {
			return g, only
		}
		if matches > 1 {
			return nil, nil
		}
	}
	return nil, nil
}

// foreignIfacePlan selects this module's impl of an interface declared
// elsewhere, `ToJson.to_json(user)` for a derived `impl ToJson for User`.
// Only a single exact fit is planned. A non-nil decl is the interface's
// declaration, which an impl's header must name (implsInterface).
//
// A call with no arguments has no operand to select an impl by:
// `FromJson.from_missing<Uuid>()`, as a derived FromJson decodes a missing
// field, names its type only as a type argument. Any one impl whose method
// fits would be a guess at a type the call does not name, so none is planned
// and the caller selects by the type argument (kindImplCall).
func (bl *irScalarBuilder) foreignIfacePlan(t *ast.Call, args irQualArgs, owner, method string, decl ast.Node) *irQualPlan {
	byRecv, known := bl.g.implsByIface[owner]
	if !known || owner == "" || !args.ok || len(args.kinds) == 0 || bl.g.iterOwns(owner) {
		return nil
	}
	for _, k := range args.kinds {
		if k.tag == tagIface {
			return nil
		}
	}
	var chosen *implItem
	impls := bl.g.implOrder
	if r := args.kinds[0]; r.tag == tagNamed && r.def != nil && r.def.genericOf != nil {
		// `Display.to_string(b)` over a `Box<Int>`: an impl on a generic
		// receiver is registered per instance (registerInstanceImpls) and
		// implOrder does not hold it.
		impls = append(bl.g.implsOf(r), impls...)
	}
	for _, d := range impls {
		if d.ifaceName != owner || !d.lowerable || byRecv[d.recv] != d {
			continue
		}
		if decl != nil && !implsInterface(bl.g, d.decl, decl) {
			continue
		}
		it := d.items[method]
		if it == nil || !bl.qualSignature(t, args, it.params, it.result) {
			continue
		}
		if chosen != nil {
			return nil
		}
		chosen = it
	}
	if chosen == nil || !chosen.lowerable || irImplSource(chosen) == nil {
		return nil
	}
	return &irQualPlan{token: chosen, name: owner + "." + method, result: chosen.result}
}

// stdIfacePlan selects a stdlib interface method by its first argument's kind
// and plans the call to its retained body or approved runtime host.
func (bl *irScalarBuilder) stdIfacePlan(t *ast.Call, args irQualArgs, iface, method string) *irQualPlan {
	g := bl.g
	spelling := iface + "." + method
	if g.std == nil || !args.ok || len(args.kinds) == 0 || len(g.std.byType[spelling]) != 0 {
		return nil
	}
	byRecv, isIface := g.std.byIface[spelling]
	if !isIface {
		return nil
	}
	f := stdPick(byRecv[args.kinds[0]], args.kinds)
	p := bl.stdFuncPlan(t, args, f)
	if p == nil {
		p = bl.shadowedIfacePlan(t, args, f)
	}
	return p
}

// shadowedIfacePlan plans an interface-qualified call to a std impl that an
// inherent method of the same spelling shadows (`Display.to_string(bytes)`
// beside the inherent `Bytes.to_string`). The shadow decides what
// `Bytes.to_string` names, and an interface qualifier names the impl
// unambiguously; its retained body has its own declaration symbol.
func (bl *irScalarBuilder) shadowedIfacePlan(t *ast.Call, args irQualArgs, f *stdFunc) *irQualPlan {
	if f == nil || f.why != shadowedByInherent || f.iface == "" {
		return nil
	}
	if f.canon != nil {
		f = f.canon
	}
	if f.irBody == nil {
		return nil
	}
	if !bl.qualSignature(t, args, f.params, f.result) {
		return nil
	}
	return &irQualPlan{token: f, name: f.iface + "." + f.name, result: f.result, sym: f.irBody.Sym()}
}
