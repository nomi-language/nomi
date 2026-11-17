package irbuild

// `std/supervisors` in retained bodies.
//
// A Supervisor is a retained value kind: a boot result field, an app-field
// read, and the parameter of std's Nomi-bodied `Supervisor.new` and
// `Supervisor.flush`. `Supervisor.spawn(sup, fn -> body)` is a host crossing
// spelled with the `rt.SupervisorSpawn` target, and
// `Supervisor.spawn_all(sup, source, f)` one spelled `rt.SupervisorSpawnAll`,
// answering supervised `Task<Unit>` handles. The two module-private externs
// the Nomi bodies call, `new_exact` and `flush_bounded`, are frame-taking rt
// hosts (irFrameHost). The VM runs all of them on the rt supervisor
// runtime.
//
// A call that omits trailing defaulted arguments of a std function names the
// `_ARITY<n>` wrapper the declaring module emits. irStdArityRetain builds that
// wrapper a second time as an ordinary `ir.Func` only the VM reads: the
// written parameters, the omitted defaults lowered in the declaring module's
// scope as fillParamDefaults does, and a call of the full body. A call whose
// named arguments skip a defaulted parameter fills that hole with the
// module's `_DEFAULT<slot>` accessor, which irStdSlotRetain builds the same
// way. The Go the declaring module emits for a wrapper or accessor is a stub
// recorded as not lowered (stdUnloweredWrappers), so a native program that
// reaches one is refused.

import (
	"fmt"
	"slices"
	"sync"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"

	"github.com/nomi-language/nomi/rt"
)

// irSupervisorKind reports the std/supervisors Supervisor kind.
func irSupervisorKind(k kind) bool {
	return k == stdHostOriginKind("std/supervisors", "Supervisor")
}

// irStreamKind reports std/io's Reader, Writer or File, an rt.Reader,
// rt.Writer or rt.File value only host calls look inside (rt/streams.go,
// rt/filehandle.go), or std/fs/host's FileSystem, the rt.FileSystem
// `std::fs::testing.run` and `fs.within` build (rt/files.go), or std/process/host's
// Child and Fake, the rt.ChildProcess and rt.ProcessFake std/process and
// std/process/testing hold (rt/processes.go), or std/http/host's Client and
// Exchange, the rt.HTTPClient and rt.HTTPExchange std/http holds
// (rt/network.go), or std/csv/host's Records and std/xml/host's Tokens,
// the readers std/csv and std/xml hold (rt/formats.go).
func irStreamKind(k kind) bool {
	if k.tag != tagNamed {
		return false
	}
	return slices.Contains(irStreamKinds(), k)
}

// irStreamKinds is irStreamKind's rows, resolved once: stdHostSpecs and
// stdHostDefs are fixed for the process.
var irStreamKinds = sync.OnceValue(func() []kind {
	return []kind{
		stdHostOriginKind("std/io", "Reader"), stdHostOriginKind("std/io", "Writer"),
		stdHostOriginKind("std/io", "File"), stdHostOriginKind("std/fs/host", "FileSystem"),
		stdHostOriginKind("std/process/host", "Child"), stdHostOriginKind("std/process/host", "Fake"),
		stdHostOriginKind("std/http/host", "Client"), stdHostOriginKind("std/http/host", "Exchange"),
		stdHostOriginKind("std/http/host", "Listener"), stdHostOriginKind("std/http/host", "Incoming"),
		stdHostOriginKind("std/http/host", "Certificate"), stdHostOriginKind("std/http/host", "TlsConfig"),
		stdHostOriginKind("std/http/host", "Conn"), stdHostOriginKind("std/http/host", "TcpListener"),
		stdHostOriginKind("std/http/host", "Mux"), stdHostOriginKind("std/http/host", "Jar"),
		stdHostOriginKind("std/http/host", "Handle"),
		stdHostOriginKind("std/csv/host", "Records"), stdHostOriginKind("std/xml/host", "Tokens"),
	}
})

// supervisorSpawn lowers `Supervisor.spawn(sup, body)`: a supervisor, a
// zero-parameter function whose result is Unit (a lambda literal or any other
// function value), and a `Task<Unit>` handle. Its owner resolved to std's
// `Supervisor` declaration (stdIntrinsicOwner).
func (bl *irScalarBuilder) supervisorSpawn(t *ast.Call) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	bl.mustBePlacedIntrinsic(t, 2, "Supervisor.spawn")
	args := bl.irQualLowerArgs(t)
	if !args.ok || !irSupervisorKind(args.kinds[0]) {
		return no()
	}
	fk := args.kinds[1]
	if fk.tag != tagFunc || fk.comp == nil || len(funcParams(fk)) != 0 || funcResult(fk) != kindUnit {
		return no()
	}
	handle := bl.g.taskHandleKind(kindUnit)
	return bl.concHostEmit(t, "Supervisor.spawn", handle, args.temps...)
}

// irStdArity identifies one std function's arity-reduced wrapper, which is its
// own declaration: a function with two trailing defaults has two wrappers.
type irStdArity struct {
	f     *stdFunc
	arity int
}

// irGoDefaults is the value of each Go-stated std enum field default, keyed by
// the constant the builder's `expr` text spells in its place.
var irGoDefaults = map[string]int64{
	"rt.BackoffDefaultMaxRestarts": rt.BackoffDefaultMaxRestarts,
	"rt.BackoffDefaultMaxElapsed":  int64(rt.BackoffDefaultMaxElapsed),
}

// irStdArityRetain builds the `_ARITY<arity>` wrapper of f for the VM, when
// the full body is retained in this module and every omitted default lowers.
func (g *gen) irStdArityRetain(f *stdFunc, fd *ast.FuncDef, arity int) {
	// VM-only: no Go names what the build resolves.
	if g.irMod == nil || arity >= len(f.params) {
		return
	}
	// A body the index already records stays: it lives in the module the
	// index hands to programs. A second build of the same declaration (a
	// probe replaying a cached module's bodies onto a fresh gen) builds into a
	// module nothing links, and replacing the record with that body would make
	// every later caller name a function no program holds.
	recorded := f
	if f.canon != nil {
		recorded = f.canon
	}
	if recorded.irArity[arity] != nil {
		return
	}
	full := g.irCalleeSym(fd, f.key)
	if g.irMod.FuncFor(full) == nil {
		return
	}
	for _, p := range fd.Params[:arity] {
		if p.Destructure != nil {
			return
		}
	}
	g.pushScope()
	defer g.popScope()
	params := make([]kind, arity)
	for i, p := range fd.Params[:arity] {
		params[i] = f.params[i]
		if !ast.IsDiscardName(p.Name) {
			g.bind(p.Name, local{k: f.params[i]})
		}
	}
	short := *fd
	short.Params = fd.Params[:arity]
	sig := irFuncSig{result: f.result, decl: fd, name: stdArityName(f, arity), origin: irFromStd}
	sh := g.irFuncShellWithCallee(&short, sig, params, g.irCalleeSym(irStdArity{f, arity}, stdArityName(f, arity)))
	if sh == nil {
		return
	}
	bl := &irScalarBuilder{g: g, sh: sh, f: sh.fn, b: sh.entry, returnKind: f.result, sides: sh.sides,
		bound: map[string]ir.Temp{}, boundK: map[string]kind{}, vmOnly: true}
	args := make([]ir.Temp, len(f.params))
	for i, p := range fd.Params[:arity] {
		args[i] = sh.params[p.Name]
	}
	if !bl.callDefaults(&fnSig{decl: fd, params: f.params}, args) {
		return
	}
	at := g.irNodePos(fd)
	call := ir.NewCall(at, sh.fn.NewTemp(), ir.OrdinaryCall, full, args...)
	bl.b.Append(call)
	bl.side(call.Dst(), irScalarSide{k: f.result})
	cp := ir.NewCopy(at, sh.result, call.Dst())
	bl.b.Append(cp)
	bl.side(sh.result, irScalarSide{k: f.result})
	bl.b.SetTerm(ir.NewReturn(at, sh.result))
	g.irRequireLint(sh.fn, "a std arity wrapper")
	g.irModule().AddFunc(sh.fn)
	if err := g.irLintAdded(); err != nil {
		panic("irbuild: std arity wrapper: " + err.Error())
	}
	if f.canon != nil {
		f = f.canon
	}
	if f.irArity == nil {
		f.irArity = map[int]*ir.Func{}
	}
	f.irArity[arity] = sh.fn
}

// stdShortCallPlan plans a call writing some of a defaulted std function's
// parameters, as stdlibInvoke spells it. Arguments are
// evaluated in the plan's evaluation order, every one but the last forced; a
// call whose named arguments leave a HOLE forces the last too and fills each
// hole with the declaring module's `_DEFAULT<slot>` accessor over the slots
// before it, whose VM body irStdSlotRetain built, forcing every fill but the
// last so each default runs once. The callee is the arity
// wrapper for the highest claimed slot, or the full body when that is the last.
func (bl *irScalarBuilder) stdShortCallPlan(t *ast.Call, owner, method, module string) (*irQualPlan, irQualArgs, bool) {
	var f *stdFunc
	for _, c := range bl.g.stdShortCandidates(owner, method, module) {
		if c.lowerable() {
			if f != nil {
				panic("irbuild: stdShortCallPlan: stdShortCallShape already required exactly one lowerable candidate")
			}
			f = c
		}
	}
	if f == nil || f.decl == nil {
		panic("irbuild: stdShortCallPlan: stdShortCallShape already required one lowerable candidate with a declaration")
	}
	return bl.stdShortCallPlanFor(t, f)
}

// stdShortCallPlanFor is stdShortCallPlan's plan against f, whose full body,
// arity wrappers and default accessors are the ones its canonical function
// records: the cached lowering's, or a per-program instance's view
// (stdUnretainedShortCall).
func (bl *irScalarBuilder) stdShortCallPlanFor(t *ast.Call, f *stdFunc) (*irQualPlan, irQualArgs, bool) {
	canon := f
	if f.canon != nil {
		canon = f.canon
	}
	plan, planned := bl.g.placedSlots(t, t.Args, f.params, stdParamNames(f))
	if !planned {
		return nil, irQualArgs{}, false
	}
	width := len(t.Args)
	_, contiguous := contiguousSlots(plan)
	if !contiguous {
		width = highestSlot(plan)
	}
	claimed := make(map[int]bool, len(plan.slots))
	for _, slot := range plan.slots {
		claimed[slot] = true
	}
	var holes []int
	for slot := range width {
		if claimed[slot] {
			continue
		}
		if !callDefaultFill(f, slot) || canon.irSlot[slot] == nil {
			return nil, irQualArgs{}, false
		}
		holes = append(holes, slot)
	}
	var body *ir.Func
	if width == len(f.params) {
		body = canon.irBody
	} else if arity, ok := stdCallArity(f, width); ok && arity == width {
		body = canon.irArity[width]
	}
	if body == nil {
		return nil, irQualArgs{}, false
	}
	args := irQualArgs{temps: make([]ir.Temp, width), kinds: make([]kind, width), mobile: make([]bool, width), ok: true}
	for n, i := range plan.order {
		val := argExpr(t.Args[i])
		src, k, mobile, ok := bl.lower(val)
		if !ok {
			return nil, irQualArgs{}, false
		}
		if n == len(plan.order)-1 && bl.recording > 0 && bl.qualRecord == t && !irHeldValue(bl.f, src, bl.sides) {
			// Named twice, in its row and in the call: held once, as
			// irQualLowerArgs holds a qualified call's final operand.
			cp := ir.NewCopy(bl.g.irNodePos(val), bl.f.NewTemp(), src)
			bl.b.Append(cp)
			bl.side(cp.Dst(), irScalarSide{k: k, copy: irCopyHold})
			src, mobile = cp.Dst(), true
		}
		slot := plan.slots[i]
		args.temps[slot], args.kinds[slot], args.mobile[slot] = src, k, mobile
	}
	if bl.qualRecord == t {
		// Inside an assertion subject, recordedQualCall records the written
		// operands' rows after the call, in the order they are written.
		if namedArgNode(t.Args) != nil {
			return nil, irQualArgs{}, false
		}
		written := irQualArgs{temps: slices.Clone(args.temps[:len(t.Args)]), kinds: slices.Clone(args.kinds[:len(t.Args)]),
			mobile: slices.Clone(args.mobile[:len(t.Args)]), ok: true}
		bl.qualRecordArgs, bl.qualRecordSeen = written, true
	}
	// Holes fill in ascending order, each accessor taking every slot below its
	// own. Every hole but the last is forced, so a later accessor's prefix carries the earlier default's value and
	// each default runs once.
	for _, slot := range holes {
		prefix := irQualArgs{temps: slices.Clone(args.temps[:slot]), kinds: slices.Clone(args.kinds[:slot]),
			mobile: slices.Clone(args.mobile[:slot]), ok: true}
		if !irSlotSignature(prefix.kinds, f.params[:slot], f.params[slot]) {
			return nil, irQualArgs{}, false
		}
		p := &irQualPlan{token: irSlotDefault{f, slot}, name: fmt.Sprintf("%s default %d", f.key, slot+1), result: f.params[slot], sym: canon.irSlot[slot].Sym()}
		v, _, _, ok := bl.qualEmit(t, prefix, p)
		if !ok {
			return nil, irQualArgs{}, false
		}
		args.temps[slot], args.kinds[slot], args.mobile[slot] = v, f.params[slot], false
	}
	if !irSlotSignature(args.kinds, f.params[:width], f.result) {
		return nil, irQualArgs{}, false
	}
	return &irQualPlan{token: f, name: stdArityName(f, width), result: f.result, sym: body.Sym()}, args, true
}

// irSlotSignature is irQualSignature over a call's slots rather than its
// written arguments, which a hole makes differ.
func irSlotSignature(kinds, params []kind, result kind) bool {
	if len(kinds) != len(params) || (!irCallableValueKind(result) && result != kindUnit) {
		return false
	}
	for i, k := range kinds {
		if k != params[i] || !irCallOperandKind(k) {
			return false
		}
	}
	return true
}

// stdShortCall lowers `Owner.method(args)` when it writes a prefix of a
// defaulted std function's parameters and the declaring module retained the
// arity wrapper for the VM. handled is false when the call is not that shape,
// so the caller's ordinary routes answer it. module is the std module a
// whole-module qualifier names (`supervisors.Supervisor.new(...)`), or "" for
// a bare owner, which a local declaration of the same name claims instead.
func (bl *irScalarBuilder) stdShortCall(t *ast.Call, owner, method, module string) (ir.Temp, kind, bool, bool, bool) {
	g := bl.g
	// A stdlib module's own test body calls the module's types as the std
	// types they are, against arity wrappers the cached lowering already
	// built (stdTestOwnType). Another std module's body calls the wrapper
	// the callee's module built, once that module is lowered
	// (stdShortCalleeLowered): `NaiveDateTime.from_instant(i)` in
	// std/json, whose default `Duration.seconds(0)` names what std/json
	// need not import.
	if g.std == nil || bl.rowsUnrecorded(t) {
		return ir.NoTemp, kindInvalid, false, false, false
	}
	if g.stdModule != "" && !bl.stdTestOwnType() && !bl.stdShortCalleeLowered(t, owner, method, module) {
		return ir.NoTemp, kindInvalid, false, false, false
	}
	if !bl.stdShortCallShape(t, owner, method, module) {
		return ir.NoTemp, kindInvalid, false, false, false
	}
	plan, args, ok := bl.stdShortCallPlan(t, owner, method, module)
	if !ok {
		if v, k, mobile, lowered, handled := bl.stdUnretainedShortCall(t, owner, method, module); handled {
			return v, k, mobile, lowered, true
		}
		return ir.NoTemp, kindInvalid, false, false, true
	}
	v, k, mobile, ok := bl.qualEmit(t, args, plan)
	return v, k, mobile, ok, true
}

// stdShortCalleeLowered reports whether a std module's short positional
// call of another module's function names an arity wrapper that module has
// already lowered. A module lowered later builds its wrappers then, so the
// call declines through the ordinary routes, as it did before the wrapper
// existed.
func (bl *irScalarBuilder) stdShortCalleeLowered(t *ast.Call, owner, method, module string) bool {
	if namedArgNode(t.Args) != nil {
		return false
	}
	fs := bl.g.stdShortCandidates(owner, method, module)
	if len(fs) != 1 || !fs[0].lowerable() || fs[0].pkg == bl.g.pkg {
		return false
	}
	f, canon := fs[0], fs[0]
	if f.canon != nil {
		canon = f.canon
	}
	width := len(t.Args)
	arity, ok := stdCallArity(f, width)
	return ok && arity == width && width < len(f.params) && canon.irArity[width] != nil
}

// stdUnretainedShortCall lowers a call that writes a prefix of a defaulted
// std function's parameters, or names some of them, when the cache retained
// neither the function nor its arity wrappers because its body reaches a
// call a program builds for itself (stdUnretainedMonoBody: a generic
// sibling, a std interface default). The program builds the body as an
// instance, as a full call to it does, and the call passes every
// parameter: the written arguments in their slots, and each omitted one's
// default, which must be a literal (irClosedLiteral), as it lowers the same
// in any file. Arguments are lowered in the order written, so a named one
// must be written in its slot's order. handled is false when the function
// is not such a body.
func (bl *irScalarBuilder) stdUnretainedShortCall(t *ast.Call, owner, method, module string) (ir.Temp, kind, bool, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool, bool) { return ir.NoTemp, kindInvalid, false, false, false }
	s := bl.g.stdInsts
	if s == nil {
		return no()
	}
	var f *stdFunc
	for _, c := range bl.g.stdShortCandidates(owner, method, module) {
		if c.lowerable() {
			if f != nil {
				return no()
			}
			f = c
		}
	}
	if f == nil || f.decl == nil || len(f.decl.Params) != len(f.params) || !s.stdUnretainedMonoBody(f) {
		return no()
	}
	plan, planned := bl.g.placedSlots(t, t.Args, f.params, stdParamNames(f))
	if !planned {
		return no()
	}
	full := make([]ast.Node, len(f.params))
	last := -1
	for i, a := range t.Args {
		slot := plan.slots[i]
		if slot <= last {
			return no()
		}
		last = slot
		full[slot] = argExpr(a)
	}
	for slot, a := range full {
		if a != nil {
			continue
		}
		if d := f.decl.Params[slot].Default; d != nil && irClosedLiteral(d) {
			full[slot] = d
			continue
		}
		return bl.stdUnretainedDefaultedCall(t, f)
	}
	call := *t
	call.Args = full
	if bl.qualRecord != t {
		return bl.stdInstCallAt(&call, f, kindInvalid)
	}
	// In an assertion subject the rows are the written operands, which are
	// the call's first slots only when none is named past a gap.
	if last != len(t.Args)-1 {
		return no()
	}
	bl.qualRecord = &call
	v, k, mobile, lowered, handled := bl.stdInstCallAt(&call, f, kindInvalid)
	bl.qualRecord = t
	if bl.qualRecordSeen {
		n := len(t.Args)
		r := bl.qualRecordArgs
		bl.qualRecordArgs = irQualArgs{temps: r.temps[:n], kinds: r.kinds[:n], mobile: r.mobile[:n], ok: r.ok}
	}
	return v, k, mobile, lowered, handled
}

// stdUnretainedDefaultedCall lowers a short call to f, a body a program
// builds for itself (stdUnretainedMonoBody), that leaves out a parameter
// whose default is no literal: `Decimal.format(d, locale)`, whose
// `fraction` defaults to `scale_digits(Decimal.scale(d))`. Such a
// default is Nomi of f's module, so it is lowered there: the instance's gen
// builds f's arity wrappers and default accessors beside its body, as the
// cached lowering builds a retained function's (stdInstances.build), and the
// call is planned against them as stdShortCallPlan plans a retained one.
func (bl *irScalarBuilder) stdUnretainedDefaultedCall(t *ast.Call, f *stdFunc) (ir.Temp, kind, bool, bool, bool) {
	inst, why := bl.g.stdInsts.instantiate(f, nil, nil, bl.g)
	if inst == nil {
		bl.g.dc.note(why)
		return ir.NoTemp, kindInvalid, false, false, true
	}
	plan, args, ok := bl.stdShortCallPlanFor(t, inst.view)
	if !ok {
		return ir.NoTemp, kindInvalid, false, false, true
	}
	v, k, mobile, lowered := bl.qualEmit(t, args, plan)
	return v, k, mobile, lowered, true
}

// stdShortCallLeavesAHole reports that a call stdShortCallShape accepts
// names a slot past one it leaves to its default (`width:` past `style`).
func (bl *irScalarBuilder) stdShortCallLeavesAHole(t *ast.Call, owner, method, module string) bool {
	fs := bl.g.stdShortCandidates(owner, method, module)
	if len(fs) != 1 || fs[0].decl == nil {
		return false
	}
	plan, planned := bl.g.placedSlots(t, t.Args, fs[0].params, stdParamNames(fs[0]))
	if !planned {
		return false
	}
	_, contiguous := contiguousSlots(plan)
	return !contiguous
}

// stdShortCallShape reports that Owner.method names one lowerable std
// function and the call writes fewer arguments than it declares. A bare
// owner the program declares itself (a local `Date` beside std's) names the
// program's type, never std's.
func (bl *irScalarBuilder) stdShortCallShape(t *ast.Call, owner, method, module string) bool {
	if bl.g.std == nil {
		return false
	}
	if module == "" && !bl.stdTestOwnType() {
		if _, local := bl.g.types[owner]; local {
			return false
		}
		if _, local := bl.g.ifaces[owner]; local {
			return false
		}
	}
	fs := bl.g.stdShortCandidates(owner, method, module)
	return len(fs) == 1 && fs[0].lowerable() && len(t.Args) < len(fs[0].params)
}

// stdShortCandidates is the std functions `Owner.method` names: every
// module's for a bare owner, and module's own for a qualified one. With no
// owner, `module.method` names the std file's top-level function.
func (g *gen) stdShortCandidates(owner, method, module string) []*stdFunc {
	if owner == "" {
		if f := g.std.byFile[module+"."+method]; f != nil {
			return []*stdFunc{f}
		}
		return nil
	}
	fs := g.std.byType[owner+"."+method]
	if module == "" {
		return fs
	}
	var out []*stdFunc
	for _, f := range fs {
		if f.module == module {
			out = append(out, f)
		}
	}
	return out
}

// goDefault is a std enum field's Go-stated default n at kind k: an Int, or a
// wrapping distinct over one such as Duration.
func (bl *irScalarBuilder) goDefault(at ast.Node, k kind, n int64) ir.Temp {
	c := ir.NewInt(bl.g.irNodePos(at), bl.f.NewTemp(), n)
	bl.b.Append(c)
	if k == kindInt {
		return c.Dst()
	}
	if k.tag != tagNamed || !irWrappingDistinct(k.def) || k.def.inner != kindInt {
		return ir.NoTemp
	}
	m := ir.NewMakeDistinct(bl.g.irNodePos(at), bl.f.NewTemp(), bl.g.irTypeSym(k.def), c.Dst())
	bl.b.Append(m)
	bl.side(m.Dst(), irScalarSide{k: k, pureMake: true})
	return m.Dst()
}

// supervisorSpawnAll lowers `Supervisor.spawn_all(sup, source, f)`:
// positional arguments evaluated in order, any Iter source viewed as the
// sequence rt takes, a one-parameter function over its element returning
// Unit, and a `List<Task<Unit>>` of handles.
func (bl *irScalarBuilder) supervisorSpawnAll(t *ast.Call) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	bl.mustBePlacedIntrinsic(t, 3, "Supervisor.spawn_all")
	args := bl.irQualLowerArgs(t)
	if !args.ok || !irSupervisorKind(args.kinds[0]) {
		return no()
	}
	// The source is viewed as the sequence rt takes, as Task.spawn_all's
	// is.
	view, elem, ok := bl.iterPlainView(argExpr(t.Args[1]), args.temps[1], args.kinds[1])
	if !ok {
		return no()
	}
	args.temps[1] = view
	fn := args.kinds[2]
	if fn.tag != tagFunc || fn.comp == nil || len(funcParams(fn)) != 1 || funcParams(fn)[0] != elem || funcResult(fn) != kindUnit {
		return no()
	}
	handle := bl.g.taskHandleKind(kindUnit)
	result := bl.g.listKind(handle)
	// kindInvalid: lookup — a List over a handle with no interned kind declines.
	if result == kindInvalid {
		panic("irbuild: supervisorSpawnAll: List<Task<Unit>> is always interned")
	}
	return bl.concHostEmit(t, "Supervisor.spawn_all", result, args.temps...)
}

// irStdSlotRetain builds the `_DEFAULT<slot>` accessor of f for the VM: the
// parameters from the one at from up to slot, and slot's default lowered in
// the declaring module's scope with those parameters in hand. from is 0,
// every parameter before slot, or slot, none, for a default that reads no
// earlier parameter (stdInstances.defaultAccessor).
func (g *gen) irStdSlotRetain(f *stdFunc, fd *ast.FuncDef, from, slot int) {
	// VM-only: no Go names what the build resolves.
	if g.irMod == nil {
		return
	}
	for _, p := range fd.Params[from:slot] {
		if p.Destructure != nil {
			return
		}
	}
	g.pushScope()
	defer g.popScope()
	params := make([]kind, slot-from)
	for i, p := range fd.Params[from:slot] {
		params[i] = f.params[from+i]
		if !ast.IsDiscardName(p.Name) {
			g.bind(p.Name, local{k: params[i]})
		}
	}
	short := *fd
	short.Params = fd.Params[from:slot]
	name := stdSlotName(f, slot)
	sig := irFuncSig{result: f.params[slot], decl: fd, name: name, origin: irFromStd}
	sh := g.irFuncShellWithCallee(&short, sig, params, g.irCalleeSym(irSlotDefault{f, slot}, fmt.Sprintf("%s default %d", f.key, slot+1)))
	if sh == nil {
		return
	}
	bl := &irScalarBuilder{g: g, sh: sh, f: sh.fn, b: sh.entry, returnKind: f.params[slot], sides: sh.sides,
		bound: map[string]ir.Temp{}, boundK: map[string]kind{}, vmOnly: true}
	args := make([]ir.Temp, slot-from+1)
	for i, p := range fd.Params[from:slot] {
		args[i] = sh.params[p.Name]
	}
	args[slot-from] = ir.NoTemp
	filled := *fd
	filled.Params = fd.Params[from : slot+1]
	if !bl.callDefaults(&fnSig{decl: &filled, params: f.params[from : slot+1]}, args) {
		return
	}
	at := g.irNodePos(fd)
	cp := ir.NewCopy(at, sh.result, args[slot-from])
	bl.b.Append(cp)
	bl.side(sh.result, irScalarSide{k: f.params[slot]})
	bl.b.SetTerm(ir.NewReturn(at, sh.result))
	g.irRequireLint(sh.fn, "a std slot accessor")
	g.irModule().AddFunc(sh.fn)
	if err := g.irLintAdded(); err != nil {
		panic("irbuild: std slot accessor: " + err.Error())
	}
	if f.canon != nil {
		f = f.canon
	}
	if f.irSlot == nil {
		f.irSlot = map[int]*ir.Func{}
	}
	f.irSlot[slot] = sh.fn
}
