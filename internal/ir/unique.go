package ir

// Updates that may write in place.
//
// Every Nomi update makes a new value: `{..p, x: 1}` leaves `p` as it was.
// When nothing can read `p` again, a consumer may write the new fields into
// `p`'s own record instead of a copy, and no program can tell. Go keeps no
// run-time count of a value's holders, so the proof is static, and it is a
// property of the graph alone, as TailTransfers is: InPlaceUpdates computes
// it from the function and nothing else, and a consumer that never asks
// copies, which is always right.
//
// THE RULE. An update `d = update b, ...` may write in place when the value
// b holds was built in this activation and is held by nothing but b and the
// temporaries it was moved through, and none of those is read after the
// update. Concretely, over the ALIAS CLASS of b, the temporaries joined by
// Copy and Bind (a binding, a branch's slot, a loop's state):
//
//   - Fresh: every write of every member is a struct or record literal, an
//     update, or a Copy or Bind from a member, and no member is a parameter.
//     A call's result, a field read off another value, a `once`, a constant
//     and a parameter are not fresh: another holder may exist.
//   - Not escaped: every read of every member is a Copy or Bind into the
//     class, the base of an update, a field read (ProjField,
//     ProjRecordField), or a Return. Anything else may keep the value or
//     run code that does (a call, a host crossing, `dbg`, a construction
//     that stores it, a capture, a send, a deferred call's operand, a
//     comparison or rendering through an impl, an assertion): the whole
//     class is refused, wherever the read is. So is a class one of whose
//     bindings a RefLocal reads by its symbol, a read no operand shows. A
//     Return hands the value to the caller after the last instruction of
//     this activation, so it is an ordinary read: it only keeps the value
//     live.
//   - Last use: no member but the update's own destination is live after
//     the update, on any path, a fault edge's included.
//
// An update's result is a value of its own: when the update writes in
// place, every other holder of the old value is dead, and when it copies,
// the copy has no other holder. So the destination starts its own class
// unless a Copy joins it to the base's (a loop writing its state back), and
// the destination is the one member the last-use test excuses.
//
// The analysis is flow-insensitive about escape and conservative about
// aliasing: a class whose members could hold two values (a slot written by
// two literals) is held to the rule as one. Nothing unclear is eligible.

// InPlaceUpdates answers the updates of f (MakeUpdate) whose base no one
// can read after them, which a consumer may run by writing the new fields
// into the base's own value. It answers nil when f has none.
func InPlaceUpdates(f *Func) map[*Make]bool {
	var updates []*Make
	for _, b := range f.Blocks() {
		for _, in := range b.Instrs() {
			if m, isMake := in.(*Make); isMake && m.kind == MakeUpdate {
				updates = append(updates, m)
			}
		}
	}
	if len(updates) == 0 {
		return nil
	}
	n := f.NumTemps() + 1
	parent := make([]Temp, n)
	for i := range parent {
		parent[i] = Temp(i)
	}
	var find func(t Temp) Temp
	find = func(t Temp) Temp {
		for parent[t] != t {
			parent[t] = parent[parent[t]]
			t = parent[t]
		}
		return t
	}
	union := func(a, b Temp) {
		if a == NoTemp || b == NoTemp || int(a) >= n || int(b) >= n {
			return
		}
		ra, rb := find(a), find(b)
		if ra != rb {
			parent[ra] = rb
		}
	}
	for _, b := range f.Blocks() {
		for _, in := range b.Instrs() {
			switch mv := in.(type) {
			case *Copy:
				union(mv.Src(), mv.Dst())
			case *Bind:
				union(mv.Src(), mv.Dst())
			}
		}
	}
	// refused marks a class that is not fresh or escapes.
	refused := make([]bool, n)
	refuse := func(t Temp) {
		if t != NoTemp && int(t) < n {
			refused[find(t)] = true
		}
	}
	for _, p := range f.Params() {
		refuse(p.Temp)
	}
	// A RefLocal naming a binding reads it by symbol, a read no operand
	// shows: the bound value's class is refused.
	bound := map[*Symbol][]Temp{}
	for _, b := range f.Blocks() {
		for _, in := range b.Instrs() {
			if bd, isBind := in.(*Bind); isBind {
				bound[bd.Sym()] = append(bound[bd.Sym()], bd.Dst())
			}
		}
	}
	for _, b := range f.Blocks() {
		for _, in := range b.Instrs() {
			if r, isRef := in.(*Ref); isRef && r.Kind() == RefLocal {
				for _, t := range bound[r.Sym()] {
					refuse(t)
				}
			}
		}
	}
	var buf []Temp
	for _, b := range f.Blocks() {
		for _, in := range b.Instrs() {
			switch x := in.(type) {
			case *Copy, *Bind:
				// A move within the class.
			case *Make:
				switch x.kind {
				case MakeStruct, MakeRecord:
				case MakeUpdate:
					// The base is the update's to take; a member among the
					// new values is stored into the result.
					for _, t := range x.ops[1:] {
						refuse(t)
					}
					continue
				default:
					refuse(x.dst)
				}
				buf = x.AppendUses(buf[:0])
				for _, t := range buf {
					refuse(t)
				}
				continue
			case *Proj:
				if x.kind != ProjField && x.kind != ProjRecordField {
					refuse(x.subj)
				}
				refuse(x.dst)
				continue
			default:
				refuse(in.Dst())
				buf = in.AppendUses(buf[:0])
				for _, t := range buf {
					refuse(t)
				}
				continue
			}
		}
		if t := b.Term(); t != nil {
			if _, isRet := t.(*Return); !isRet {
				buf = t.AppendUses(buf[:0])
				for _, u := range buf {
					refuse(u)
				}
			}
		}
	}
	// The temporaries the last-use test asks about: the members of each
	// candidate update's class, numbered densely.
	index := make([]int32, n)
	for i := range index {
		index[i] = -1
	}
	members := map[Temp][]Temp{}
	for _, u := range updates {
		base := u.ops[0]
		if base == NoTemp || int(base) >= n || base == u.dst || refused[find(base)] {
			continue
		}
		members[find(base)] = nil
	}
	if len(members) == 0 {
		return nil
	}
	k := 0
	for t := Temp(1); int(t) < n; t++ {
		class := find(t)
		if ms, isCandidate := members[class]; isCandidate {
			index[t] = int32(k)
			k++
			members[class] = append(ms, t)
		}
	}
	live := newLiveness(f, index, k)
	out := map[*Make]bool{}
	for _, b := range f.Blocks() {
		live.walk(b, func(in Instr, after bitset) {
			u, isMake := in.(*Make)
			if !isMake || u.kind != MakeUpdate {
				return
			}
			ms, isCandidate := members[find(u.ops[0])]
			if !isCandidate || u.ops[0] == u.dst {
				return
			}
			for _, t := range ms {
				if t != u.dst && after.has(int(index[t])) {
					return
				}
			}
			out[u] = true
		})
	}
	if len(out) == 0 {
		return nil
	}
	return out
}

// bitset is a set of dense indices.
type bitset []uint64

func newBitset(k int) bitset { return make(bitset, (k+63)/64) }

func (s bitset) has(i int) bool { return s[i/64]&(1<<(i%64)) != 0 }
func (s bitset) add(i int)      { s[i/64] |= 1 << (i % 64) }
func (s bitset) del(i int)      { s[i/64] &^= 1 << (i % 64) }

// or adds o to s and reports whether s grew.
func (s bitset) or(o bitset) bool {
	grew := false
	for i, w := range o {
		if s[i]|w != s[i] {
			s[i] |= w
			grew = true
		}
	}
	return grew
}

// liveness is a backward liveness over the temporaries index numbers (the
// rest are not tracked). A block's fault edge is a successor of every
// instruction in it: what its handler reads is live throughout the block.
type liveness struct {
	index []int32
	k     int
	in    map[BlockID]bitset
	buf   []Temp
	succs []BlockID
}

func newLiveness(f *Func, index []int32, k int) *liveness {
	l := &liveness{index: index, k: k, in: map[BlockID]bitset{}}
	blocks := f.Blocks()
	for _, b := range blocks {
		l.in[b.ID()] = newBitset(k)
	}
	for changed := true; changed; {
		changed = false
		for i := len(blocks) - 1; i >= 0; i-- {
			b := blocks[i]
			in := l.walk(b, nil)
			if l.in[b.ID()].or(in) {
				changed = true
			}
		}
	}
	return l
}

// walk runs backward over b from its live-out, calling at (when non-nil)
// with each instruction and the set live just after it, and answers b's
// live-in.
func (l *liveness) walk(b *Block, at func(Instr, bitset)) bitset {
	live := newBitset(l.k)
	var fault bitset
	if h, has := b.Fault(); has {
		if s, ok := l.in[h]; ok {
			fault = s
		}
	}
	if t := b.Term(); t != nil {
		l.succs = t.AppendSuccessors(l.succs[:0])
		for _, s := range l.succs {
			if in, ok := l.in[s]; ok {
				live.or(in)
			}
		}
		l.buf = t.AppendUses(l.buf[:0])
		for _, u := range l.buf {
			l.use(live, u)
		}
	}
	if fault != nil {
		live.or(fault)
	}
	instrs := b.Instrs()
	for i := len(instrs) - 1; i >= 0; i-- {
		in := instrs[i]
		if at != nil {
			at(in, live)
		}
		if d := in.Dst(); d != NoTemp && int(d) < len(l.index) && l.index[d] >= 0 {
			live.del(int(l.index[d]))
		}
		l.buf = in.AppendUses(l.buf[:0])
		for _, u := range l.buf {
			l.use(live, u)
		}
		if fault != nil {
			live.or(fault)
		}
	}
	return live
}

func (l *liveness) use(live bitset, t Temp) {
	if t != NoTemp && int(t) < len(l.index) && l.index[t] >= 0 {
		live.add(int(l.index[t]))
	}
}
