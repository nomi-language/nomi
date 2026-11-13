package vm

import (
	"github.com/nomi-language/nomi/internal/ir"
)

// A split tuple: a tuple the function builds and only reads components of,
// as `case (a, b)` does with its subject, is kept as its components in
// registers instead of a record. The construction moves each operand into a
// register of the operand's bank, and each component read moves it out, so
// the tuple allocates nothing and a component read boxes nothing.
//
// The components are moved, not read from the operands' own registers at
// the projection, because an operand's register can be written again between
// the two (a loop's next iteration).
//
// A tuple splits when valueGroups stands for it (every use is a component
// read or a copy into its register) and every read lands in the bank its
// component lives in. A boxed read of the tuple (a stopped frame's
// variables) gets it rebuilt (frame.readPacked), so a debug machine splits as
// a plain one does.

// splitTuples picks the tuples the function keeps as components and gives
// each component a register. It runs after assignRegisters.
func (cp *compiler) splitTuples() {
	makes := map[ir.Temp]*ir.Make{}
	root, groups := cp.valueGroups(func(in ir.Instr) bool {
		n, isMake := in.(*ir.Make)
		if !isMake || n.Kind() != ir.MakeTuple || n.Arity() == 0 {
			return false
		}
		makes[n.Dst()] = n
		return true
	}, func(in ir.Instr) ir.Temp {
		if p, isProj := in.(*ir.Proj); isProj && p.Kind() == ir.ProjSlot {
			return p.Subject()
		}
		return ir.NoTemp
	})
	if len(groups) == 0 {
		return
	}
	// A read past the tuple, or into another bank, keeps the record.
	refused := map[ir.Temp]bool{}
	for _, b := range cp.c.fn.Blocks() {
		for _, in := range b.Instrs() {
			p, isProj := in.(*ir.Proj)
			if !isProj || p.Kind() != ir.ProjSlot {
				continue
			}
			g, isMember := root[p.Subject()]
			if !isMember {
				continue
			}
			mk := makes[g]
			if p.Index() >= mk.Arity() || cp.loc(p.Dst()).bank() != cp.loc(mk.Operand(p.Index())).bank() {
				refused[g] = true
			}
		}
	}
	parts := map[ir.Temp][]loc{}
	packs := map[ir.Temp]packedTemp{}
	for _, g := range groups {
		if refused[g] {
			continue
		}
		mk := makes[g]
		plan, planned := planMake(mk, cp.c.types[g], cp.typeOf)
		if !planned || plan.desc == nil || plan.shared != nil {
			continue
		}
		types := make([]*ir.ValType, mk.Arity())
		for i := range types {
			types[i] = cp.typeOf(mk.Operand(i))
		}
		ls := make([]loc, mk.Arity())
		for i := range ls {
			switch b := cp.loc(mk.Operand(i)).bank(); b {
			case bankW:
				ls[i] = mkLoc(b, cp.c.nW)
				cp.c.nW++
			case bankS:
				ls[i] = mkLoc(b, cp.c.nS)
				cp.c.nS++
			case bankR:
				ls[i] = mkLoc(b, cp.c.nR)
				cp.c.nR++
			default:
				ls[i] = mkLoc(bankNone, 0)
			}
		}
		parts[g] = ls
		packs[g] = packedTemp{kind: packTuple, desc: plan.desc, parts: ls, types: types}
	}
	if len(parts) == 0 {
		return
	}
	cp.split = map[ir.Temp][]loc{}
	for t, g := range root {
		if ls, splits := parts[g]; splits {
			cp.split[t] = ls
			cp.pack(t, packs[g])
		}
	}
}

// splitUse compiles the construction of a split tuple and the reads of its
// components, and reports whether in was one.
func (cp *compiler) splitUse(in ir.Instr) bool {
	if cp.split == nil {
		return false
	}
	switch n := in.(type) {
	case *ir.Make:
		ls, splits := cp.split[n.Dst()]
		if !splits {
			return false
		}
		first := true
		for i, l := range ls {
			if l.bank() == bankNone {
				continue
			}
			if !first {
				cp.at(n.Pos(), false, -1)
			}
			first = false
			cp.moveReg(l, cp.loc(n.Operand(i)))
		}
		if first {
			cp.emit(cp.op(opNop, 0))
		}
		return true
	case *ir.Proj:
		ls, splits := cp.split[n.Subject()]
		if !splits || n.Kind() != ir.ProjSlot {
			return false
		}
		d := cp.loc(n.Dst())
		if d.bank() == bankNone {
			cp.emit(cp.op(opNop, 0))
			return true
		}
		cp.moveReg(d, ls[n.Index()])
		return true
	}
	return false
}

// moveReg copies register src into register dst of the same bank.
func (cp *compiler) moveReg(dst, src loc) {
	o := opMovR
	switch dst.bank() {
	case bankW:
		o = opMovW
	case bankS:
		o = opMovS
	}
	cp.emit(cp.op(o, uint32(dst.reg())), uint32(src.reg()))
}
