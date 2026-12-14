package irbuild

import (
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// A program's boot, the application-field reads (`App.field`) and `with`
// overrides against the app it publishes, and dispatch on an erased field
// value.
//
// irBootRetain builds an entry file's boot as an ordinary `ir.Func` taking
// a Startup and answering its declared `Result<App, E>`: an `Ok` publishes the app, and an `Err` is rendered by the boot's
// `boot failure` function (mainfailure.go) and fails the run or the case;
// `irbuild.go` records the entry unit's boot on its module with `ir.Module.SetBoot`,
// retained or not, so a VM can refuse a program whose boot it cannot run.
//
// A Context is a retained value kind: `Context.root()`, a field of the
// declared result struct and `Context.with_timeout` make, pass or derive one;
// every other Context operation keeps its boundary. A field of a local interface's
// type takes a concrete value that
// is erased to the interface's existential. A `try` in the body propagates to
// the boot's own Result, as in any function; a `defer` there is the app's
// cleanup, which the VM hands to rt when boot answers (vm.deferToBootCleanup).
//
// The entry boot a `group`'s `boot` line calls is the same function,
// recorded on the test file's module with `ir.Module.AddTestBoot`; the VM
// starts it with `Machine.BootTest` (irtestgroup.go), and an app-field read in
// a function its cases call reads that app. A test that calls an entry boot
// as an ordinary function records it the same way (irNoteBootCall): the VM
// runs every activation of a recorded boot on a boot frame and hands its
// deferred calls to the case's cleanup, but publishes nothing for a call.
//
// Outside boot, a read is a RefAppField. A `with` statement lowers to a
// Store that holds for the rest of the activation; a block other than the
// activation's own body reads the scope in force before its first `with` and
// restores it with a StoreScope at its exit (irdefer.go's irWithScope). The
// Context field is read as a RefContext, the active execution context, and
// rebound by a StoreContext with a floor, context entry and deadline release.
// A field of a local interface's type is
// read as its existential, written by
// erasure (irErases), and consumed by an erased dispatch (irinterfacecall.go),
// whose bodies `irRecordImpls` lists on the module for the VM.

// irContextKind reports the prelude Context kind.
func irContextKind(k kind) bool {
	return k == stdHostOriginKind("std/context", "Context")
}

// irDynamicKind reports std/dynamic's Dynamic. Its value is an rt.Dynamic,
// and only host calls look inside it.
func irDynamicKind(k kind) bool {
	return k == stdHostOriginKind("std/dynamic", "Dynamic")
}

// irBootStructKind is a boot result declaration: a struct whose fields hold
// retained values, including the Context, task and channel handles and
// supervisors, an interface's existential, or a function value
// (irAppFieldKind).
func irBootStructKind(d *typeDef) bool {
	if d == nil || d.isEnum || d.isDistinct || !d.lowerable || len(d.fields) == 0 {
		return false
	}
	for i := range d.fields {
		f := &d.fields[i]
		if f.boxed || !irAppFieldKind(f.k) {
			return false
		}
	}
	return true
}

// irAppFieldKind is the kind an application field may hold: a retained
// value, Unit, an interface's existential, or a function value whose inputs
// and output the callable domain holds (`steps: (Int) -> Int`). A function
// field is read, written and called as a struct's function field is.
func irAppFieldKind(k kind) bool {
	return k == kindUnit || irRetainedValueKind(k) || irHeldKind(k) || (k.tag == tagFunc && irCallableValueKind(k))
}

// irBootRecordKind is an anonymous record a boot may answer: every field a
// retained value, a Context among them as the analyzer requires.
func irBootRecordKind(k kind) bool {
	if k.tag != tagAnonStruct || k.comp == nil || len(k.comp.names) == 0 || len(k.comp.names) != len(k.comp.parts) {
		return false
	}
	for _, p := range k.comp.parts {
		if !irAppFieldKind(p) {
			return false
		}
	}
	return true
}

// irExistentialKind is an interface's existential, a local interface's or a
// sibling file's. A value of it is the concrete value itself in the VM, and a
// call through it dispatches on that value's type (irIfaceMethodSym).
func irExistentialKind(k kind) bool {
	return k.tag == tagIface && k.iface != nil
}

// irErases reports whether a value of kind have enters a position of
// existential kind want by erasure: a declared, non-enum type with a
// lowered impl of the interface. haveType is the checker's type have was
// read from, nil where the caller has none, which a dispatch entry the
// answer builds is built for (stdProgBinds).
func (g *gen) irErases(want, have kind, haveType analysis.Type) (erases bool) {
	if irConjKind(have) {
		// Widening a conjunction to a member or to fewer members.
		return conjHolds(have, want)
	}
	if irConjKind(want) {
		return !irExistentialKind(have) && g.conjErases(want, have, haveType)
	}
	if irExistentialKind(want) && (irStdDisplayExistential(want) || isStdDebug(want.iface)) && irShapeHoldsBoxedEnum(have) {
		// A container, tuple or record holding an `embeds` enum's values
		// enters std's Display or Debug boxed (irStdBoxPlan).
		return false
	}
	if irStdDisplayExistential(want) && (irDisplayErasedScalar(have) || g.irDisplayErasedNamed(want, have)) {
		// A value held as std Display's existential: the erased rendering
		// answers a scalar's own Display text and calls a declared type's
		// retained impl (vm.displayErased).
		return true
	}
	if irStdDisplayExistential(want) && g.irDisplayErasedContainer(want, have) {
		// A list, vector or map (`a: Display = [1, 2]`): its Display text is
		// its shape around each element's Display text, which the erased
		// rendering answers structurally, each element of a declared type
		// through its own retained impl (vm.displayShape).
		return true
	}
	if irStdDisplayExistential(want) && g.irDisplayInstanceContainer(have, haveType) {
		// Any other std container with a Display (`e: Display = Some(3)`):
		// its box names std's impl instantiated at its kind (irStdBoxPlan).
		return true
	}
	if irStdDisplayExistential(want) && irStdGenericInstance(have) {
		// An instance of a std generic type (`Route<Unit>`): std's shared
		// lowering records no impl under this instance's key, so the value
		// enters boxed, naming a thunk that calls its Display (irStdBoxPlan).
		return false
	}
	if irExistentialKind(want) && isStdDebug(want.iface) && (irRetainedTupleKind(have) || irRetainedRecordKind(have)) {
		// Every type implements Debug: a tuple or an anonymous record held
		// as std's Debug renders by its shape, its parts through the bodies
		// their types name (existentialDebugImpls).
		return true
	}
	if irStdStructExistential(want) {
		// std's universal Struct: every declared struct and anonymous
		// record implements it structurally, and the VM holds the value.
		return (have.tag == tagNamed && have.def != nil && !have.def.isEnum && !have.def.isDistinct &&
			irRetainedValueKind(have)) || (have.tag == tagAnonStruct && irRetainedRecordKind(have))
	}
	if _, scalar := irDispatchScalarName(have); scalar {
		// A builtin scalar with a local impl (`impl Numberish for Int`): the
		// VM dispatches on the scalar's own type name (vm.runtimeTypeName).
		return irExistentialKind(want) && g.implements(want.iface, have, haveType)
	}
	erases = irExistentialKind(want) && have.tag == tagNamed && have.def != nil && (!have.def.isEnum || irDispatchEnum(have.def)) &&
		irRetainedValueKind(have) && g.implements(want.iface, have, haveType)
	if erases && have.def.genericOf != nil {
		// An instance of a generic struct (`Box<Int>`) is held erased: its
		// impls are recorded under its instance key (irInstanceImpls), so
		// a dispatch or an erased Display rendering finds this instance's
		// body and not another's.
		if g.erasedInstances == nil {
			g.erasedInstances = map[kind]bool{}
		}
		g.erasedInstances[have] = true
		if g.reg != nil {
			g.reg.markErased(have.def)
		}
	}
	return erases
}

// irStdGenericInstance reports whether k is a program's view of an instance
// of a generic type std declares (`Route<Unit>`, a mirror of std/http's).
func irStdGenericInstance(k kind) bool {
	return k.tag == tagNamed && k.def != nil && k.def.genericOf != nil && k.def.preludeOf == nil &&
		strings.HasPrefix(k.def.foreign, "std/")
}

// irDispatchEnum reports whether d is an enum a dispatch can select an impl
// for by the type its values carry: every value is an enum record whose
// descriptor names d (vm.implOf). A prelude enum's values are rt's own, and
// a value widened into an `embeds` variant is the embedded struct itself,
// which names the struct.
func irDispatchEnum(d *typeDef) bool {
	if d == nil || !d.isEnum || d.preludeOf != nil {
		return false
	}
	for _, v := range d.variants {
		if v.embeds != nil || v.kind == "embedded" {
			return false
		}
	}
	return true
}

// irDisplayErasedContainer reports whether have is a list, vector, map,
// tuple, anonymous record, Option or Result whose every part enters
// Display's existential want itself
// (irErases), so the erased rendering can answer it structurally.
func (g *gen) irDisplayErasedContainer(want, have kind) bool {
	var parts []kind
	switch {
	case have.tag == tagList && have.comp != nil && len(have.comp.parts) == 1:
		parts = have.comp.parts
	case have.tag == tagMap && have.comp != nil && len(have.comp.parts) == 2:
		parts = have.comp.parts
	case irStructuralBoxes(have) && have.comp != nil:
		// A tuple or an anonymous record renders as its shape around each
		// part's Display text, as `"${t}"` renders it.
		parts = have.comp.parts
	case have.tag == tagNamed && have.def != nil && have.def.preludeOf != nil && have.def.isEnum:
		// An Option or a Result, whose Display is derived: its shape
		// around its payload's Display text.
		_, ps, container := stdRecvParts(have)
		if !container {
			return false
		}
		parts = ps
	default:
		elem, vector := vectorElem(have)
		if !vector {
			return false
		}
		parts = []kind{elem}
	}
	for _, p := range parts {
		// A part that is a Display value already (`(d, 2)` for `d:
		// Display`) is rendered by the erased rendering as any Display
		// value is.
		if p != want && !g.irErases(want, p, nil) {
			return false
		}
	}
	return true
}

// irErasesFields reports whether an anonymous record of kind have enters a
// position of record kind want field by field: the same field names, and each
// field either the same kind or entering its position by erasure (irErases).
// A boot answering `{logger: Console{}}` for `{logger: Logger}` is the case.
func (g *gen) irErasesFields(want, have kind) bool {
	if want.tag != tagAnonStruct || have.tag != tagAnonStruct || want.comp == nil || have.comp == nil ||
		len(want.comp.names) != len(have.comp.names) || len(want.comp.parts) != len(have.comp.parts) ||
		len(want.comp.names) != len(want.comp.parts) {
		return false
	}
	erased := false
	for i, name := range want.comp.names {
		if have.comp.names[i] != name {
			return false
		}
		w, h := want.comp.parts[i], have.comp.parts[i]
		switch {
		case w == h:
		case g.irErases(w, h, nil):
			erased = true
		default:
			return false
		}
	}
	return erased
}

// irDispatchScalarName is the type name the VM's dispatch reads off a boxed
// builtin scalar (vm.runtimeTypeName), for the scalars an existential may
// hold.
func irDispatchScalarName(k kind) (string, bool) {
	switch k {
	case kindInt:
		return "Int", true
	case kindFloat:
		return "Float", true
	case kindBool:
		return "Bool", true
	case kindString:
		return "String", true
	}
	return "", false
}

// irStdStructExistential is std's universal `Struct` interface's
// existential (`List<Struct>`'s element).
func irStdStructExistential(k kind) bool {
	return irExistentialKind(k) && k.iface.nomi == "Struct"
}

// irDisplayErasedNamed is a declared, non-generic type whose `impl Display`
// an erased Display rendering can call: the program's own (recorded by
// irRecordDisplayImpls) or a retained std body (irRecordStdDisplay).
func (g *gen) irDisplayErasedNamed(want, have kind) bool {
	if have.tag != tagNamed || have.def == nil || have.def.genericOf != nil || have.def.preludeOf != nil || !irRetainedValueKind(have) {
		return false
	}
	if g.implements(want.iface, have, nil) {
		return true
	}
	if g.std == nil {
		return false
	}
	f := stdPick(g.std.stdIfaceImpls(stdDisplay.Func("to_string"), have), []kind{have})
	if f != nil && f.canon != nil {
		f = f.canon
	}
	return f != nil && f.irBody != nil
}

// irDisplayErasedScalar is a scalar whose Display text the VM's erased
// Display rendering answers itself (vm.displayErased).
func irDisplayErasedScalar(k kind) bool {
	return k == kindInt || k == kindFloat || k == kindBool || k == kindString || isDecimalKind(k) || irByteValueKind(k)
}

// irBootRetain builds the program boot's body for the VM. The parameters are
// bound for the build under their Nomi names.
func (g *gen) irBootRetain(fd *ast.FuncDef) {
	// Every refusal below names its reason: a boot the VM finds unretained
	// reports the recorded reason for it, and one with none recorded would
	// read "no decline reason recorded".
	if fd.Body == nil || fd.ReturnTypeExpr == nil {
		g.irDeclineOpen(fd.Name)
		g.dc.note("a boot without a body or a declared result")
		return
	}
	result := g.typeOf(fd.ReturnTypeExpr)
	app, errK, isResult := g.irBootResultParts(result)
	if !isResult {
		g.irDeclineOpen(fd.Name)
		g.dc.note("a boot result that is not a Result: " + result.nomi())
		return
	}
	// A named application struct, or an anonymous record
	// (`{tag: String, execution: Context}`), whose fields the VM's boot
	// publishes by name alike.
	if !(app.tag == tagNamed && irBootStructKind(app.def)) && !irBootRecordKind(app) {
		g.irDeclineOpen(fd.Name)
		g.dc.note("a boot result whose fields are not all retained values: " + app.nomi())
		return
	}
	params := make([]kind, len(fd.Params))
	for i, p := range fd.Params {
		k := g.typeOf(p.TypeAnnotation)
		params[i] = k
	}
	sig := irFuncSig{result: result, decl: fd, name: fd.Name, origin: irFromModule}
	sh := g.irFuncShellWithCallee(fd, sig, params, g.irCalleeSym(fd, fd.Name))
	if sh == nil {
		g.irDeclineOpen(fd.Name)
		panic("irbuild: irBootRetain: irFuncShell is nil only when the result has no IR type, and the result already passed irBootStructKind/irBootRecordKind just above")
	}
	previous, previousResult := g.irBoot, g.result
	g.irBoot, g.result = true, result
	defer func() { g.irBoot, g.result = previous, previousResult }()
	g.irBodyObserve(irBodyModuleFn, true)
	g.irScalarLower(fd, sig, sh, result)
	g.irBuildBootFailure(fd, errK)
}

// irBootResultParts splits a boot's declared result, `Result<App, E>`, into
// the application kind and the error kind. ok is false for any other kind.
func (g *gen) irBootResultParts(result kind) (app, errK kind, ok bool) {
	anchor, _ := preludeSpecAnchor(preludeSpecNamed("Result"))
	if anchor == nil || result.tag != tagNamed || result.def == nil || result.def.preludeOf == nil ||
		result.def.preludeOf.spec != anchor.spec || len(result.def.preludeArgs) != 2 {
		return kindInvalid, kindInvalid, false
	}
	return result.def.preludeArgs[0], result.def.preludeArgs[1], true
}

// irDeclaresBoot reports whether this program starts an app: a program boot,
// or a boot in one of the entry's test groups. An app-field read in a
// program that starts none has nothing to find.
func (g *gen) irDeclaresBoot() bool {
	if g.reg != nil && g.reg.perFile != nil {
		if !g.reg.perFile.isEntry {
			return g.reg.perFile.entryBoots
		}
		if g.reg.perFile.entryBoots {
			// A session file that runs under an earlier file's boot.
			return true
		}
	}
	if g.bootDecl() != nil {
		return true
	}
	nodes := g.nodes
	if g.reg != nil && len(g.reg.gens) > 0 {
		if g.reg.gens[0] == nil {
			return false
		}
		nodes = g.reg.gens[0].nodes
	}
	for _, n := range nodes {
		if t, isTest := n.(*ast.TestDecl); isTest && testDeclaresBoot(t) {
			return true
		}
	}
	return false
}

func testDeclaresBoot(t *ast.TestDecl) bool {
	if t.Boot != nil {
		return true
	}
	if t.Body == nil {
		return false
	}
	for _, s := range t.Body.Stmts {
		if child, isTest := s.(*ast.TestDecl); isTest && testDeclaresBoot(child) {
			return true
		}
	}
	return false
}

// irRecordImpls records, on this unit's module, every retained impl body a
// dispatched call can select: a local interface's method implemented for a
// declared struct, distinct or enum (irDispatchEnum), keyed by the type
// identity the VM's values carry.
func (g *gen) irRecordImpls() {
	g.irRecordDisplayImpls()
	g.irRecordRowDebugImpls()
	g.irRecordKeyImpls()
	g.irRecordBoxedImpls()
	for _, d := range append(g.implOrder, g.irInstanceImpls()...) {
		typ := g.irImplDispatchTypeSym(d.recv)
		iface := implIface(d)
		if iface == nil {
			continue
		}
		for _, m := range iface.order {
			it := d.items[m.name]
			if it == nil && d.iface == nil && typ != nil && g.stdProgThunked(iface, m, d.recvType) {
				// A std interface's function the block does not write, a
				// default (`ToJson.to_json_field`) or one the receiver
				// answers by its shape (a derived `Hashable.hash`): the
				// thunk of the direct call at the receiver (stdProgThunk).
				method := g.irIfaceMethodSym(iface, m)
				if method == nil {
					continue
				}
				if fn := g.stdProgThunk(iface, m, d.recv, d.recvType, typ.Name()); fn != nil {
					g.irMod.Implement(method, typ, fn)
				} else {
					// A dispatch to it must block the program before it
					// runs (vm.NoImplementation).
					g.irMod.ImplementUnretained(method)
				}
				continue
			}
			if _, gap := d.gaps[m.name]; it == nil && !gap {
				continue
			}
			// Its instances at the type arguments dispatched calls name
			// (dispatchinst.go).
			g.irRecordDispatchInsts(d, iface, m, typ)
			method := g.irIfaceMethodSym(iface, m)
			if method == nil {
				continue
			}
			if it == nil {
				g.irMod.ImplementUnretained(method)
				g.irRecordSlotDispatch(iface, m, nil, g, nil)
				continue
			}
			fn := g.irImplSym(it)
			if g.linked && g.irMod.FuncFor(fn) == nil {
				// The kept lowering records it (programstdlink.go).
				continue
			}
			if typ == nil || g.irMod.FuncFor(fn) == nil {
				// A value of the type may reach a dispatch that finds no
				// body, which must block the program before it runs
				// (vm.NoImplementation).
				g.irMod.ImplementUnretained(method)
				g.irRecordSlotDispatch(iface, m, nil, g, nil)
				continue
			}
			g.irMod.Implement(method, typ, fn)
			// Each defaulted parameter's accessor, which a call leaving it
			// out dispatches to (ifaceslotdispatch.go).
			g.irRecordSlotDispatch(iface, m, it, g, typ)
		}
	}
	g.stdProgHeldImpls()
}

// irBuildStdDefaultThunks builds, for each of this unit's blocks of a std
// interface, the thunk of each function the block does not write and
// answers through one (stdProgThunked), which irRecordImpls records as its
// dispatch entry. It
// runs before the program's std instances are collected, since a thunk
// instantiates the default.
func (g *gen) irBuildStdDefaultThunks() {
	if g.irMod == nil {
		return
	}
	for _, d := range append(g.implOrder, g.irInstanceImpls()...) {
		iface := implIface(d)
		typ := g.irImplDispatchTypeSym(d.recv)
		if iface == nil || d.iface != nil || typ == nil || !d.lowerable {
			continue
		}
		for _, m := range iface.order {
			if d.items[m.name] == nil && g.stdProgThunked(iface, m, d.recvType) {
				g.stdProgThunk(iface, m, d.recv, d.recvType, typ.Name())
			}
		}
	}
}

// irImplDispatchTypeSym is the type symbol a dispatched call keys an impl
// for recv under, or nil when no value of recv dispatches by its own type.
func (g *gen) irImplDispatchTypeSym(recv kind) *ir.Symbol {
	if name, scalar := irDispatchScalarName(recv); scalar {
		return g.irTypes().Symbol(irScalarTypeToken{name}, name)
	}
	if recv.tag == tagNamed && recv.def != nil && (!recv.def.isEnum || irDispatchEnum(recv.def) ||
		(irBoxedEnum(recv) && g.boxedEnumDecl(recv.def))) {
		// An enum with an `embeds` variant dispatches only from a box
		// that names it (irboxed.go).
		return g.irImplTypeSym(recv)
	}
	return nil
}

// implIface is the interface d's methods dispatch through: the interface's
// def, or a std interface's built from std's declaration (stdprogiface.go).
func implIface(d *implDef) *ifaceDef {
	if d.iface != nil {
		return d.iface
	}
	return d.stdIface
}

// irScalarTypeToken identifies a builtin scalar's type symbol in the table.
type irScalarTypeToken struct{ name string }

// irInstanceTypeToken identifies the symbol an impl of one generic
// instance is recorded under, named by its instance key.
type irInstanceTypeToken struct{ key string }

// irImplTypeSym is the symbol an impl for the declared type k is recorded
// under: the declaration's own, or for an instance of a generic type its
// instance key (`main.Box<Int>`), which the VM's values carry beside the
// type name (rt.TypeDesc.Inst), so two instances' bodies stay apart.
func (g *gen) irImplTypeSym(k kind) *ir.Symbol {
	if k.def.genericOf != nil {
		if v := g.irValType(k); v != nil && v.InstanceKey() != "" {
			return g.irTypes().Symbol(irInstanceTypeToken{v.InstanceKey()}, v.InstanceKey())
		}
	}
	return g.irTypeSym(k.def)
}

// irInstanceImpls are the impl blocks registered per instance of a generic
// struct (registerInstanceImpls), which implOrder does not hold, for each
// instance this unit holds erased (erasedInstances), ordered by interface
// name, instance key and interface identity so the module's entries do not
// follow map order. An
// instance never erased is never dispatched on, and recording its impls
// would make each one reachable from every erased rendering.
func (g *gen) irInstanceImpls() []*implDef {
	type entry struct {
		key string
		d   *implDef
	}
	var entries []entry
	for key, byRecv := range g.implTable() {
		for recv, d := range byRecv {
			if d == nil || recv.def == nil || recv.def.preludeOf != nil {
				continue
			}
			if !g.erasedInstances[recv] && (g.reg == nil || !g.reg.erasedInsts[erasedKey(recv.def)]) {
				// Held erased nowhere. Another file may hold erased the
				// instance an impl written here is for.
				continue
			}
			v := g.irValType(recv)
			if v == nil || v.InstanceKey() == "" {
				continue
			}
			entries = append(entries, entry{d.ifaceName + "|" + v.InstanceKey() + "|" + key, d})
		}
	}
	sort.Slice(entries, func(i, j int) bool { return entries[i].key < entries[j].key })
	out := make([]*implDef, len(entries))
	for i, e := range entries {
		out[i] = e.d
	}
	return out
}

// irRecordDisplayImpls records every retained `impl Display` body of a
// declared type, and of each generic struct instance held erased
// (irInstanceImpls), which an erased Display rendering selects by the
// value's runtime type name or instance key (ir.Module.ImplementDisplay).
func (g *gen) irRecordDisplayImpls() {
	for _, d := range append(g.implOrder, g.irInstanceImpls()...) {
		if d.ifaceKey != stdIfaceImplKey(stdDisplay) || !d.lowerable || d.recv.tag != tagNamed || d.recv.def == nil ||
			d.recv.def.preludeOf != nil {
			continue
		}
		it := d.items["to_string"]
		if it == nil {
			// A derived Display, which renders by its shape. Erased, a
			// value of a type that holds a position an `embeds` enum fills
			// renders through the thunk whose body is `Display.to_string`
			// at the type, whose rendering knows each position's static
			// type, as the machine's walk from the value does not.
			if !irBoxedEnum(d.recv) && irHoldsBoxedEnum(d.recv) {
				if fn := g.stdRenderThunk(stdDisplay, "to_string", d.recv, d.recvType); fn != nil {
					g.irMod.ImplementDisplay(g.irImplTypeSym(d.recv), fn)
				}
			}
			continue
		}
		fn := g.irImplSym(it)
		if g.irMod.FuncFor(fn) == nil {
			continue
		}
		g.irMod.ImplementDisplay(g.irImplTypeSym(d.recv), fn)
	}
}

// irRecordRowDebugImpls records every retained HAND-WRITTEN `impl Debug` body
// of a program's declared, non-generic type (ir.Module.ImplementRowDebug),
// which an assertion's `values:` rows render such a value through. A derived
// or name-only Debug is synthesized and not recorded. A std module records
// its own where it is lowered (irRecordStdWritten).
func (g *gen) irRecordRowDebugImpls() {
	if g.stdModule != "" {
		return
	}
	for _, d := range g.implOrder {
		if d.ifaceKey != stdIfaceImplKey(stdDebug) || d.synth || !d.lowerable || d.recv.tag != tagNamed || d.recv.def == nil ||
			d.recv.def.genericOf != nil || d.recv.def.preludeOf != nil {
			continue
		}
		it := d.items["inspect"]
		if it == nil {
			continue
		}
		fn := g.irImplSym(it)
		if g.irMod.FuncFor(fn) == nil {
			continue
		}
		g.irMod.ImplementRowDebug(g.irTypeSym(d.recv.def), fn)
	}
}

// irRecordKeyImpls records every retained HAND-WRITTEN `impl Equatable` and
// `impl Hashable` body of a declared record type of this unit, a generic
// instance's among them under its instance key (irImplTypeSym), so two
// instances' bodies stay apart (ir.Module.ImplementEquatable). A Map key, a
// Set element and `==` over a container answer through them at any depth,
// selecting a body by the value's instance key and then its type name (the
// VM's implOf). A
// derived impl is structural, which is what the machine answers without an
// entry, so it is not recorded.
//
// It reads the impl tables rather than implOrder because a generic type's
// per-instance blocks (registerInstanceImpls) are only there, and sorts by type name
// so the module's entries do not follow map order.
func (g *gen) irRecordKeyImpls() {
	for _, iface := range []analysis.StdType{stdEquatable, stdHashable} {
		method := "equal?"
		if iface == stdHashable {
			method = "hash"
		}
		type entry struct {
			typ, fn *ir.Symbol
		}
		var entries []entry
		for recv, d := range g.resolvedImpls(stdIfaceImplKey(iface)) {
			if d == nil || d.synth || !d.lowerable || !irKeyImplRecv(recv) {
				continue
			}
			it := d.items[method]
			if it == nil {
				continue
			}
			fn := g.irImplSym(it)
			if g.irMod.FuncFor(fn) == nil {
				continue
			}
			entries = append(entries, entry{g.irImplTypeSym(recv), fn})
		}
		sort.Slice(entries, func(i, j int) bool { return entries[i].typ.Name() < entries[j].typ.Name() })
		for _, e := range entries {
			if iface == stdHashable {
				g.irMod.ImplementHashable(e.typ, e.fn)
			} else {
				g.irMod.ImplementEquatable(e.typ, e.fn)
			}
		}
	}
}

// irKeyImplRecv is a receiver whose values are records the machine keys by
// their declared type: a struct, an enum or a distinct, not a prelude or std
// container instance (a Set's own equality is the structural `==`, and
// routing it back through its body would recurse), not an opaque rt leaf
// (Byte, Bytes) and not a scalar.
func irKeyImplRecv(k kind) bool {
	if k.tag != tagNamed || k.def == nil || irScalarLeafKind(k) || isDecimalKind(k) {
		return false
	}
	d := k.def
	return d.preludeOf == nil && d.genStructOf == nil && d.genHostOf == nil && !d.rtOpaque
}

// irIfaceMethodSym is the symbol a dispatched call to interface method m of d
// names and an impl of it is recorded under: the program's for a std
// interface (stdprogiface.go), else the one its home interns
// (ifaceMethodHome). nil when the declaring unit's gen or its declaration
// is not available.
func (g *gen) irIfaceMethodSym(d *ifaceDef, m *ifaceMethod) *ir.Symbol {
	if d.stdOrigin != "" {
		return g.stdProgMethodSym(d, m)
	}
	owning, token, name := g.ifaceMethodHome(d, m)
	if owning == nil {
		return nil
	}
	return owning.irCalleeSym(token, name)
}

// irSlotDispatchToken identifies the dispatched default of one parameter
// of an interface method: method is the method's own token
// (ifaceMethodHome), slot the parameter.
type irSlotDispatchToken struct {
	method any
	slot   int
}

// irIfaceSlotDispatchSym is the symbol a dispatched call that leaves out
// slot of interface method m of d names for that slot's default, and each
// impl records its accessor for the slot under (ifaceslotdispatch.go),
// interned beside the method's own symbol. nil for a std interface, none
// of whose functions declares a parameter default, and where
// irIfaceMethodSym is nil.
func (g *gen) irIfaceSlotDispatchSym(d *ifaceDef, m *ifaceMethod, slot int) *ir.Symbol {
	if d.stdOrigin != "" {
		return nil
	}
	owning, token, name := g.ifaceMethodHome(d, m)
	if owning == nil {
		return nil
	}
	return owning.irCalleeSym(irSlotDispatchToken{method: token, slot: slot}, fileSlotName(name, slot))
}

// ifaceMethodHome is where program interface method m of d is interned:
// the gen whose table holds it, its token and its name. A function at its
// own type arguments is its function's home's (irDispatchInstToken). A generic
// interface's instance is its template's declaring unit's
// (instMethodHome); a local interface's method is this unit's; a sibling
// file's (d a mirror) is the DECLARING unit's, interned in that unit's
// table as irSiblingCalleeSym interns a sibling `fn`, so a dispatch in one
// file finds an impl recorded in another. A nil gen when that unit's gen
// or declaration is not available.
func (g *gen) ifaceMethodHome(d *ifaceDef, m *ifaceMethod) (*gen, any, string) {
	if m.instOf != nil {
		// The function at its own type arguments: a dispatch symbol beside
		// the function's, under its name (dispatchinst.go).
		home, token, name := g.ifaceMethodHome(d, m.instOf)
		if home == nil {
			return nil, nil, ""
		}
		return home, irDispatchInstToken{method: token, args: m.instArgs}, name
	}
	if d.instOf != nil {
		// `Gets<String>.got`: the instance's own table (instimpl.go).
		return g.instMethodHome(d, m)
	}
	if d.foreign == "" {
		return g, m, d.nomi + "." + m.name
	}
	if g.reg == nil || d.unit < 0 || d.unit >= len(g.reg.gens) {
		return nil, nil, ""
	}
	owning := g.reg.gens[d.unit]
	if owning == nil {
		return nil, nil, ""
	}
	for _, od := range owning.ifaceOrder {
		if od.decl == d.decl && od.foreign == "" {
			if om := od.methods[m.name]; om != nil {
				return owning, om, od.nomi + "." + om.name
			}
		}
	}
	return nil, nil, ""
}

// appFieldStore lowers the value of w and one Store over the read's
// field-contract symbol (a StoreContext for the Context field, which also
// floors and bounds the active context). The store holds for the rest of the
// activation unless the enclosing block's saved scope restores it first
// (withStmt).
func (bl *irScalarBuilder) appFieldStore(w *ast.With) bool {
	read, ok := bl.g.appRead(w.Target)
	if !ok {
		bl.g.dc.note("an app-field write the checker did not resolve")
		return false
	}
	k := bl.g.appFieldKind(read)
	switch {
	case !bl.g.irDeclaresBoot() && !irContextKind(k) && !bl.testApp:
		bl.g.dc.note("an app-field write in a program with no boot")
		return false
	// kindInvalid: sentinel — a write with no declared field contract declines.
	case k == kindInvalid || !irAppFieldKind(k):
		bl.g.dc.note("an app-field write of an unretained field")
		return false
	}
	val, vk, _, ok := bl.lowerTypedOperand(w.Value, k)
	if !ok {
		return false
	}
	if vk != k {
		// `with App.cache = {}`: an empty collection takes the
		// field's type, an embedded value widens and a concrete value
		// enters its interface, as an argument enters its parameter.
		have := vk
		if val, vk, ok = bl.convertTo(w.Value, val, vk, k); !ok {
			bl.g.dc.note("an app-field write of kind " + have.nomi() + " where " + k.nomi() + " is the field's")
			return false
		}
	}
	name := read.Field.Name
	sym := bl.g.irTypes().Symbol(scopedFieldToken{name, k}, "$"+name)
	s := ir.NewStoreAppField(bl.g.irNodePos(w), sym, val)
	if irContextKind(k) {
		s = ir.NewStoreContext(bl.g.irNodePos(w), sym, val)
	}
	bl.b.Append(s)
	bl.irDiscardStmtUnit(w)
	return true
}

// appFieldRead lowers `MyApp.field`: one RefAppField over the same
// field-contract symbol a write uses, spelled with a scoped lookup. The
// Context field is a RefContext, which answers the active execution context
// rather than a published value. A program with no boot publishes nothing a
// read could find, so such a read declines.
func (bl *irScalarBuilder) appFieldRead(t *ast.FieldAccess, read analysis.AppRead) (ir.Temp, kind, bool, bool) {
	k := bl.g.appFieldKind(read)
	// kindInvalid: sentinel — a read with no declared field contract declines.
	if k == kindInvalid || !irAppFieldKind(k) || (bl.inTest && !bl.testApp) || (!bl.g.irDeclaresBoot() && !irContextKind(k)) {
		return ir.NoTemp, kindInvalid, false, false
	}
	name := read.Field.Name
	sym := bl.g.irTypes().Symbol(scopedFieldToken{name, k}, "$"+name)
	if irContextKind(k) {
		r := ir.NewRefContext(bl.g.irNodePos(t), bl.f.NewTemp(), sym)
		bl.b.Append(r)
		bl.side(r.Dst(), irScalarSide{k: k})
		return r.Dst(), k, r.Stable(), true
	}
	r := ir.NewRefAppField(bl.g.irNodePos(t), bl.f.NewTemp(), sym)
	bl.b.Append(r)
	bl.side(r.Dst(), irScalarSide{k: k})
	return r.Dst(), k, r.Stable(), true
}
