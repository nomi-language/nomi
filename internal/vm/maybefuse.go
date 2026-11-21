package vm

import (
	"fmt"
	"math"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// A fused Maybe: a crossing that answers a Maybe or a Result whose every
// use takes it apart at once, `case Map.get(m, k)` with `Some(v)` and `None`
// arms, `Vector.get(v, i)?` or `case String.to_int(s)`. The compiler keeps
// the value as registers instead of a record: the payload of a Some or an
// Ok in a register of the payload's bank (a word for an Int, a string for a
// Bytes; the temporary's own reference register for a payload kept boxed),
// the record a None or an Err is in the temporary's own reference register,
// and a word register holding 1 for a Some or an Ok and 0 otherwise. The
// variant tests read the word (opTagIs), the payload read moves the
// payload's register (opProjM), and `?` leaves only on a 0 (opTryM). A Some
// or an Ok is then no allocation at all, and neither is its payload.
//
// A crossing fuses when it can answer in parts: Map.get, Vector.get and
// Vector.set by their fast paths below, and every adapter whose register
// form carries a Maybe or a Result with a payload of one part
// (hostadapt.Regs.Carries, which internal/hostgen writes for every such
// binding): its operands are read from their registers and its payload
// written to the payload's register (hostslots.go), so `Bytes.get(data,
// i)` or `Bytes.uint32_be_at(data, i)` in a loop boxes nothing. A crossing
// with neither keeps its record, which fusing would only take apart.
//
// A use the fused form cannot answer (a return of the value, a call that
// takes it, a copy, a test of another enum) keeps the record: the compiler
// fuses a temporary only when every use is one of the three. A None or an
// Err in the reference register is the record it is, so a payload read of
// an Err and `?` run their handlers over it and report what they reported.
//
// Anything that reads the temporary boxed (a stopped frame's variables, an
// assertion's trace, a handler) gets the Maybe rebuilt (frame.readPacked).
// A debug machine fuses as a plain one does, so its bytecode is the plain
// one plus its hooks. A debug or profiling machine's crossing goes through
// hookedCallHost instead of the fast path, as opHost's does, so the debugger
// records it and the profiler samples at its return.

// fastMaybe is a fused crossing's fast path: the lookup, done in the loop over
// the operands' registers, the adapter's register form, or none, for a
// crossing that runs what it lands on and takes the record it answers apart.
type fastMaybe uint8

const (
	fastNone fastMaybe = iota
	fastMapGet
	fastVectorGet
	fastVectorSet
	fastRegs
)

// fusedIntrinsics are the intrinsics that answer a Maybe in registers, with
// their fast paths. An adapter answers in parts by its register form
// instead.
var fusedIntrinsics = map[string]fastMaybe{
	"Map.get":    fastMapGet,
	"Vector.get": fastVectorGet,
	"Vector.set": fastVectorSet,
}

// fastPathOf is how a crossing named name answers in parts, or fastNone.
func (m *Machine) fastPathOf(name string) fastMaybe {
	if intr := m.hosts[name].fn; intr != nil {
		return fusedIntrinsics[name]
	}
	if r, err := m.adapterRegs(name); err == nil && r != nil && r.Carries && len(r.Out) <= 1 {
		return fastRegs
	}
	return fastNone
}

// carriesParts reports whether ty is the prelude's Maybe or Result, the two
// enums a fused temporary holds.
func carriesParts(ty *ir.ValType) bool {
	if ty == nil || ty.Kind() != ir.KindEnum || ty.Sym() == nil {
		return false
	}
	name := ty.Sym().Name()
	return name == maybeDesc.Name || name == resultDesc.Name
}

// fuseMaybes picks the crossings whose Maybe the function keeps in registers
// (valueGroups, whose uses are the variant tests, the payload reads and `?`)
// and gives each a word register for its tag. It runs after
// assignRegisters, so the tags take the registers after every temporary's.
func (cp *compiler) fuseMaybes() {
	root, groups := cp.valueGroups(func(in ir.Instr) bool {
		call, isCall := in.(*ir.Call)
		if !isCall || !carriesParts(cp.typeOf(call.Dst())) {
			return false
		}
		site, _, crosses := cp.hostSite(call)
		return crosses && cp.m.fastPathOf(site.Callee().Name()) != fastNone
	}, func(in ir.Instr) ir.Temp {
		switch n := in.(type) {
		case *ir.Match:
			if fusedMatch(n) {
				return n.Subject()
			}
		case *ir.Proj:
			if fusedProj(n) {
				return n.Subject()
			}
		case *ir.Try:
			return n.Src()
		}
		return ir.NoTemp
	}, false, nil)
	if len(groups) == 0 {
		return
	}
	// A payload every read lands in one word or string register's bank
	// gets a register of that bank; any other stays boxed in the group's
	// own reference register.
	ptypes := map[ir.Temp]*ir.ValType{}
	plain := map[ir.Temp]bool{}
	for _, b := range cp.c.fn.Blocks() {
		for _, in := range b.Instrs() {
			p, isProj := in.(*ir.Proj)
			if !isProj || !fusedProj(p) {
				continue
			}
			g, isMember := root[p.Subject()]
			if !isMember {
				continue
			}
			ty := cp.typeOf(p.Dst())
			if prev, seen := ptypes[g]; seen && (classOf(prev) != classOf(ty) || prev.Kind() != ty.Kind()) {
				plain[g] = true
			}
			ptypes[g] = ty
		}
	}
	packs := map[ir.Temp]packedTemp{}
	for _, g := range groups {
		ty := cp.typeOf(g)
		p := packedTemp{kind: packMaybe, tag: uint32(cp.c.nW), result: ty.Sym().Name() == resultDesc.Name, payload: cp.c.locs[g]}
		cp.c.nW++
		if pt := ptypes[g]; pt != nil && !plain[g] {
			switch classOf(pt) {
			case bankW:
				p.payload, p.ptype = mkLoc(bankW, cp.c.nW), pt
				cp.c.nW++
			case bankS:
				p.payload, p.ptype = mkLoc(bankS, cp.c.nS), pt
				cp.c.nS++
			}
		}
		packs[g] = p
	}
	cp.fused = map[ir.Temp]uint32{}
	for t, g := range root {
		cp.fused[t] = packs[g].tag
		cp.pack(t, packs[g])
	}
}

// setPayload writes a fused crossing's Some or Ok payload v, boxed, into
// the payload's register of fused temporary t, and its tag 1.
func (fr *frame) setPayload(t ir.Temp, tag int, v any) {
	p := &fr.c.packed[t]
	switch p.payload.bank() {
	case bankW:
		w, big, ok := unboxWord(v)
		if !ok {
			fr.bad = fmt.Errorf("vm: %s: %s's payload holds %s and received %T", fr.fn.Name(), t, p.ptype, v)
			return
		}
		fr.stk.setWord(fr.wb+p.payload.reg(), w, big)
	case bankS:
		s, ok := unboxStr(v)
		if !ok {
			fr.bad = fmt.Errorf("vm: %s: %s's payload holds %s and received %T", fr.fn.Name(), t, p.ptype, v)
			return
		}
		fr.stk.s[fr.sb+p.payload.reg()] = s
	default:
		fr.stk.r[fr.rb+p.payload.reg()] = v
	}
	fr.stk.w[fr.wb+tag] = 1
}

// setNone writes a fused crossing's None or Err record v into fused
// temporary t's own reference register, and its tag 0. The adapter's None,
// under its own descriptor, is the shared one.
func (fr *frame) setNone(t ir.Temp, tag int, v any) {
	if _, _, isMaybe := maybeParts(v); isMaybe {
		v = noneValue
	}
	fr.stk.r[fr.rb+fr.c.locs[t].reg()], fr.stk.w[fr.wb+tag] = v, 0
}

// fusedMatch reports whether n is a variant test a fused Maybe or Result
// answers.
func fusedMatch(n *ir.Match) bool {
	if n.Kind() != ir.MatchVariant || !n.Answers() || n.Embeds() != nil || n.Sym() == nil {
		return false
	}
	switch n.Sym().Name() {
	case maybeDesc.Name:
		return n.Variant() == "Some" || n.Variant() == "None"
	case resultDesc.Name:
		return n.Variant() == "Ok" || n.Variant() == "Err"
	}
	return false
}

// fusedProj reports whether n is the payload read a fused Maybe answers.
func fusedProj(n *ir.Proj) bool {
	return n.Kind() == ir.ProjPayload && n.PayloadEmbeds() == nil && n.PayloadField() == "" && n.Index() == 0
}

// fusedUse compiles a use of a fused Maybe and reports whether in was one.
func (cp *compiler) fusedUse(in ir.Instr) bool {
	if cp.fused == nil {
		return false
	}
	switch n := in.(type) {
	case *ir.Call:
		tag, ok := cp.fused[n.Dst()]
		if !ok || !cp.hostCall(n) {
			return false
		}
		h := &cp.c.hostCalls[len(cp.c.hostCalls)-1]
		if h.fast = cp.m.fastPathOf(h.name); h.fast == fastRegs {
			if !cp.bindRegs(h, true) {
				h.fast = fastNone
			}
		}
		cp.c.code[len(cp.c.code)-1] = uint32(cp.op(opHostM, uint32(len(cp.c.hostCalls)-1)))
		cp.emit(tag)
		return true
	case *ir.Match:
		tag, ok := cp.fused[n.Subject()]
		if !ok {
			return false
		}
		want := uint32(0)
		if n.Variant() == "Some" || n.Variant() == "Ok" {
			want = 1
		}
		cp.emit(cp.op(opTagIs, uint32(cp.loc(n.Dst()).reg())), tag, want)
		return true
	case *ir.Proj:
		tag, ok := cp.fused[n.Subject()]
		if !ok {
			return false
		}
		cp.emit(cp.op(opProjM, uint32(n.Dst())), uint32(n.Subject()), tag, cp.handlerIndex(n))
		return true
	case *ir.Try:
		tag, ok := cp.fused[n.Src()]
		if !ok {
			return false
		}
		cp.emit(cp.op(opTryM, tag), cp.handlerIndex(n))
		return true
	}
	return false
}

// hostMaybe runs a fused crossing, leaving its payload in the payload's
// register, or the None or Err record in its destination's reference
// register, and its tag in word register tag of fr's window.
func (m *Machine) hostMaybe(fr *frame, h *hostCall, tag int) error {
	stk := fr.stk
	fast := h.fast
	if m.hooked {
		// The debugger records each crossing's operands and answer, and
		// the profiler takes its samples at a crossing's return. A
		// profiling machine reads no values, so it sets a vector as a
		// plain one does, in place when owned, inside its crossing.
		if fast == fastVectorSet && m.dbg == nil {
			var done bool
			_, err := m.profCross(fr, h.call, h.name, func() (any, error) {
				var err error
				done, err = m.vectorSetM(fr, h, tag)
				return nil, err
			})
			if done || err != nil {
				return err
			}
		}
		fast = fastNone
	}
	switch fast {
	case fastVectorGet:
		vl, il := fr.c.locs[h.args[0]], fr.c.locs[h.args[1]]
		if vl.bank() == bankR && il.bank() == bankW {
			if vec, ok := stk.r[fr.rb+vl.reg()].(rt.Vector[any]); ok {
				// A big index's word is math.MinInt64, which is past any
				// vector, as the big index is.
				if got := rt.VectorGet(vec, int64(stk.w[fr.wb+il.reg()])); got.Tag == rt.TagSome {
					fr.setPayload(h.dst, tag, got.Some)
				} else {
					fr.setNone(h.dst, tag, noneValue)
				}
				return nil
			}
		}
	case fastVectorSet:
		if done, err := m.vectorSetM(fr, h, tag); done || err != nil {
			return err
		}
	case fastRegs:
		carried, ran, err := fr.callSlots(h)
		if err != nil {
			return err
		}
		if !ran {
			// An operand of another kind, which the adapter refuses.
			break
		}
		sl := &stk.slots
		switch {
		case !carried:
			fr.setNone(h.dst, tag, sl.R[0])
		case len(h.regs.Out) == 0:
			fr.setPayload(h.dst, tag, rt.Unit{})
		default:
			st := h.regs.Out[0]
			if p := &fr.c.packed[h.dst]; fr.setLoc(p.payload, st, sl.W[0], sl.Big[0], sl.S[0], sl.R[0]) {
				stk.w[fr.wb+tag] = 1
			} else {
				fr.setPayload(h.dst, tag, slotValue(st, sl.W[0], sl.Big[0], sl.S[0], sl.R[0]))
			}
		}
		fr.clearSlots(h)
		return nil
	case fastMapGet:
		ml := fr.c.locs[h.args[0]]
		if ml.bank() == bankR {
			if mp, ok := stk.r[fr.rb+ml.reg()].(vmap); ok {
				if v, found, done := m.scalarKeyLookup(fr, mp, h.args[1]); done {
					if found {
						fr.setPayload(h.dst, tag, v)
					} else {
						fr.setNone(h.dst, tag, noneValue)
					}
					return nil
				}
			}
		}
	}
	// Any other operand: what the crossing lands on, the record it answers
	// taken apart.
	var args []any
	if m.dbg != nil {
		args = make([]any, len(h.args))
	} else {
		args = fr.hostArgs(len(h.args))
	}
	for i, t := range h.args {
		v, err := fr.read(t)
		if err != nil {
			clear(args)
			return err
		}
		args[i] = v
	}
	var v any
	var err error
	switch {
	case m.hooked:
		v, err = m.hookedCallHost(fr, h, args)
	case h.intr != nil:
		v, err = h.intr(m.boundAt(fr, h.name), h.call.Pos(), args)
	default:
		v, err = callAdapter(h.fn, fr.runtime, args)
	}
	if m.dbg == nil {
		clear(args)
	}
	if err != nil {
		return err
	}
	if payload, isSome := carriedPayload(v); isSome {
		fr.setPayload(h.dst, tag, payload)
	} else {
		fr.stk.r[fr.rb+fr.c.locs[h.dst].reg()], stk.w[fr.wb+tag] = v, 0
	}
	return nil
}

// vectorSetM is Vector.set's fast path: the vector and the index from their
// registers, the item as it reads, and the set written in place when the
// activation owns the vector (inplace.go), as opHost's in-place form does,
// so an owned set allocates nothing. done is false when an operand is not
// where the fast path reads it, for the intrinsic to answer.
func (m *Machine) vectorSetM(fr *frame, h *hostCall, tag int) (done bool, err error) {
	stk := fr.stk
	vl, il := fr.c.locs[h.args[0]], fr.c.locs[h.args[1]]
	if vl.bank() != bankR || il.bank() != bankW {
		return false, nil
	}
	box := stk.r[fr.rb+vl.reg()]
	vec, ok := box.(rt.Vector[any])
	if !ok {
		return false, nil
	}
	// A big index's word is math.MinInt64, which is past any vector, as
	// the big index is.
	index := int64(stk.w[fr.wb+il.reg()])
	if !rt.VectorInRange(vec, index) {
		fr.setNone(h.dst, tag, noneValue)
		return true, nil
	}
	item, err := fr.read(h.args[2])
	if err != nil {
		return true, err
	}
	owned := h.inPlace != nil && fr.owned&h.need == h.need
	fr.setPayload(h.dst, tag, vectorSetBox(box, vec, index, item, owned))
	return true, nil
}

// carriedPayload is a Some's or an Ok's payload, and false for any other
// value: a None or an Err, which a fused temporary holds as the record.
func carriedPayload(v any) (any, bool) {
	r, ok := enumRecord(v)
	if !ok || (!isEnum(r, maybeDesc.Name) && !isEnum(r, resultDesc.Name)) {
		return nil, false
	}
	if name := variantName(r); name != "Some" && name != "Ok" {
		return nil, false
	}
	return payloadOf(r)
}

// scalarKeyLookup looks key temporary t up in mp straight from its register
// when t holds a scalar, which hashes structurally and calls nothing: an Int
// of any size, a Float, a Bool, a Byte or a String is read without boxing
// (rt.MapLookupInt, a big Int's shadow as it is), and a reference that is a
// scalar as it is. done is false for any other key, which the intrinsic
// looks up.
func (m *Machine) scalarKeyLookup(fr *frame, mp vmap, t ir.Temp) (v any, found, done bool) {
	c, stk := fr.c, fr.stk
	l := c.locs[t]
	switch l.bank() {
	case bankW:
		i := fr.wb + l.reg()
		w := stk.w[i]
		switch c.types[t].Kind() {
		case ir.KindInt:
			if w == rt.BigWord {
				if big := stk.b[i]; big != nil {
					v, found = mapLookup(nil, mp, big)
					return v, found, true
				}
			}
			v, found = rt.MapLookupInt(mp, int64(w))
			return v, found, true
		case ir.KindFloat:
			v, found = rt.MapLookupFloat(mp, math.Float64frombits(w))
			return v, found, true
		case ir.KindBool:
			// A Bool and a Byte box without allocating.
			v, found = mapLookup(nil, mp, w != 0)
			return v, found, true
		case ir.KindByte:
			v, found = mapLookup(nil, mp, rt.Byte(w))
			return v, found, true
		}
	case bankS:
		if c.types[t].Kind() == ir.KindString {
			v, found = rt.MapLookupString(mp, stk.s[fr.sb+l.reg()])
			return v, found, true
		}
	case bankR:
		if c.packed != nil && c.packed[t].kind != packNone {
			return nil, false, false
		}
		key := stk.r[fr.rb+l.reg()]
		if key != nil && m.keysOver(nil, key) == nil {
			v, found = mapLookup(nil, mp, key)
			return v, found, true
		}
	}
	return nil, false, false
}
