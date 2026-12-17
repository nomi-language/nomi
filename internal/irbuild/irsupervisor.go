package irbuild

// `std/supervisors` in retained bodies.
//
// A TaskPool and a Supervisor are retained value kinds: a boot result
// field, an app-field read, and the parameter of std's Nomi-bodied `new`.
// `Task.spawn(owner, body)` is one host crossing whichever owner it is
// given, and the machine chooses by the value: on a block's Scope
// `rt.ScopeSpawn`, on a TaskPool `rt.TaskPoolSpawn`. A `_ =
// Task.spawn(owner, body)` the checker recorded as discarding its handle
// (analysis.ResolvedCall.Unawaited) is the crossing irTaskStartHost
// instead, which on a Scope is `rt.ScopeStart`, a task the block waits
// for at its end. std's internal `TaskPool.spawn_with_end(pool, body,
// ended)` is one to `rt.TaskPoolSpawnWithEnd`.
// `Supervisor.start_serving?(sup, inbox, body, ended)`, under
// `ActorOwner.serve` for a supervisor, is one to `rt.SupervisorServe`,
// `Scope.start_serving?(scope, inbox, body)` one to `rt.ScopeServe`, and
// `Actor.as_owner`'s `Closer.start_serving?` one to the machine's choice of
// the two by the actor's owner. std's internal `Task.spawn_with_timeout(scope,
// wait, body)` lowers to `rt.ScopeSpawnWithTimeout` and `Task.spawn_all(scope,
// source, f, max_running)` to `rt.TaskSpawnAll` (ownerSpawn, ownerSpawnAll).
// The host functions `flush`, `unfinished` and `new_exact`, which the Nomi
// body of `new` calls, are frame-taking rt hosts (irFrameHost). The VM runs
// all of them on the rt supervisor runtime.
//
// A call that leaves out defaulted parameters of a std function fills each
// with the module's `_DEFAULT<slot>` accessor over the slots before it,
// which irStdSlotRetain builds with the builder every default accessor
// uses (irSlotAccessor), and calls the full body.

import (
	"fmt"
	"slices"
	"sync"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// irSupervisorKind reports std/supervisors' Supervisor or TaskPool kind.
func irSupervisorKind(k kind) bool {
	return k == stdHostOriginKind("std/supervisors", "Supervisor") || k == stdHostOriginKind("std/supervisors", "TaskPool")
}

// irStreamKind reports std/io's Reader, Writer or File, an rt.Reader,
// rt.Writer or rt.File value only host calls look inside (rt/streams.go,
// rt/filehandle.go), or std/fs/host's FileSystem, the rt.FileSystem
// `std::fs::testing.run` and `fs.within` build (rt/files.go), or std/process/host's
// Child and Fake, the rt.ChildProcess and rt.ProcessFake std/process and
// std/process/testing hold (rt/processes.go), or std/http/host's Client and
// Exchange, the rt.HTTPClient and rt.HTTPExchange std/http holds
// (rt/network.go), or std/tasks's Scope, the rt.Scope a `concurrent` block
// binds (rt/concurrent.go), or std/tasks's Closer, the rt.Closer an inbox
// or a stream's queue gives `ActorOwner.serve` (rt/queue.go), or std/csv/host's Records and std/xml/host's Tokens,
// the readers std/csv and std/xml hold (rt/formats.go), or std/wasm/host's
// Compiled, Live and Memory (rt/wasm.go), or std/bytes's Builder
// (rt/bytesbuilder.go) or std/hash's Hasher (rt/hasher.go), or
// std/actors/host's Slot and Inbox (rt/replyslot.go, rt/actorinbox.go), or
// std/streams/host's Queue (rt/streamqueue.go).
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
		stdHostOriginKind("std/wasm/host", "Compiled"), stdHostOriginKind("std/wasm/host", "Live"),
		stdHostOriginKind("std/wasm/host", "Memory"),
		stdHostOriginKind("std/bytes", "Builder"), stdHostOriginKind("std/hash", "Hasher"),
		stdHostOriginKind("std/tasks", "Scope"), stdHostOriginKind("std/tasks", "Closer"),
		stdHostOriginKind("std/actors/host", "Slot"), stdHostOriginKind("std/actors/host", "Inbox"),
		stdHostOriginKind("std/streams/host", "Queue"),
	}
})

// irTaskStartHost is the crossing of `_ = Task.spawn(owner, body)`, a
// spawn whose handle the checker recorded as discarded
// (analysis.ResolvedCall.Unawaited). The machine names it by what the
// program writes, `Task.spawn`.
const irTaskStartHost = "vm.task_start"

// ownerSpawn lowers a spawn on an owner, id the std function t calls
// (intrinsicArm): `Task.spawn(owner, body)`, std's internal
// `Task.spawn_with_timeout(scope, wait, body)`, `TaskPool.spawn_with_end(pool,
// body, ended)`, `Supervisor.start_serving?(sup, inbox, body, ended)`,
// `Scope.start_serving?(scope, inbox, body)` and
// `Closer.start_serving?(actor, inbox, body, ended)`, the owners' halves of
// `ActorOwner.serve`, the last for `Actor.as_owner(actor)`. The owner
// comes first: `Task.spawn`'s a `TaskOwner`, whose value the machine
// chooses by, spawn_with_timeout's a Scope, spawn_with_end's a TaskPool
// and start_serving?'s its own type. start_serving?'s inbox, a Closer, or
// spawn_with_timeout's wait, a Duration, comes next, and each operand after
// them is a zero-parameter function (a lambda literal or any other function
// value). The body of Task.spawn and spawn_with_timeout answers any value,
// and the call a `Task` of it; every other body answers Unit,
// start_serving? whether it started the task, and spawn_with_end Unit.
func (bl *irScalarBuilder) ownerSpawn(t *ast.Call, id analysis.StdFunc) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	host := id.Owner + "." + id.Name
	owner, arity, inbox, wait := id.Owner, 2, false, false
	switch host {
	case "Task.spawn":
		owner = ""
	case "Task.spawn_with_timeout":
		owner, arity, wait = "Scope", 3, true
	case "TaskPool.spawn_with_end":
		arity = 3
	case "Scope.start_serving?":
		arity, inbox = 3, true
	case "Supervisor.start_serving?", "Closer.start_serving?":
		arity, inbox = 4, true
	}
	bl.mustBePlacedIntrinsic(t, arity, host)
	args := bl.irQualLowerArgs(t)
	if !args.ok || owner != "" && args.kinds[0] != stdHostOriginKind(id.Module, owner) {
		return no()
	}
	bodies := args.kinds[1:]
	switch {
	case inbox:
		if bodies[0] != stdHostOriginKind("std/tasks", "Closer") {
			panic("irbuild: " + host + "'s inbox is of kind " + bodies[0].nomi() + "; the checker types it a Closer")
		}
		bodies = bodies[1:]
	case wait:
		if bodies[0] != opaqueKind(opaqueDuration) {
			panic("irbuild: " + host + "'s wait is of kind " + bodies[0].nomi() + "; the checker types it a Duration")
		}
		bodies = bodies[1:]
	}
	anyResult := host == "Task.spawn" || host == "Task.spawn_with_timeout"
	for _, fk := range bodies {
		if fk.tag != tagFunc || fk.comp == nil || len(funcParams(fk)) != 0 || !anyResult && funcResult(fk) != kindUnit {
			return no()
		}
	}
	result := bl.g.taskHandleKind(funcResult(bodies[0]))
	switch {
	case inbox:
		result = kindBool
	case host == "TaskPool.spawn_with_end":
		result = kindUnit
	case host == "Task.spawn" && bl.g.fa.Unawaited(t):
		host = irTaskStartHost
	}
	return bl.concHostEmit(t, host, result, args.temps...)
}

// ownerSpawnAll lowers a block's batch spawn, `Task.spawn_all(scope,
// source, f, max_running)`, id the std function t calls. The scope, then
// the source, viewed as the sequence rt takes, as an Iter call's other
// sources are, then a one-parameter function of its elements, and the
// bound, an Int; a `List` of a `Task` of f's result.
func (bl *irScalarBuilder) ownerSpawnAll(t *ast.Call, id analysis.StdFunc) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	host := id.Owner + "." + id.Name
	bl.mustBePlacedIntrinsic(t, 4, host)
	args := bl.irQualLowerArgs(t)
	if !args.ok || args.kinds[0] != stdHostOriginKind(id.Module, "Scope") {
		return no()
	}
	view, elem, ok := bl.iterPlainView(argExpr(t.Args[1]), args.temps[1], args.kinds[1])
	if !ok {
		return no()
	}
	args.temps[1] = view
	fn := args.kinds[2]
	if fn.tag != tagFunc || fn.comp == nil || len(funcParams(fn)) != 1 {
		return no()
	}
	// `Task.spawn_all(scope, [1, 2], show)` for `fn show(x: Display)`: an
	// element entering the parameter's existential is the value itself.
	if p := funcParams(fn)[0]; p != elem && !(irHeldKind(p) && bl.g.irErases(p, elem, nil)) {
		return no()
	}
	payload := funcResult(fn)
	if args.kinds[3] != kindInt {
		// The checker types max_running a PositiveInt, an Int.
		panic("irbuild: Task.spawn_all with max_running of kind " + args.kinds[3].nomi())
	}
	result := bl.g.listKind(bl.g.taskHandleKind(payload))
	// kindInvalid: lookup — a List over a handle with no interned kind declines.
	if result == kindInvalid {
		panic("irbuild: ownerSpawnAll: listKind of a built task handle is always interned")
	}
	return bl.concHostEmit(t, host, result, args.temps...)
}

// stdShortCallPlan plans a call writing some of a defaulted std function's
// parameters: the written arguments in the plan's evaluation order at their
// slots, then each omitted slot filled with the declaring module's
// `_DEFAULT<slot>` accessor (fillFromAccessors), and a call of the full
// body.
func (bl *irScalarBuilder) stdShortCallPlan(t *ast.Call) (*irQualPlan, irQualArgs, bool) {
	f := bl.stdShortCallee(t)
	if f == nil || !f.lowerable() || f.decl == nil {
		panic("irbuild: stdShortCallPlan: stdShortCallShape already required a lowerable std function with a declaration, the one the record names")
	}
	return bl.stdShortCallPlanFor(t, f)
}

// stdShortCallPlanFor is stdShortCallPlan's plan against f, whose full body
// and default accessors are the ones its canonical function
// records: the cached lowering's, or a per-program instance's view
// (stdUnretainedShortCall).
func (bl *irScalarBuilder) stdShortCallPlanFor(t *ast.Call, f *stdFunc) (*irQualPlan, irQualArgs, bool) {
	canon := f
	if f.canon != nil {
		canon = f.canon
	}
	plan, planned := bl.g.callPlan(t, len(f.params))
	if !planned || canon.irBody == nil {
		return nil, irQualArgs{}, false
	}
	for _, slot := range plan.defaulted {
		if !callDefaultFill(f, slot) || canon.irSlot[slot] == nil {
			return nil, irQualArgs{}, false
		}
	}
	width := len(f.params)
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
	// Each omitted slot takes its parameter's kind, which its accessor
	// answers; the written ones must already be theirs, since each accessor
	// takes the slots before its own.
	for _, slot := range plan.defaulted {
		args.kinds[slot] = f.params[slot]
	}
	if !irSlotSignature(args.kinds, f.params, f.result) {
		return nil, irQualArgs{}, false
	}
	// The omitted slots fill as every other call's do (fillFromAccessors):
	// the written operands held, then each slot's accessor in ascending
	// order over the slots before it, each held, so a later default reads
	// the earlier one's value and each runs once.
	home := defaultHome{accessor: func(slot int) *ir.Symbol { return canon.irSlot[slot].Sym() }}
	if !bl.fillFromAccessors(t, args.kinds, args.temps, args.mobile, home, width) {
		return nil, irQualArgs{}, false
	}
	return &irQualPlan{token: f, name: f.key, result: f.result, sym: canon.irBody.Sym()}, args, true
}

// irSlotSignature reports whether a call's slots, which a hole makes differ
// from its written arguments, are params kind for kind, each an operand a
// call carries, with a result a call answers.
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

// stdShortCall lowers `Owner.method(args)` when it leaves some of a
// defaulted std function's parameters out, by writing fewer arguments or
// by naming the ones it writes, and the declaring module retained its body
// and default accessors for the VM. The function is the one the call's
// record names (stdShortCallee), however the call spells its owner. handled
// is false when the call is not that shape, so the caller's ordinary routes
// answer it.
func (bl *irScalarBuilder) stdShortCall(t *ast.Call) (ir.Temp, kind, bool, bool, bool) {
	g := bl.g
	// A stdlib module's own test body calls the module's types as the std
	// types they are, against default accessors the cached lowering already
	// built (stdTestOwnType). Another std module's body calls the accessors
	// the callee's module built, once that module is lowered
	// (stdShortCalleeLowered): `NaiveDateTime.from_instant(i)` in
	// std/json, whose default `Duration.seconds(0)` names what std/json
	// need not import.
	if g.std == nil || bl.rowsUnrecorded(t) {
		return ir.NoTemp, kindInvalid, false, false, false
	}
	if g.stdModule != "" && !bl.stdTestOwnType() && !bl.stdShortCalleeLowered(t) {
		return ir.NoTemp, kindInvalid, false, false, false
	}
	if !bl.stdShortCallShape(t) {
		return ir.NoTemp, kindInvalid, false, false, false
	}
	plan, args, ok := bl.stdShortCallPlan(t)
	if !ok {
		if v, k, mobile, lowered, handled := bl.stdUnretainedShortCall(t); handled {
			return v, k, mobile, lowered, true
		}
		return ir.NoTemp, kindInvalid, false, false, true
	}
	v, k, mobile, ok := bl.qualEmit(t, args, plan)
	return v, k, mobile, ok, true
}

// stdShortCallRoute lowers a call of a std function that leaves some of its
// parameters to their defaults (stdShortCall), however the call spells the
// callee: qualified (`base64.encode(b)`, `Float.round(x)`) or a name an
// import binds (`encode(b)` after `import std::base64.{encode}`), piped or
// not. The function is the one the call's record names (stdShortCallee).
// handled is false when the record names no std function or the call is
// not that shape, so the caller's other routes answer it.
func (bl *irScalarBuilder) stdShortCallRoute(t *ast.Call) (ir.Temp, kind, bool, bool, bool) {
	if bl.stdShortCallee(t) == nil {
		return ir.NoTemp, kindInvalid, false, false, false
	}
	if bl.recording > 0 && namedArgNode(t.Args) == nil && bl.stdShortCallShape(t) {
		// Inside an assertion subject, its rows recorded after the call as
		// any other qualified call's are.
		v, k, mobile, ok := bl.recordedQualCall(t, func() (ir.Temp, kind, bool, bool) {
			v, k, mobile, ok, _ := bl.stdShortCall(t)
			return v, k, mobile, ok
		})
		return v, k, mobile, ok, true
	}
	if bl.recording > 0 && namedArgNode(t.Args) != nil && bl.stdShortCallShape(t) && bl.stdShortCallLeavesAHole(t) {
		// Inside an assertion subject a named call that leaves out a default
		// before a written slot (`String.join_list(xs, l, width: .Short)`)
		// lowers as it does outside one; its operands record no rows, since
		// the hole's default sits between them.
		recording := bl.recording
		bl.recording = 0
		v, k, mobile, ok, handled := bl.stdShortCall(t)
		bl.recording = recording
		if handled {
			return v, k, mobile, ok, true
		}
	}
	return bl.stdShortCall(t)
}

// stdShortCalleeLowered reports whether a std module's call of another
// module's function that leaves parameters to their defaults, positional
// (`Reader.chunks(r)`) or named (`Bytes.index_of(b, n, from: i)`, which
// leaves `stop` out), names a body and default accessors that module has
// already lowered. The call fills the omitted slots from those accessors
// in its plan's order (stdShortCallPlanFor), wherever they fall. A module
// lowered later builds them then, so the call declines through the
// ordinary routes.
func (bl *irScalarBuilder) stdShortCalleeLowered(t *ast.Call) bool {
	f := bl.stdShortCallee(t)
	if f == nil || !f.lowerable() || f.pkg == bl.g.pkg {
		return false
	}
	canon := f
	if f.canon != nil {
		canon = f.canon
	}
	plan, planned := bl.g.callPlan(t, len(f.params))
	if !planned || len(plan.defaulted) == 0 || canon.irBody == nil {
		return false
	}
	for _, slot := range plan.defaulted {
		if canon.irSlot[slot] == nil {
			return false
		}
	}
	return true
}

// stdUnretainedShortCall lowers a call that writes a prefix of a defaulted
// std function's parameters, or names some of them, when the cache retained
// neither the function nor its default accessors because its body reaches a
// call a program builds for itself (stdUnretainedMonoBody: a generic
// sibling, a std interface default): `Decimal.format(d, locale)`, whose
// `fraction` defaults to `scale_digits(Decimal.scale(d))`. A default is
// Nomi of f's module, so it is lowered there: the instance's gen builds f's
// default accessors beside its body, as the cached
// lowering builds a retained function's (stdInstances.build), and the call
// is planned against them as stdShortCallPlan plans a retained one. handled
// is false when the function is not such a body.
func (bl *irScalarBuilder) stdUnretainedShortCall(t *ast.Call) (ir.Temp, kind, bool, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool, bool) { return ir.NoTemp, kindInvalid, false, false, false }
	s := bl.g.stdInsts
	if s == nil {
		return no()
	}
	f := bl.stdShortCallee(t)
	if f == nil || !f.lowerable() || f.decl == nil || len(f.decl.Params) != len(f.params) || !s.stdUnretainedMonoBody(f) {
		return no()
	}
	inst, why := s.instantiate(f, nil, nil, bl.g)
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
func (bl *irScalarBuilder) stdShortCallLeavesAHole(t *ast.Call) bool {
	f := bl.stdShortCallee(t)
	if f == nil || f.decl == nil {
		return false
	}
	plan, planned := bl.g.callPlan(t, len(f.params))
	if !planned {
		return false
	}
	_, contiguous := contiguousSlots(plan)
	return !contiguous
}

// stdShortCallShape reports that the std function the call's record names
// is lowerable and the call writes fewer arguments than it declares.
func (bl *irScalarBuilder) stdShortCallShape(t *ast.Call) bool {
	f := bl.stdShortCallee(t)
	return f != nil && f.lowerable() && bl.g.leavesDefaults(t, len(f.params))
}

// stdShortCallee is the std function the call t's record names, at the
// instance's types (calleeAt, analysis.Callee.Std), found by that identity
// (stdFuncByID): the function a call that writes some of a defaulted std
// function's parameters fills the rest of. A bare owner the program
// declares itself names the program's type, whose record names no std
// function. nil when the record names none.
func (bl *irScalarBuilder) stdShortCallee(t *ast.Call) *stdFunc {
	if bl.g.std == nil {
		return nil
	}
	return bl.g.stdFuncByID(bl.g.calleeAt(t).Std)
}

// stdDefault is a std enum field's default n, an rt constant, at kind k: an
// Int, or a wrapping distinct over one such as Duration.
func (bl *irScalarBuilder) stdDefault(at ast.Node, k kind, n int64) ir.Temp {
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

// irStdSlotRetain builds the `_DEFAULT<slot>` accessor of f for the VM
// with the one accessor builder (irSlotAccessor), in g, the declaring
// module's scope, and records it on f's canonical function.
func (g *gen) irStdSlotRetain(f *stdFunc, fd *ast.FuncDef, slot int) {
	if g.irMod == nil {
		return
	}
	sym := g.irCalleeSym(irSlotDefault{f, slot}, fmt.Sprintf("%s default %d", f.key, slot+1))
	fn := g.irSlotAccessor(fd, &fnSig{decl: fd, params: f.params}, sym, stdSlotName(f, slot), slot, irFromStd)
	if fn == nil {
		return
	}
	if f.canon != nil {
		f = f.canon
	}
	if f.irSlot == nil {
		f.irSlot = map[int]*ir.Func{}
	}
	f.irSlot[slot] = fn
}
