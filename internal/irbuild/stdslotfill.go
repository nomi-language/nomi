package irbuild

import (
	"strconv"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// A NAMED ARGUMENT THAT SKIPS A DEFAULTED PARAMETER.
//
// stdnamedarg.go placed named arguments onto a std callee's slots and then
// stated one restriction as a refusal:
//
//	CONTIGUITY. A std call passes a dense positional prefix and
//	`stdCallArity` asks whether an arity-reduced wrapper exists for that
//	length, so the claimed slots must be exactly 0..n-1. Named arguments can
//	leave a HOLE — `Supervisor.new(restart: R, max_running: 1)` claims slots 0
//	and 2 — and no arity spells that.
//
// That is exactly right about the ARITY mechanism and it is the whole of the
// gap. The tour's "Where mutable state lives" block (concurrency.md:L1118)
// writes the hole:
//
//	Supervisor.new(max_running: 1, restart: Restart.Permanent)
//
// against `new(max_running: Int, shutdown_timeout: Duration = …, restart:
// Restart = …, backoff: Backoff = …, on_give_up: GiveUp = …)`, so slots 0 and 2
// are claimed and slot 1 — `shutdown_timeout`, which HAS a default — is not.
// Refusing it says the builder cannot name the default of a parameter whose
// default it already builds for the trailing case, which is not true.
//
// # WHY A PER-SLOT ACCESSOR AND NOT A WIDER WRAPPER FAMILY
//
// The arity wrappers are indexed by a LENGTH, and a hole needs a SLOT SET.
// Indexing them by slot set instead is 2^n functions per callee, decided at
// std-lowering time when no call site is known yet, so it prices a construct
// nobody wrote. One accessor per DEFAULTED PARAMETER is n functions and is
// enough: the holes are filled in ascending order, contiguity below the hole is
// what makes it a hole at all, and so slot i's accessor always has slots
// 0..i-1 in hand.
//
// It has to take them. A default MAY name an earlier parameter, or a name
// an earlier destructuring parameter binds, so the accessor's signature is
// the prefix and its body is slot's default, lowered with the prefix in
// hand. The builder is the one every accessor uses, a program file's and
// an interface function's too (irSlotAccessor, through irStdSlotRetain).
//
// # WHERE IT IS BUILT IS THE POINT, NOT AN IMPLEMENTATION DETAIL
//
// In the DECLARING module's gen, for emitStdDefaultWrappers' reason verbatim: a
// default is Nomi source belonging to the module that declared it, so
// `shutdown_timeout: Duration = Duration.seconds(5)` filled at the call site
// would need `Duration` resolvable in the CALLER's registry — and a caller that
// omits the argument has no reason to have imported it. Building the fill in
// std/supervisors' own module removes the question instead of answering it,
// and the caller sees a function of the prefix's shape.
//
// # EVALUATION ORDER
//
// Nomi evaluates every WRITTEN argument and then fills the omitted slots, and
// the arity wrappers reproduce that by construction — a default
// evaluated inside the callee necessarily runs after every argument at the call.
// An interior fill is built at the CALL, so it would otherwise interleave: a
// call's arguments are evaluated left to right, and a fill at slot 1 would run
// before a written argument at slot 2. So when a hole is being filled, EVERY
// written argument is forced into a temporary first — including the
// last-evaluated one, which the hole-free path deliberately leaves inline — and
// the fills are then the only thing left to evaluate. That restores "written
// arguments first, defaults after" for an effectful default.

// stdSlotName is the symbol name of the accessor that evaluates one std
// parameter's default.
func stdSlotName(f *stdFunc, slot int) string {
	return f.key + " default " + strconv.Itoa(slot)
}

// callDefaultFill reports whether one parameter has an accessor, read on the
// CANONICAL *stdFunc.
//
// Through the canonical pointer for callArityMin's reason: `bindStdSiblings` and
// `stdInstances.queue` both take `view := *f` copies, some of them before the
// lowering pass has run, and a frozen copy would report an accessor as absent
// for one that has since been built. Assigned only after `g.speculate`
// built it successfully, so a live read can never name a function the pass
// declined to build.
func callDefaultFill(f *stdFunc, slot int) bool {
	fills := f.defaultFill
	if f.canon != nil {
		fills = f.canon.defaultFill
	}
	return slot >= 0 && slot < len(fills) && fills[slot]
}

// emitStdSlotDefaults builds one accessor per defaulted parameter, recording
// each on f as it is built.
//
// Every defaulted parameter and not only the interior ones, because whether a
// parameter is interior is a property of a CALL SITE and no call site is known
// here. A trailing default therefore gets both an accessor and its arity
// wrapper; the wrapper is what a short positional call uses, and the accessor is
// what a call that skips it by name uses.
//
// Only beside a body this module holds, as irStdArityRetain requires: a body
// the shared lowering does not retain is built per program with its
// accessors (stdInstances.build) under the same linkage names, so the shared
// lowering defining some of them too would give a program two definitions
// of one name.
func (g *gen) emitStdSlotDefaults(f *stdFunc, fd *ast.FuncDef) {
	if len(fd.Params) != len(f.params) {
		return
	}
	if g.irMod == nil || g.irMod.FuncFor(g.irCalleeSym(fd, f.key)) == nil {
		return
	}
	for i, p := range fd.Params {
		if p.Default == nil {
			continue
		}
		// A parameter kind with no representation gives the accessor no
		// signature to build. `emitStdFunc` succeeding does not promise every
		// parameter projected, since `f.why` is about the whole signature, so
		// the check is here and not inherited.
		// kindInvalid: lookup — asks whether this slot's kind is representable; skipping leaves the hole unfillable and the contiguity refusal stands.
		if f.params[i] == kindInvalid || !slotPrefixRepresentable(f, i) {
			continue
		}
		if f.defaultFill == nil {
			f.defaultFill = make([]bool, len(f.params))
		}
		f.defaultFill[i] = true
		g.irStdSlotRetain(f, fd, i)
	}
}

// slotPrefixRepresentable reports whether every parameter BEFORE slot has a
// representable kind, which the accessor's signature needs because a default
// may name an earlier parameter.
func slotPrefixRepresentable(f *stdFunc, slot int) bool {
	for i := range slot {
		// kindInvalid: lookup — one unrepresentable prefix parameter means no accessor signature can be built.
		if f.params[i] == kindInvalid {
			return false
		}
	}
	return true
}

// highestSlot is the last parameter slot the plan claims, plus one — the length
// a filled argument vector has.
func highestSlot(plan argPlan) int {
	high := 0
	for _, s := range plan.slots {
		if s+1 > high {
			high = s + 1
		}
	}
	return high
}

// A GENERIC STD FUNCTION'S DEFAULT, FROM OUTSIDE ITS MODULE.
//
// The accessors above are built beside a body the shared lowering retains,
// and it retains no generic one: `Iter.sort_by<T, K>(source, direction:
// Direction = Direction.Ascending, key)` has no default accessor. A call
// that names `key:` and leaves `direction` out still needs the default as
// std/iter means it, where `Direction` is in scope and the checker's
// records of the default's nodes are; the caller's file may import
// neither. So the program builds the accessor, in a gen of the declaring
// module at the call's type arguments (stdInstances.defaultAccessor), with
// the same builder and over the same prefix as every other accessor, and
// the call fills the slot with a call to it over the operands before the
// slot. This holds whether the
// function's body is instantiated from std's source or the builder lowers
// the operation itself, as it does `Iter.sort_by`.

// stdTemplateDefaults is the generic function of another std module that
// rec's defaults belong to, or nil. A monomorphic std function's call never
// reaches here with a hole: stdShortCall plans it against the declaring
// module's accessors.
func (bl *irScalarBuilder) stdTemplateDefaults(fa *ast.FieldAccess, rec *analysis.DefaultedCall) *stdFunc {
	g := bl.g
	fd, isFunc := rec.Decl.(*ast.FuncDef)
	if !isFunc || g.std == nil || len(fd.Params) != len(rec.Params) {
		return nil
	}
	owner, module, isStd := bl.stdShortOwner(fa)
	if !isStd {
		return nil
	}
	for _, f := range g.stdShortCandidates(owner, fa.Field.Name, module) {
		if f.decl != fd || f.module == g.stdModule {
			continue
		}
		if g.stdInsts == nil {
			// The shared lowering builds no instance, so a body of it
			// that makes this call declines.
			if len(fd.TypeParams) != 0 {
				return f
			}
			continue
		}
		if tps, _ := g.stdInsts.stdTemplateParams(f); len(tps) != 0 {
			return f
		}
	}
	return nil
}

// fillStdTemplateDefaults fills each slot of temps the call t of f, a
// generic function of another std module, leaves to its default
// (defaulted, ascending), with a call of the accessor the program builds
// for that default at t's type arguments, passing it the operands before
// slot. Every written operand is held first, so the written arguments run
// before any default, as they do at every other call, and each filled
// slot is held before the next accessor reads it.
func (bl *irScalarBuilder) fillStdTemplateDefaults(t *ast.Call, f *stdFunc, kinds []kind, temps []ir.Temp, defaulted []int) bool {
	g := bl.g
	s := g.stdInsts
	if s == nil {
		panic("irbuild: fillStdTemplateDefaults: only a body of the shared lowering has no instance table, and no std body names a parameter past the omitted default of another module's generic function (Iter.sort_by is the one such function)")
	}
	// The call names the function itself, so every type argument is the
	// checker's for the call: no receiver selected an impl block.
	tps, _ := s.stdTemplateParams(f)
	args, types, ok := g.calleeTypedArgs(t.Func, tps)
	if !ok {
		return false
	}
	accessors, ok := g.stdDefaultAccessors(f, tps, args, types, defaulted)
	if !ok {
		return false
	}
	bl.fillStdInstDefaults(t, kinds, temps, accessors)
	return true
}

// stdDefaultAccessors is the accessor of each default of f's instance at
// args that a call leaves out (defaulted, ascending), built at the same
// type arguments (stdInstances.defaultAccessor). ok is false when one does
// not build, whose reason it notes.
func (g *gen) stdDefaultAccessors(f *stdFunc, tps []string, args []kind, types []analysis.Type, defaulted []int) ([]*stdInst, bool) {
	out := make([]*stdInst, len(defaulted))
	for i, slot := range defaulted {
		inst, why := g.stdInsts.defaultAccessor(f, tps, args, types, slot, g)
		if inst == nil {
			g.dc.note(why)
			return nil, false
		}
		out[i] = inst
	}
	return out, true
}

// fillStdInstDefaults fills the slot of temps each of accessors answers
// (stdDefaultAccessors), ascending, with a call of it over the operands
// before the slot. Every written operand is held first, so the written
// arguments run before any default, as they do at every other call, and
// each filled slot is held before the next accessor reads it.
func (bl *irScalarBuilder) fillStdInstDefaults(at ast.Node, kinds []kind, temps []ir.Temp, accessors []*stdInst) {
	g := bl.g
	pos := g.irNodePos(at)
	for i, tmp := range temps {
		if tmp == ir.NoTemp || irHeldValue(bl.f, tmp, bl.sides) {
			continue
		}
		cp := ir.NewCopy(pos, bl.f.NewTemp(), tmp)
		bl.b.Append(cp)
		bl.side(cp.Dst(), irScalarSide{k: kinds[i], copy: irCopyForce})
		temps[i] = cp.Dst()
	}
	for _, inst := range accessors {
		slot := inst.slot
		// The instance's signature is held to operand kinds (queue).
		k := g.stdProgHere(inst.view.params[slot])
		c := ir.NewCall(pos, bl.f.NewTemp(), ir.OrdinaryCall, inst.sym, temps[:slot]...)
		bl.b.Append(c)
		bl.side(c.Dst(), irScalarSide{k: k})
		cp := ir.NewCopy(pos, bl.f.NewTemp(), c.Dst())
		bl.b.Append(cp)
		bl.side(cp.Dst(), irScalarSide{k: k, copy: irCopyForce})
		temps[slot], kinds[slot] = cp.Dst(), k
	}
}
