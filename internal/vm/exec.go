package vm

import (
	"errors"
	"fmt"
	"math"
	"math/bits"
	"strings"
	"sync"
	"sync/atomic"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// regStack is one goroutine's register stack: three banks, each a stack of
// windows. An activation's window starts at the bank tops when it is entered
// and is popped when it exits. See bytecode.go for which values live where.
//
// A STACK BELONGS TO ONE GOROUTINE AT A TIME. A bytecode call runs its callee
// on the caller's stack. A call that arrives from Go — a Run, a host callback,
// an iteration driver, a task body — takes a stack from stackPool and returns
// it when the activation exits, because a callback can run on a goroutine
// other than the one that created it (a lazy sequence handed to a task), and
// nothing the callback receives says which goroutine it is on.
type regStack struct {
	w []uint64
	s []string
	r []any
	// b is the word bank's shadow: b[i] is the big Int (*rt.BigInt) word
	// w[i] holds when w[i] is rt.BigWord, and nil when that word is the
	// int64 math.MinInt64. It is read only beside a word of rt.BigWord, so
	// an entry beside any other word may be stale, and every write of an
	// Int word that may be rt.BigWord writes its shadow too. See the
	// package doc, "Big Ints in the word bank".
	b []any
	// bigs says a big Int has been written to b since the stack was last
	// parked, so a closing window clears its shadows for the collector.
	bigs bool
	// wt, st and rt are the bank tops.
	wt, st, rt int
	// The last return: its value in the bank rcls names, and the value's
	// type, which boxing it needs. A word return of rt.BigWord has its
	// shadow in rr.
	rw   uint64
	rs   string
	rr   any
	rcls bank
	rty  *ir.ValType
	// A return in parts (rcls retParts): the components of a tuple the
	// returning function kept split (tuplesplit.go), copied out of its
	// window by bank and position, rpb holding the shadow beside each word,
	// and rpack how they box. See setRetParts, ret and deliver.
	rpw   []uint64
	rpb   []any
	rps   []string
	rpr   []any
	rpack *packedTemp
	// Scratch for a tail transfer's arguments, which move from the caller's
	// window into the callee's at the same base. tb holds the shadow of
	// each word in tw.
	tw []uint64
	tb []any
	ts []string
	tr []any
	// slots carry a crossing's operands into an adapter's register form,
	// and its answer back (hostslots.go). The crossing clears them.
	slots hostadapt.Slots
	// frames are the activation records of this stack's activations, reused
	// by depth on the stack: nf are in use. A frame is not allocated per
	// call, because the recursion through loop and exec makes Go's escape
	// analysis move one declared in the loop to the heap.
	frames []*frame
	nf     int
	// hw is the most records in use since the stack was last parked.
	hw int
	// hostViews are, by call depth, the machine an intrinsic called at that
	// depth on this stack was last handed (boundAt).
	hostViews []hostView
	// thread is the debugger's record of the goroutine using this stack, on
	// a debug machine. See debug.go.
	thread *thread
	// profParent is the frame that started this stack's first activation
	// from Go, and profVia the host function it crossed through, on a
	// profiling machine. See profile.go.
	profParent *frame
	profVia    string
}

// newFrame is the activation record for the next activation on s, with its
// per-activation state cleared. The caller sets the function, the runtime
// frame, the depth, testBody and the window.
//
// THE STATE IS CLEARED FIELD BY FIELD, AND ONLY WHERE IT IS SET, rather than
// by assigning a zero frame: that is a 22-word write with barriers on every
// call, and these fields are empty on almost every record. They are cleared
// here rather than at exit because a record a recovered panic unwound past
// is reused without its exit having run.
func (s *regStack) newFrame() *frame {
	if s.nf == len(s.frames) {
		s.frames = append(s.frames, &frame{stk: s, level: s.nf})
	}
	fr := s.frames[s.nf]
	if fr.trace != nil || fr.stages != nil || fr.deferred != nil || fr.releases != nil || fr.next != nil || fr.bad != nil {
		fr.trace, fr.stages, fr.deferred, fr.releases, fr.next, fr.bad = nil, nil, nil, nil, nil, nil
	}
	fr.guarded, fr.stdEntry, fr.owned = false, nil, 0
	s.nf++
	if s.nf > s.hw {
		s.hw = s.nf
	}
	return fr
}

var stackPool = sync.Pool{New: func() any {
	return &regStack{w: make([]uint64, 256), b: make([]any, 256), s: make([]string, 64), r: make([]any, 128)}
}}

// push opens a window for c at the bank tops and answers its bases.
func (s *regStack) push(c *code) (wb, sb, rb int) {
	wb, sb, rb = s.wt, s.st, s.rt
	s.reserve(wb+c.nW, sb+c.nS, rb+c.nR)
	s.wt, s.st, s.rt = wb+c.nW, sb+c.nS, rb+c.nR
	return
}

// reserve grows each bank to at least the given length.
func (s *regStack) reserve(w, str, r int) {
	if w > len(s.w) {
		s.w = append(s.w, make([]uint64, w-len(s.w)+len(s.w))...)
		s.b = append(s.b, make([]any, len(s.w)-len(s.b))...)
	}
	if str > len(s.s) {
		s.s = append(s.s, make([]string, str-len(s.s)+len(s.s))...)
	}
	if r > len(s.r) {
		s.r = append(s.r, make([]any, r-len(s.r)+len(s.r))...)
	}
}

// pop closes fr's window, clearing its strings and references so the
// collector does not see them, and releases its activation record. Setting
// the tops and the record count to the frame's own, rather than counting
// down, is what makes a stack a recovered panic unwound through consistent
// again at the next exit below it.
func (s *regStack) pop(fr *frame) {
	if s.st > fr.sb {
		clear(s.s[fr.sb:s.st])
	}
	if s.rt > fr.rb {
		clear(s.r[fr.rb:s.rt])
	}
	if s.bigs && s.wt > fr.wb {
		clear(s.b[fr.wb:s.wt])
	}
	s.wt, s.st, s.rt = fr.wb, fr.sb, fr.rb
	s.nf = fr.level
}

// spareStack is a register stack no activation is using. getStack takes it
// with one atomic swap, which serves the common case of one callback at a
// time; the pool serves the rest. Process-wide rather than per machine,
// because a host opens a machine per run and a stack parked on a discarded
// machine would never be reused.
var spareStack atomic.Pointer[regStack]

// getStack is a register stack for a call that arrives from Go.
func getStack() *regStack {
	if s := spareStack.Swap(nil); s != nil {
		return s
	}
	return stackPool.Get().(*regStack)
}

// putStack returns a stack getStack answered, with its tops at zero. The
// activation records it used are cleared, so a parked stack does not keep a
// finished program's functions reachable.
func putStack(s *regStack) {
	for _, fr := range s.frames[:s.hw] {
		// The references that would keep a program reachable; newFrame
		// clears the rest on reuse.
		fr.c, fr.fn, fr.runtime = nil, nil, nil
	}
	clear(s.hostViews)
	// No last return: a stack parked after a return in parts would hand
	// the next activation a retParts with no pack to box it by.
	s.rr, s.rty, s.rcls, s.nf, s.hw = nil, nil, bankNone, 0, 0
	clear(s.rpb)
	clear(s.rpr)
	s.rpack = nil
	s.profParent, s.profVia = nil, ""
	if s.bigs {
		clear(s.b)
		clear(s.tb)
		s.bigs = false
	}
	if spareStack.CompareAndSwap(nil, s) {
		return
	}
	stackPool.Put(s)
}

// fnSlot is one function's entry in the program's function table: its graph
// and its bytecode, compiled on the first call.
type fnSlot struct {
	f    *ir.Func
	code atomic.Pointer[code]
	// value is the function as a value with no captures and no kept app
	// fields, built on the first reference and shared by every later one.
	value atomic.Pointer[functionValue]
	// bound is the last value made keeping app fields, reused while those
	// fields are the ones in force: in a program that replaces no field,
	// every reference after the first.
	bound atomic.Pointer[functionValue]
}

// named is the slot's function as a value.
func (s *fnSlot) named() *functionValue {
	if v := s.value.Load(); v != nil {
		return v
	}
	v := &functionValue{body: s.f, slot: s, arity: len(s.f.Params())}
	if !s.value.CompareAndSwap(nil, v) {
		return s.value.Load()
	}
	return v
}

// keeping is the slot's function as a value with no captures that keeps
// kept, the app fields in force where it is made (rt.KeptFields).
func (s *fnSlot) keeping(kept *rt.AppFields) *functionValue {
	if kept == nil {
		return s.named()
	}
	if v := s.bound.Load(); v != nil && v.kept == kept {
		return v
	}
	v := &functionValue{body: s.f, slot: s, arity: len(s.f.Params()), kept: kept}
	s.bound.Store(v)
	return v
}

// codeTable is the machine's function table. Shared by every view of one
// machine, so a function is compiled once per machine.
type codeTable struct {
	slots sync.Map // *ir.Func -> *fnSlot
	// borrows is borrowsParam's memo: per function, a mask of the
	// parameters it reads only through tuple projections (lend.go).
	borrows sync.Map // *ir.Func -> uint64
	// own is what each function's returns hand a caller (inplace.go).
	own ownTable
	// inlinable and taken are inlinable's and takenApart's memos: per
	// function, whether its body may be compiled into a caller and the
	// parameters it only takes apart (inline.go).
	inlinable sync.Map // *ir.Func -> bool
	taken     sync.Map // *ir.Func -> map[int]paramGroup
}

func (m *Machine) slotFor(f *ir.Func) *fnSlot {
	if s, ok := m.codes.slots.Load(f); ok {
		return s.(*fnSlot)
	}
	s, _ := m.codes.slots.LoadOrStore(f, &fnSlot{f: f})
	return s.(*fnSlot)
}

// codeOf is f's bytecode, compiling it on first use.
func (m *Machine) codeOf(s *fnSlot) *code {
	if c := s.code.Load(); c != nil {
		return c
	}
	c := m.compile(s.f)
	if !s.code.CompareAndSwap(nil, c) {
		return s.code.Load()
	}
	return c
}

// frame is one activation: its function's bytecode, its window on the
// register stack, and the state an activation carries beside its registers.
type frame struct {
	c   *code
	fn  *ir.Func
	stk *regStack
	// wb, sb and rb are the window's bases in each bank.
	wb, sb, rb int
	runtime    *rt.Frame
	// trace is the `values:` rows an assertion in THIS activation has
	// recorded so far. Per activation because that is the assertion trace
	// boundary: a callee's comparisons must not reach its caller's report.
	// See assert.go.
	trace []rt.AssertionValueContext
	// stages is the `pipeline values:` rows a piped `testing.check` in this
	// activation has recorded (`ir.RecordStage`), spent by the check's
	// judgment. See assert.go.
	stages []rt.AssertionPipelineStage
	// deferred is this activation's registered, not-yet-run deferred calls,
	// in registration order. See defer.go.
	deferred []pendingDefer
	// releases end the deadlines this activation's Context rebinds entered,
	// run at its exit on every path. See context.go.
	releases []func()
	// testBody marks a test case's own activation. See activate.
	testBody bool
	// owned are the parameters the caller handed this activation as its
	// own: bit i for parameter i. Only opCallO and opTailO set any; every
	// other entry leaves none (inplace.go). While a view runs (inline.go)
	// they are the view's, as opInline set them, and viewOwned holds the
	// mask of each code around it, by the view's level.
	owned uint64
	// hargs is the scratch slice opHost passes a host its operands in,
	// grown to the most any crossing from this record has taken and
	// cleared after each call. It outlives the activation.
	hargs []any
	// level is this record's index in its stack's frames.
	level int
	// depth is how many activations this goroutine has in progress,
	// counting this one. See depth.go.
	depth int
	// next is the tail call a handler handed back instead of making, which
	// the loop enters in this frame. See tail.go.
	next *tailTransfer
	// guarded says the activation's exit hooks are installed. See
	// execGuarded.
	guarded bool
	// bad is a value a handler wrote that its destination's bank cannot
	// hold. The loop reports it after the handler returns.
	bad error
	// The rest is written on a debug machine only (debug.go). parent is the
	// activation that started this one, on this stack or another; pc is the
	// statement or call this activation is at; ldepth is its depth in the
	// logical call stack; tail says a tail call replaced the activation's
	// first function; via names the Go-driven operation (`Iter.map`, a host
	// call) that started it from Go.
	parent *frame
	pc     int
	ldepth int
	tail   bool
	via    string
	// taps are what each lazy pipeline stage of the activation has passed
	// on, by the stage's temporary (debugpipe.go).
	taps map[ir.Temp]*stageTap
	// entered says the activation has reached no statement since it
	// started or a tail call replaced its function: its next statement is
	// its function's first, where a function breakpoint stops.
	entered bool
	// stdEntry is the site of the program's own call whose tail call into
	// the standard library replaced this activation's function, or nil: a
	// trap leaving the activation from the stdlib is reported at its line
	// (stdlibfault.go), since the caller's line is gone with it, and a
	// stopped case's stack shows it (caselimit.go). stdCaller is the
	// program function that call was in, read only beside a stdEntry, which
	// a profile shows under the stdlib function (profile.go).
	stdEntry  *site
	stdCaller *ir.Func
	viewOwned [maxInlineDepth]uint64
}

// read is temporary t's value, boxed out of its bank.
func (fr *frame) read(t ir.Temp) (any, error) {
	c := fr.c
	if t == ir.NoTemp || int(t) >= len(c.locs) {
		return nil, fmt.Errorf("vm: %s: %s is outside the frame's %d registers",
			fr.fn.Name(), t, len(c.locs)-1)
	}
	if c.packed != nil && c.packed[t].kind != packNone {
		return fr.readPacked(t)
	}
	l := c.locs[t]
	switch l.bank() {
	case bankW:
		i := fr.wb + l.reg()
		return boxWord(fr.stk.w[i], fr.stk.b[i], c.types[t]), nil
	case bankS:
		return boxStr(fr.stk.s[fr.sb+l.reg()], c.types[t]), nil
	case bankNone:
		return boxNone(c.types[t]), nil
	}
	v := fr.stk.r[fr.rb+l.reg()]
	if v == nil {
		// `ir.Lint`'s RuleTempDefinedBeforeUse is what makes this
		// unreachable for a graph the producer retained. Reported rather
		// than trusted, because a hand-built module can reach it and a
		// silent nil would surface as a crash three frames away.
		return nil, fmt.Errorf("vm: %s: %s is read before anything wrote it; "+
			"ir.Lint's temp-defined-before-use rule should have caught this",
			fr.fn.Name(), t)
	}
	return v, nil
}

// write stores v into temporary t's bank. A value the bank cannot hold is
// recorded on the frame and reported by the loop.
func (fr *frame) write(t ir.Temp, v any) {
	c := fr.c
	if t == ir.NoTemp || int(t) >= len(c.locs) {
		return
	}
	if c.packed != nil {
		switch c.packed[t].kind {
		case packTuple:
			fr.unpack(t, v)
			return
		case packOption:
			fr.takeApart(t, int(c.packed[t].tag), v)
			return
		}
	}
	l := c.locs[t]
	switch l.bank() {
	case bankW:
		w, big, ok := unboxWord(v)
		if !ok {
			fr.bad = fmt.Errorf("vm: %s: %s holds %s and received %T", fr.fn.Name(), t, c.types[t], v)
			return
		}
		fr.stk.setWord(fr.wb+l.reg(), w, big)
	case bankS:
		s, ok := unboxStr(v)
		if !ok {
			fr.bad = fmt.Errorf("vm: %s: %s holds %s and received %T", fr.fn.Name(), t, c.types[t], v)
			return
		}
		fr.stk.s[fr.sb+l.reg()] = s
	case bankR:
		fr.stk.r[fr.rb+l.reg()] = v
	}
}

// writeBoxed writes v, a value held boxed (an operand arriving from Go, a
// list's element, a payload a fused Option keeps boxed), into temporary t: a
// reference, or an Int that fits a word, straight into its register,
// anything else through write.
func (fr *frame) writeBoxed(t ir.Temp, v any) {
	c := fr.c
	if c.packed == nil || c.packed[t].kind == packNone {
		switch l := c.locs[t]; l.bank() {
		case bankR:
			fr.stk.r[fr.rb+l.reg()] = v
			return
		case bankW:
			if n, isInt := v.(int64); isInt && uint64(n) != rt.BigWord {
				fr.stk.w[fr.wb+l.reg()] = uint64(n)
				return
			}
		}
	}
	fr.write(t, v)
}

// setWord writes word w and its shadow big into word register i (an index
// into the whole bank). big is nil or a *rt.BigInt, and is kept only beside a
// word of rt.BigWord, the one word a reader looks beside.
func (s *regStack) setWord(i int, w uint64, big any) {
	s.w[i] = w
	if w == rt.BigWord {
		s.b[i] = big
		if big != nil {
			s.bigs = true
		}
	}
}

// intAt is the Int in word register i of a window whose words are w and whose
// shadows are sh.
func intAt(w []uint64, sh []any, i uint32) any {
	x := w[i]
	if x == rt.BigWord {
		if b := sh[i]; b != nil {
			return b
		}
	}
	return int64(x)
}

// setInt writes the Int v into word register i of the window w and sh, on
// stk.
func (s *regStack) setInt(w []uint64, sh []any, i uint32, v any) {
	if n, ok := v.(int64); ok {
		w[i] = uint64(n)
		if uint64(n) == rt.BigWord {
			sh[i] = nil
		}
		return
	}
	w[i] = rt.BigWord
	sh[i] = v
	s.bigs = true
}

// bigValue is b as the shadow a word register keeps: nil for none, so a
// reader compares it with nil.
func bigValue(b *rt.BigInt) any {
	if b == nil {
		return nil
	}
	return b
}

// writeField stores field f of rec into temporary t: a scalar slot straight
// into a register of its bank, anything else boxed through write.
func (fr *frame) writeField(t ir.Temp, rec *rt.Record, f *rt.FieldDesc) {
	var big *rt.BigInt
	var w uint64
	var s string
	var r any
	switch f.Type.Bank() {
	case rt.BankWord:
		w = rec.W[f.Slot]
		if w == rt.BigWord && f.Type == rt.SlotInt {
			big = rec.BigSlot(f.Slot)
		}
	case rt.BankStr:
		s = rec.S[f.Slot]
	default:
		r = rec.R[f.Slot]
	}
	fr.writeSlot(t, f.Type, w, big, s, r)
}

// writeSlot stores a value held as slot type st (its word and the big Int
// beside it, its string, or its reference, by st's bank) into temporary t:
// straight into a register of the same bank, anything else boxed through
// write. A record's field (writeField) and a crossing's answer in slots
// (hostSlots) arrive here.
func (fr *frame) writeSlot(t ir.Temp, st rt.SlotType, w uint64, big *rt.BigInt, s string, r any) {
	if (fr.c.packed == nil || fr.c.packed[t].kind == packNone) && fr.setLoc(fr.c.locs[t], st, w, big, s, r) {
		return
	}
	fr.write(t, slotValue(st, w, big, s, r))
}

// slotValue is a value held as slot type st, boxed as the rt value of its
// kind (rt.Record.SlotValue's rule).
func slotValue(st rt.SlotType, w uint64, big *rt.BigInt, s string, r any) any {
	switch st {
	case rt.SlotInt:
		if w == rt.BigWord && big != nil {
			return big
		}
		return int64(w)
	case rt.SlotFloat:
		return math.Float64frombits(w)
	case rt.SlotBool:
		return w != 0
	case rt.SlotByte:
		return rt.Byte(w)
	case rt.SlotString:
		return s
	case rt.SlotBytes:
		return rt.Bytes(s)
	}
	return r
}

// fill writes temporary t into field f of a record under construction: a
// scalar register straight into its slot, anything else boxed.
func (fr *frame) fill(rec *rt.Record, f *rt.FieldDesc, t ir.Temp) error {
	w, big, s, r, err := fr.slotOf(t, f.Type)
	if err != nil {
		return fmt.Errorf("vm: %s: field %q %w", fr.fn.Name(), f.Name, err)
	}
	switch f.Type.Bank() {
	case rt.BankWord:
		rec.W[f.Slot] = w
		if big != nil {
			rec.SetBigSlot(f.Slot, big)
		}
	case rt.BankStr:
		rec.S[f.Slot] = s
	default:
		rec.R[f.Slot] = r
	}
	return nil
}

// slotOf is temporary t held as slot type st: its word and the big Int
// beside it, its string, or its reference, by st's bank. A register of that
// bank is read as it is; any other is boxed out and taken apart. A record's
// field under construction (fill) and a crossing's operands in slots
// (hostSlots) are read here.
func (fr *frame) slotOf(t ir.Temp, st rt.SlotType) (w uint64, big *rt.BigInt, s string, r any, err error) {
	l := fr.c.locs[t]
	if fr.c.packed == nil || fr.c.packed[t].kind == packNone {
		switch {
		case l.bank() == bankW && st.Bank() == rt.BankWord:
			i := fr.wb + l.reg()
			w = fr.stk.w[i]
			if w == rt.BigWord && st == rt.SlotInt {
				big, _ = fr.stk.b[i].(*rt.BigInt)
			}
			return w, big, "", nil, nil
		case l.bank() == bankS && st.Bank() == rt.BankStr:
			return 0, nil, fr.stk.s[fr.sb+l.reg()], nil, nil
		}
	}
	v, err := fr.read(t)
	if err != nil {
		return 0, nil, "", nil, err
	}
	switch st.Bank() {
	case rt.BankWord:
		w, b, ok := unboxWord(v)
		if !ok {
			return 0, nil, "", nil, slotMismatch(fmt.Sprintf("holds a scalar and %s is %T", t, v))
		}
		big, _ = b.(*rt.BigInt)
		return w, big, "", nil, nil
	case rt.BankStr:
		s, ok := unboxStr(v)
		if !ok {
			return 0, nil, "", nil, slotMismatch(fmt.Sprintf("holds a string and %s is %T", t, v))
		}
		return 0, nil, s, nil, nil
	}
	return 0, nil, "", v, nil
}

// hostArgs is fr's scratch slice of n operands for one opHost crossing. Its
// capacity is n, so a host that appends to it copies.
func (fr *frame) hostArgs(n int) []any {
	if cap(fr.hargs) < n {
		fr.hargs = make([]any, n)
	}
	return fr.hargs[:n:n]
}

// fillOver is fill into a field of a cloned record: an Int written over a
// big Int drops the big value the clone copied beside the word first.
func (fr *frame) fillOver(rec *rt.Record, f *rt.FieldDesc, t ir.Temp) error {
	if f.Type == rt.SlotInt {
		rec.SetBigSlot(f.Slot, nil)
	}
	return fr.fill(rec, f, t)
}

// projHit is an opProjF instruction's cached field: the descriptor it last
// read and the field it found there.
type projHit struct {
	desc  *rt.TypeDesc
	field *rt.FieldDesc
}

// setRet records v as the last return, boxed.
func (s *regStack) setRet(v any) {
	s.rr, s.rcls, s.rty = v, bankR, nil
}

// retParts is the last return's class when it is in parts: a tuple its
// function kept split, its components in the stack's rp scratch. It is no
// bank a register lives in.
const retParts bank = 4

// setRetParts records the split tuple p of fr's window as the last return,
// its components copied into the stack's scratch, so a caller that keeps
// the tuple split itself takes them with no record between (deliver), and
// any other reader gets the record built (ret). A tuple the function
// returns as the payload of its Some or Ok (p.wrap) is that Some or Ok,
// which a caller that keeps the Option fused takes the same way.
func (s *regStack) setRetParts(fr *frame, p *packedTemp) {
	n := len(p.parts)
	if cap(s.rpw) < n {
		s.rpw, s.rpb, s.rps, s.rpr = make([]uint64, n), make([]any, n), make([]string, n), make([]any, n)
	}
	s.rpw, s.rpb, s.rps, s.rpr = s.rpw[:n], s.rpb[:n], s.rps[:n], s.rpr[:n]
	for i, l := range p.parts {
		switch l.bank() {
		case bankW:
			x := s.w[fr.wb+l.reg()]
			s.rpw[i], s.rpb[i] = x, nil
			if x == rt.BigWord {
				s.rpb[i] = s.b[fr.wb+l.reg()]
			}
		case bankS:
			s.rps[i] = s.s[fr.sb+l.reg()]
		case bankR:
			s.rpr[i] = s.r[fr.rb+l.reg()]
		}
	}
	s.rcls, s.rpack, s.rty = retParts, p, nil
}

// ret is the last return, boxed.
func (s *regStack) ret() any {
	switch s.rcls {
	case retParts:
		// A split tuple read boxed: its record, built here rather than in
		// the function that returned it.
		p := s.rpack
		vals := make([]any, len(p.parts))
		for i, l := range p.parts {
			switch l.bank() {
			case bankW:
				vals[i] = boxWord(s.rpw[i], s.rpb[i], p.types[i])
			case bankS:
				vals[i] = boxStr(s.rps[i], p.types[i])
			case bankR:
				vals[i] = s.rpr[i]
			default:
				vals[i] = boxNone(p.types[i])
			}
		}
		if p.wrap != nil {
			// The Some's or Ok's tag is 0 in both.
			return p.wrap.MakeVariant(0, p.desc.Make(vals...))
		}
		return p.desc.Make(vals...)
	case bankW:
		var big any
		if s.rw == rt.BigWord {
			big = s.rr
		}
		return boxWord(s.rw, big, s.rty)
	case bankS:
		return boxStr(s.rs, s.rty)
	case bankR:
		return s.rr
	}
	return boxNone(s.rty)
}

// deliver moves the last return into temporary t.
func (fr *frame) deliver(t ir.Temp) {
	c, s := fr.c, fr.stk
	if t == ir.NoTemp || int(t) >= len(c.locs) {
		return
	}
	if c.packed != nil && c.packed[t].kind != packNone {
		fr.deliverParts(t)
		return
	}
	l := c.locs[t]
	if l.bank() == s.rcls {
		switch l.bank() {
		case bankW:
			s.setWord(fr.wb+l.reg(), s.rw, s.rr)
		case bankS:
			s.s[fr.sb+l.reg()] = s.rs
		case bankR:
			s.r[fr.rb+l.reg()] = s.rr
		}
		return
	}
	if l.bank() == bankNone {
		return
	}
	fr.write(t, s.ret())
}

// activate runs one activation of f over boxed operands: args, then the
// captures a function value appends after them. testBody marks a
// test case's own body, whose `try` propagation leaves the activation as a
// *tryReturn instead of becoming its result. caller is the depth of the
// activation that called it. stk is the caller's register stack when the
// call is made from a bytecode activation on this goroutine, nil for a call
// that arrives from Go, or an empty stack a Go driver holds across the
// calls it makes in a row (iterCaller.holding). An activation that is the
// first on its stack arrived from Go.
func (m *Machine) activate(f *ir.Func, args, caps []any, runtime *rt.Frame, testBody bool, caller int, stk *regStack) (any, error) {
	return m.activateSlot(m.slotFor(f), args, caps, runtime, testBody, caller, stk)
}

// activateSlot is activate for a function whose table entry the caller holds.
func (m *Machine) activateSlot(slot *fnSlot, args, caps []any, runtime *rt.Frame, testBody bool, caller int, stk *regStack) (any, error) {
	return m.activateOwned(slot, args, caps, runtime, testBody, caller, stk, 0)
}

// activateOwned is activateSlot handing the activation the parameters in
// owned as its own (frame.owned): a fold's accumulator (inplace.go).
func (m *Machine) activateOwned(slot *fnSlot, args, caps []any, runtime *rt.Frame, testBody bool, caller int, stk *regStack, owned uint64) (any, error) {
	f := slot.f
	params := f.Params()
	if len(args)+len(caps) != len(params) {
		return nil, fmt.Errorf("vm: %s takes %d operand(s) and got %d",
			f.Name(), len(params), len(args)+len(caps))
	}
	if caller >= rt.MaxCallDepth {
		return nil, callDepthExceeded{}
	}
	if m.fuel != nil {
		if err := m.fuel.burn(nil, -1); err != nil {
			return nil, err
		}
	}
	if runtime.Stopping() {
		if err := safePoint(runtime); err != nil {
			return nil, err
		}
	}
	pooled := stk == nil
	if pooled {
		stk = getStack()
	}
	fromGo := stk.nf == 0
	c := m.codeOf(slot)
	if c.boot {
		runtime = rt.EnterBoot(runtime)
	}
	fr := stk.newFrame()
	fr.c, fr.fn, fr.runtime, fr.testBody, fr.depth, fr.owned = c, f, runtime, testBody, caller+1, owned
	fr.wb, fr.sb, fr.rb = stk.push(c)
	for i, a := range args {
		fr.writeBoxed(params[i].Temp, a)
	}
	for i, a := range caps {
		fr.writeBoxed(params[len(args)+i].Temp, a)
	}
	if m.countEntries && fr.bad == nil {
		fr.bad = checkParamKinds(f, args)
	}
	var err error
	switch {
	case fr.bad != nil:
		err = fr.bad
		stk.pop(fr)
	case m.dbg != nil:
		err = m.debugActivation(fr, fromGo)
	case m.prof != nil:
		err = m.profActivation(fr, fromGo)
	default:
		err = m.exec(fr)
	}
	var v any
	if err == nil {
		v = stk.ret()
	}
	if pooled {
		putStack(stk)
	}
	return v, err
}

// exec runs an activation whose window is open and whose parameters are
// written, leaving its result as the stack's last return, and closes the
// window.
func (m *Machine) exec(fr *frame) error {
	if m.hooked {
		if m.dbg != nil {
			return m.execDebug(fr, "")
		}
		return m.execProfiled(fr)
	}
	err := m.runBody(fr)
	fr.stk.pop(fr)
	return err
}

// execProfiled is exec on a profiling machine: the ticks due as the
// activation returns are its own (profile.go).
func (m *Machine) execProfiled(fr *frame) error {
	err := m.runBody(fr)
	m.profReturn(fr)
	fr.stk.pop(fr)
	return err
}

// runBody runs fr's code to the activation's end: the loop, with the exit
// hooks installed from the start when the code needs them, or from a tail
// transfer that entered a function that needs them (errNeedsGuard), and
// the code around each view the loop left while it ran carried on
// (leaveViews).
func (m *Machine) runBody(fr *frame) error {
	if fr.c.guard {
		return m.execGuarded(fr)
	}
	err := m.loop(fr, 0)
	if err == errNeedsGuard {
		return m.execGuarded(fr)
	}
	if fr.c.parent != nil {
		err = m.leaveViews(fr, err)
	}
	return err
}

// errNeedsGuard is the loop asking to be re-entered with the exit hooks
// installed: a tail transfer entered a function that needs them, whose
// code the frame then runs from its start.
var errNeedsGuard = errors.New("vm: re-enter with exit hooks")

// execGuarded runs an activation with its exit hooks: the Context deadlines
// its rebinds entered end, and a panic unwinding through it (a canceled
// task) runs its deferred calls first.
func (m *Machine) execGuarded(fr *frame) error {
	defer func() {
		for i := len(fr.releases) - 1; i >= 0; i-- {
			fr.releases[i]()
		}
	}()
	defer func() {
		if len(fr.deferred) == 0 {
			return
		}
		if p := recover(); p != nil {
			// Raises p again once every deferred call has run.
			m.unwindDefers(fr, nil, nil, p)
		}
	}()
	fr.guarded = true
	err := m.loop(fr, 0)
	if fr.c.parent != nil {
		// A tail transfer entered code with views, and the loop left one.
		err = m.leaveViews(fr, err)
	}
	return err
}

// boxLoc is the value in register l, boxed as type ty.
func (fr *frame) boxLoc(l loc, ty *ir.ValType) any {
	switch l.bank() {
	case bankW:
		i := fr.wb + l.reg()
		return boxWord(fr.stk.w[i], fr.stk.b[i], ty)
	case bankS:
		return boxStr(fr.stk.s[fr.sb+l.reg()], ty)
	case bankR:
		return fr.stk.r[fr.rb+l.reg()]
	}
	return boxNone(ty)
}

// finish runs the pending deferred calls of an activation that is leaving,
// keeping its result unless a cleanup fails.
func (m *Machine) finish(fr *frame, err error) error {
	if len(fr.deferred) == 0 {
		return err
	}
	if err != nil && errors.Is(err, errAbandon) {
		// An abandoned pass runs nothing more (debugtravel.go).
		return err
	}
	if fr.stk.rcls == retParts {
		// The deferred calls return values of their own on this stack,
		// over the scratch the parts sit in: the result is boxed after
		// all.
		fr.stk.setRet(fr.stk.ret())
	}
	if err == nil {
		dropErrorDefers(fr, fr.stk.ret)
		if len(fr.deferred) == 0 {
			return nil
		}
	}
	if err == nil && m.isBootFunc(fr.fn) {
		m.deferToBootCleanup(fr)
		return nil
	}
	s := fr.stk
	rw, rs, rr, rcls, rty := s.rw, s.rs, s.rr, s.rcls, s.rty
	_, err = m.unwindDefers(fr, nil, err, nil)
	s.rw, s.rs, s.rr, s.rcls, s.rty = rw, rs, rr, rcls, rty
	return err
}

// transfer replaces the activation's function with next's callee, in this
// frame, after the caller's deferred calls run. See tail.go.
func (m *Machine) transfer(fr *frame, next *tailTransfer) error {
	if m.fuel != nil {
		if err := m.fuel.burn(fr, -1); err != nil {
			return err
		}
	}
	if fr.runtime.Stopping() {
		if err := safePoint(fr.runtime); err != nil {
			return err
		}
	}
	if len(fr.deferred) != 0 && m.isBootFunc(fr.fn) {
		// A boot ending in a tail call: its cleanup still belongs to the app.
		m.deferToBootCleanup(fr)
	}
	if len(fr.deferred) != 0 {
		if _, err := m.unwindDefers(fr, nil, nil, nil); err != nil {
			return err
		}
	}
	if len(next.args) != len(next.fn.Params()) {
		return fmt.Errorf("vm: %s takes %d operand(s) and got %d",
			next.fn.Name(), len(next.fn.Params()), len(next.args))
	}
	fr.enterCode(m.codeOf(m.slotFor(next.fn)))
	if next.kept != nil {
		runtime, release := rt.EnterKeptFields(fr.runtime, next.kept)
		fr.runtime = runtime
		if release != nil {
			fr.releases = append(fr.releases, release)
		}
	}
	if fr.c.boot {
		// A tail call into boot runs it on a boot frame, as a call does.
		fr.runtime = rt.EnterBoot(fr.runtime)
	}
	if m.dbg != nil {
		fr.tail, fr.taps, fr.entered = true, nil, true
	}
	for i, p := range next.fn.Params() {
		fr.write(p.Temp, next.args[i])
	}
	return fr.bad
}

// enterCode resizes the frame's window for c at the same bases and makes c
// the frame's function. The caller writes the parameters.
func (fr *frame) enterCode(c *code) {
	s := fr.stk
	clear(s.s[fr.sb:s.st])
	clear(s.r[fr.rb:s.rt])
	s.reserve(fr.wb+c.nW, fr.sb+c.nS, fr.rb+c.nR)
	s.wt, s.st, s.rt = fr.wb+c.nW, fr.sb+c.nS, fr.rb+c.nR
	fr.c, fr.fn = c, c.fn
	fr.trace, fr.stages = nil, nil
	fr.owned = 0
}

// fault decides where an error out of the instruction at pc goes: to its
// block's fault handler (answering the handler's pc), out of the function as
// the activation's result (a `try` propagation, answering -1 and nil), or out
// of the function as an error.
func (m *Machine) fault(fr *frame, pc int, err error) (int, error) {
	if _, internal := AsCompilePanic(err); internal {
		// A compiler bug, not a fault: no handler takes it and it is not
		// marked as one on the way out.
		return -1, err
	}
	if f := m.fuel; f != nil && f.watch && f.stopped.Load() {
		// A test case's time limit stopped it: the activation leaves, and
		// no fault edge takes the stop. See caselimit.go.
		return -1, stopped(fr, pc, err)
	}
	if m.dbg != nil {
		if errors.Is(err, errAbandon) {
			return -1, err
		}
		if to, out, restart := restarting(fr, err); restart {
			return to, out
		}
		if restart := m.dbg.fault(m, fr, pc, err); restart != nil {
			if errors.Is(restart, errAbandon) {
				return -1, restart
			}
			to, out, _ := restarting(fr, restart)
			return to, out
		}
	}
	st := fr.c.siteAt(pc)
	if st != nil {
		// A callee past the depth limit refused to start. This instruction
		// is the call that asked for it, or the host call or iteration
		// whose callback did, so its line is the fault's.
		err = positionCallDepth(err, st.pos)
		// A trap from the stdlib is reported at the program's call into
		// it. See stdlibfault.go.
		err = place(err, st.pos, isTodoAt(fr.c, pc))
	}
	if propagated, ok := err.(*tryReturn); ok {
		if fr.testBody && fr.c.parent == nil {
			return -1, propagated
		}
		fr.stk.setRet(propagated.value)
		return -1, nil
	}
	if st == nil || !st.faults {
		return -1, fr.leaving(err)
	}
	// GAP 2. Where the fault goes is the block's, and no edge means it
	// leaves the function. See internal/ir/fault.go.
	if st.handler >= 0 {
		return st.handler, nil
	}
	// NO EDGE, SO THE FAULT LEAVES THE FUNCTION — and it is MARKED on the
	// way out. A caller that has to tell a Nomi fault from a machine limit
	// cannot do it from the message, and the graph already answers it: an
	// error out of an instruction that CAN fault, with no edge to take, is a
	// fault. `Fault.Error()` delegates, so every existing reading of the
	// text is unmoved. See assert.go.
	//
	// AN ERROR THAT IS ALREADY CLASSIFIED PASSES THROUGH. An `ir.Call` can
	// fault, so a fault that left a CALLEE reaches this arm again at the
	// call site; wrapping twice would say nothing new, and wrapping an
	// assertion's unwind as a fault would say something false.
	return -1, fr.leaving(classifyFault(err))
}

// line is the source line of the instruction at pc.
func (c *code) line(pc int) int {
	if st := c.siteAt(pc); st != nil {
		return st.pos.Line()
	}
	return 0
}

// loop runs the activation's bytecode from pc to an exit.
//
// There is no bound on transfers. An inlined `Iter.loop` is the one cycle the
// producer builds, and a loop that never breaks runs forever, as the language
// says it does.
func (m *Machine) loop(fr *frame, pc int) (err error) {
	c := fr.c
	// A call's callee, its operands' locations, a function value's
	// captures, the operands handed over as the callee's own, the
	// destination and the call's width, which opCall and opCallV set
	// before they enter the callee at `enter`.
	var (
		callee *code
		args   []uint32
		caps   []any
		owned  uint64
		dst    ir.Temp
		width  int
	)
	code := c.code
	stk := fr.stk
	w := stk.w[fr.wb : fr.wb+c.nW]
	s := stk.s[fr.sb : fr.sb+c.nS]
	r := stk.r[fr.rb : fr.rb+c.nR]
	var at int
	for {
		at = pc
		ins := code[pc]
		d := ins >> 8
		switch opcode(ins & 0xff) {
		case opNop:
			pc++
		case opLoadW:
			w[d] = c.kw[code[pc+1]]
			pc += 2
		case opLoadI:
			// An Int constant whose word is rt.BigWord: a big literal, or
			// math.MinInt64 with a nil shadow.
			stk.setWord(fr.wb+int(d), rt.BigWord, c.kr[code[pc+1]])
			pc += 2
		case opLoadS:
			s[d] = c.ks[code[pc+1]]
			pc += 2
		case opLoadR:
			r[d] = c.kr[code[pc+1]]
			pc += 2
		case opOnce:
			if v := c.onces[code[pc+1]].forced.Load(); v != nil {
				fr.write(ir.Temp(d), *v)
			} else {
				err = m.irInstr(fr, c.irs[code[pc+2]])
				w, s, r = stk.w[fr.wb:fr.wb+c.nW], stk.s[fr.sb:fr.sb+c.nS], stk.r[fr.rb:fr.rb+c.nR]
			}
			if err == nil && fr.bad != nil {
				err = fr.bad
			}
			if err != nil {
				goto failed
			}
			pc += 3
		case opMovW:
			x := w[code[pc+1]]
			w[d] = x
			if x == rt.BigWord {
				stk.b[fr.wb+int(d)] = stk.b[fr.wb+int(code[pc+1])]
			}
			pc += 2
		case opMovS:
			s[d] = s[code[pc+1]]
			pc += 2
		case opMovR:
			r[d] = r[code[pc+1]]
			pc += 2
		case opXMov:
			var v any
			if v, err = fr.read(ir.Temp(code[pc+1])); err == nil {
				fr.write(ir.Temp(d), v)
				err = fr.bad
			}
			if err != nil {
				goto failed
			}
			pc += 2

		// Int arithmetic. The fast path is two int64 operands neither of
		// which is math.MinInt64 (the word a big Int occupies) and a result
		// that fits int64 and is not math.MinInt64 either. Anything else
		// takes slowInt, which answers the exact result and writes its
		// shadow.
		case opAddI:
			a, b := int64(w[code[pc+1]]), int64(w[code[pc+2]])
			x := a + b
			if (a^x)&(b^x) < 0 || a == math.MinInt64 || b == math.MinInt64 || x == math.MinInt64 {
				fr.slowInt(opAddI, d, code[pc+1], code[pc+2])
			} else {
				w[d] = uint64(x)
			}
			pc += 3
		case opSubI:
			a, b := int64(w[code[pc+1]]), int64(w[code[pc+2]])
			x := a - b
			if (a^b)&(a^x) < 0 || a == math.MinInt64 || b == math.MinInt64 || x == math.MinInt64 {
				fr.slowInt(opSubI, d, code[pc+1], code[pc+2])
			} else {
				w[d] = uint64(x)
			}
			pc += 3
		case opMulI:
			a, b := int64(w[code[pc+1]]), int64(w[code[pc+2]])
			if hi, lo := bits.Mul64(uint64(a), uint64(b)); a == math.MinInt64 || b == math.MinInt64 ||
				hi != mulHigh(a, b, lo) || lo == rt.BigWord {
				fr.slowInt(opMulI, d, code[pc+1], code[pc+2])
			} else {
				w[d] = lo
			}
			pc += 3
		case opDivI:
			a, b := int64(w[code[pc+1]]), int64(w[code[pc+2]])
			switch {
			case b == 0:
				err = rt.DivByZeroError(c.line(at))
				goto failed
			case a == math.MinInt64 || b == math.MinInt64:
				fr.slowInt(opDivI, d, code[pc+1], code[pc+2])
			default:
				w[d] = uint64(a / b)
			}
			pc += 3
		case opRemI:
			a, b := int64(w[code[pc+1]]), int64(w[code[pc+2]])
			switch {
			case b == 0:
				err = rt.DivByZeroError(c.line(at))
				goto failed
			case a == math.MinInt64 || b == math.MinInt64:
				fr.slowInt(opRemI, d, code[pc+1], code[pc+2])
			default:
				w[d] = uint64(a % b)
			}
			pc += 3
		case opNegI:
			if a := int64(w[code[pc+1]]); a == math.MinInt64 {
				fr.slowInt(opNegI, d, code[pc+1], 0)
			} else {
				w[d] = uint64(-a)
			}
			pc += 2
		// Wrapping Int arithmetic: the low 64 bits, as an int64. An operand
		// whose word is rt.BigWord may be big, and reduces to its low 64
		// bits first.
		case opAddIW:
			x, y := w[code[pc+1]], w[code[pc+2]]
			if x == rt.BigWord || y == rt.BigWord {
				x, y = wrapWord(w, fr.shadows(), code[pc+1]), wrapWord(w, fr.shadows(), code[pc+2])
			}
			fr.setWrapped(d, x+y)
			pc += 3
		case opSubIW:
			x, y := w[code[pc+1]], w[code[pc+2]]
			if x == rt.BigWord || y == rt.BigWord {
				x, y = wrapWord(w, fr.shadows(), code[pc+1]), wrapWord(w, fr.shadows(), code[pc+2])
			}
			fr.setWrapped(d, x-y)
			pc += 3
		case opMulIW:
			x, y := w[code[pc+1]], w[code[pc+2]]
			if x == rt.BigWord || y == rt.BigWord {
				x, y = wrapWord(w, fr.shadows(), code[pc+1]), wrapWord(w, fr.shadows(), code[pc+2])
			}
			fr.setWrapped(d, x*y)
			pc += 3
		case opNegIW:
			fr.setWrapped(d, -wrapWord(w, fr.shadows(), code[pc+1]))
			pc += 2

		// Bitwise Int operations. Two int64 operands give an int64, which
		// takes the slow path only when it is math.MinInt64 (BigWord).
		case opAndI:
			a, b := int64(w[code[pc+1]]), int64(w[code[pc+2]])
			if x := a & b; a == math.MinInt64 || b == math.MinInt64 || x == math.MinInt64 {
				fr.slowInt(opAndI, d, code[pc+1], code[pc+2])
			} else {
				w[d] = uint64(x)
			}
			pc += 3
		case opOrI:
			a, b := int64(w[code[pc+1]]), int64(w[code[pc+2]])
			if x := a | b; a == math.MinInt64 || b == math.MinInt64 || x == math.MinInt64 {
				fr.slowInt(opOrI, d, code[pc+1], code[pc+2])
			} else {
				w[d] = uint64(x)
			}
			pc += 3
		case opXorI:
			a, b := int64(w[code[pc+1]]), int64(w[code[pc+2]])
			if x := a ^ b; a == math.MinInt64 || b == math.MinInt64 || x == math.MinInt64 {
				fr.slowInt(opXorI, d, code[pc+1], code[pc+2])
			} else {
				w[d] = uint64(x)
			}
			pc += 3
		case opNotI:
			if a := int64(w[code[pc+1]]); a == math.MinInt64 || a == math.MaxInt64 {
				fr.slowInt(opNotI, d, code[pc+1], 0)
			} else {
				w[d] = uint64(^a)
			}
			pc += 2
		case opShlI:
			a, b := int64(w[code[pc+1]]), int64(w[code[pc+2]])
			if b >= 0 && b < 63 && a != math.MinInt64 {
				if x := a << b; x>>b == a && x != math.MinInt64 {
					w[d] = uint64(x)
					pc += 3
					break
				}
			}
			if err = fr.slowShift(opShlI, d, code[pc+1], code[pc+2], c.line(at)); err != nil {
				goto failed
			}
			pc += 3
		case opShrI:
			a, b := int64(w[code[pc+1]]), int64(w[code[pc+2]])
			if b >= 0 && b != math.MinInt64 && a != math.MinInt64 {
				w[d] = uint64(a >> min(b, 63))
				pc += 3
				break
			}
			if err = fr.slowShift(opShrI, d, code[pc+1], code[pc+2], c.line(at)); err != nil {
				goto failed
			}
			pc += 3

		case opAddF:
			w[d] = math.Float64bits(math.Float64frombits(w[code[pc+1]]) + math.Float64frombits(w[code[pc+2]]))
			pc += 3
		case opSubF:
			w[d] = math.Float64bits(math.Float64frombits(w[code[pc+1]]) - math.Float64frombits(w[code[pc+2]]))
			pc += 3
		case opMulF:
			w[d] = math.Float64bits(math.Float64frombits(w[code[pc+1]]) * math.Float64frombits(w[code[pc+2]]))
			pc += 3
		case opDivF:
			// `rt.DivFloat` is Go's own `/`: IEEE has an answer for every
			// input including a zero divisor.
			w[d] = math.Float64bits(math.Float64frombits(w[code[pc+1]]) / math.Float64frombits(w[code[pc+2]]))
			pc += 3
		case opNegF:
			w[d] = math.Float64bits(rt.NegFloat(math.Float64frombits(w[code[pc+1]])))
			pc += 2
		case opRemF:
			// IEEE 754's fmod: NaN for a zero divisor, never a fault.
			w[d] = math.Float64bits(rt.ModFloat(math.Float64frombits(w[code[pc+1]]), math.Float64frombits(w[code[pc+2]])))
			pc += 3

		case opCmpI:
			a, b := int64(w[code[pc+1]]), int64(w[code[pc+2]])
			if a == math.MinInt64 || b == math.MinInt64 {
				// A big operand, or math.MinInt64: compare exactly. The
				// sign of the comparison stands in for the operands.
				a, b = fr.slowCompare(code[pc+1], code[pc+2]), 0
			}
			var held bool
			switch code[pc+3] {
			case condEq:
				held = a == b
			case condNe:
				held = a != b
			case condLt:
				held = a < b
			case condLe:
				held = a <= b
			case condGt:
				held = a > b
			default:
				held = a >= b
			}
			w[d] = b2w(held)
			pc += 4
		case opCmpF:
			a, b := math.Float64frombits(w[code[pc+1]]), math.Float64frombits(w[code[pc+2]])
			var held bool
			// Float equality is reflexive for NaN; ordering stays unordered.
			switch code[pc+3] {
			case condEq:
				held = rt.EqFloat(a, b)
			case condNe:
				held = !rt.EqFloat(a, b)
			case condLt:
				held = a < b
			case condLe:
				held = a <= b
			case condGt:
				held = a > b
			default:
				held = a >= b
			}
			w[d] = b2w(held)
			pc += 4
		case opEqS:
			w[d] = b2w((s[code[pc+1]] == s[code[pc+2]]) == (code[pc+3] == condEq))
			pc += 4
		case opEqW:
			x, y := w[code[pc+1]], w[code[pc+2]]
			eq := x == y
			if eq && x == rt.BigWord {
				// Two Int words of rt.BigWord: equal when their shadows
				// hold one value (nil for math.MinInt64).
				eq = fr.slowCompare(code[pc+1], code[pc+2]) == 0
			}
			w[d] = b2w(eq == (code[pc+3] == condEq))
			pc += 4
		case opNot:
			w[d] = w[code[pc+1]] ^ 1
			pc += 2
		case opConcat:
			n := int(code[pc+1])
			size := 0
			for i := range n {
				size += len(s[code[pc+2+i]])
			}
			var b strings.Builder
			b.Grow(size)
			for i := range n {
				b.WriteString(s[code[pc+2+i]])
			}
			s[d] = b.String()
			pc += 2 + n

		case opMatchV:
			if rec, ok := r[code[pc+1]].(*rt.Record); ok && rec.Desc.Kind == rt.KindEnum {
				w[d] = b2w(rec.Desc.Name == c.ks[code[pc+2]] && rec.Desc.Variants[rec.Tag].Name == c.ks[code[pc+3]])
			} else if err = m.irInstr(fr, c.irs[code[pc+4]]); err != nil {
				// Not a variant: the handler reports it as the walker did.
				goto failed
			}
			pc += 5
		case opProjP:
			// A positional variant's one payload, straight from its slot.
			if rec, ok := r[code[pc+1]].(*rt.Record); ok && rec.Desc.Kind == rt.KindEnum &&
				rec.Desc.Variants[rec.Tag].Shape == rt.VariantPositional {
				fr.writeField(ir.Temp(d), rec, &rec.Desc.Variants[rec.Tag].Fields[0])
			} else {
				err = m.irInstr(fr, c.irs[code[pc+2]])
			}
			if err == nil && fr.bad != nil {
				err = fr.bad
			}
			if err != nil {
				goto failed
			}
			pc += 3
		case opProjS:
			// A tuple's component by index, straight from its slot.
			if rec, ok := r[code[pc+1]].(*rt.Record); ok && rec.Desc.Kind == rt.KindTuple &&
				int(code[pc+2]) < len(rec.Desc.Fields) {
				fr.writeField(ir.Temp(d), rec, &rec.Desc.Fields[code[pc+2]])
			} else {
				err = m.irInstr(fr, c.irs[code[pc+3]])
			}
			if err == nil && fr.bad != nil {
				err = fr.bad
			}
			if err != nil {
				goto failed
			}
			pc += 4
		case opMatchL:
			// A list pattern's length test: the cell's cached length.
			if xs, ok := r[code[pc+1]].(*list); ok {
				length := 0
				if xs != nil {
					length = xs.Len
				}
				if code[pc+3] != 0 {
					w[d] = b2w(length >= int(code[pc+2]))
				} else {
					w[d] = b2w(length == int(code[pc+2]))
				}
			} else if err = m.irInstr(fr, c.irs[code[pc+4]]); err != nil {
				// Not a list: the handler reports it.
				goto failed
			}
			pc += 5
		case opProjL:
			// A list pattern's element at position i, or its cells from i
			// on, walked from the front. A list too short for the read, or a
			// subject that is no list, goes to the handler, which reports it.
			xs, ok := r[code[pc+1]].(*list)
			i := code[pc+2]
			for ok && i > 0 && xs != nil {
				xs, i = xs.Tail, i-1
			}
			switch {
			case ok && i == 0 && code[pc+3] != 0:
				fr.writeBoxed(ir.Temp(d), xs)
			case ok && i == 0 && xs != nil:
				fr.writeBoxed(ir.Temp(d), xs.Head)
			default:
				err = m.irInstr(fr, c.irs[code[pc+4]])
			}
			if err == nil && fr.bad != nil {
				err = fr.bad
			}
			if err != nil {
				goto failed
			}
			pc += 5
		case opProjF:
			// A struct's or record's field by name, through the instruction's
			// cache of the last descriptor it read: one pointer compare and an
			// indexed load when the subject's layout repeats.
			found := false
			if rec, ok := r[code[pc+1]].(*rt.Record); ok && (rec.Desc.Kind == rt.KindStruct || rec.Desc.Kind == rt.KindAnon) {
				cache := &c.pcache[code[pc+4]]
				hit := cache.Load()
				if hit == nil || hit.desc != rec.Desc {
					if i := rec.Desc.FieldIndex(c.ks[code[pc+2]]); i >= 0 {
						hit = &projHit{desc: rec.Desc, field: &rec.Desc.Fields[i]}
						cache.Store(hit)
					} else {
						hit = nil
					}
				}
				if hit != nil {
					fr.writeField(ir.Temp(d), rec, hit.field)
					found = true
				}
			}
			if !found {
				err = m.irInstr(fr, c.irs[code[pc+3]])
			}
			if err == nil && fr.bad != nil {
				err = fr.bad
			}
			if err != nil {
				goto failed
			}
			pc += 5
		case opMake:
			// A struct, record, tuple, distinct or variant over a descriptor
			// the compiler resolved: each operand written into its field's
			// slot, a scalar straight from its register.
			desc := c.descs[code[pc+1]]
			var rec *rt.Record
			if desc.Kind == rt.KindEnum {
				rec = desc.NewVariant(int(code[pc+2]))
			} else {
				rec = desc.New()
			}
			n := int(code[pc+3])
			fields := rec.Layout().Fields
			for i := range n {
				if err = fr.fill(rec, &fields[code[pc+4+2*i]], ir.Temp(code[pc+5+2*i])); err != nil {
					goto failed
				}
			}
			r[d] = rec
			pc += 4 + 2*n
		case opUpdate, opUpdateIn:
			// A struct update over the fields the instruction's cache
			// resolved for the base's descriptor: one clone, each new value
			// written into its slot, a scalar straight from its register.
			// opUpdateIn writes into the base itself, which nothing reads
			// again (inplace.go).
			n := int(code[pc+4])
			ops := code[pc+5 : pc+5+3*n]
			done := false
			if rec, ok := r[code[pc+1]].(*rt.Record); ok && rec != nil && (rec.Desc.Kind == rt.KindStruct || rec.Desc.Kind == rt.KindAnon) {
				cache := &c.ucache[code[pc+3]]
				hit := cache.Load()
				if hit == nil || hit.desc != rec.Desc {
					hit = resolveUpdate(rec.Desc, ops, c.ks)
					cache.Store(hit)
				}
				if hit.fields != nil {
					out := rec
					if opcode(ins&0xff) != opUpdateIn || !ownsStorage(rec) || fr.owned&c.uneed[code[pc+3]] != c.uneed[code[pc+3]] {
						out = rec.Clone()
					}
					for i, f := range hit.fields {
						if err = fr.fillOver(out, f, ir.Temp(ops[3*i+1])); err != nil {
							goto failed
						}
					}
					r[d] = out
					done = true
				}
			}
			if !done {
				err = m.irInstr(fr, c.irs[code[pc+2]])
				if err == nil && fr.bad != nil {
					err = fr.bad
				}
				if err != nil {
					goto failed
				}
			}
			pc += 5 + 3*n

		case opLoop:
			// A function's tail call to itself (loop.go): the operands move
			// into the parameters and the body starts again past the
			// constants loaded at entry, in the same activation, as
			// opTail's self call does. A test body's tail call calls, by
			// the opTail after this.
			if fr.testBody {
				pc++
				break
			}
			if m.fuel != nil {
				if err = m.fuel.burn(fr, pc); err != nil {
					goto failed
				}
			}
			if fr.runtime.Stopping() {
				if err = safePoint(fr.runtime); err != nil {
					goto failed
				}
			}
			lp := &c.loops[d]
			if lp.moves != 0 {
				fr.owned = handedOver(fr.owned, c.moves[lp.moves-1])
			} else {
				fr.owned = 0
			}
			if lp.cycles {
				loopWords(w, stk.b[fr.wb:fr.wb+c.nW], lp.w)
				loopRegs(s, lp.s)
				loopRegs(r, lp.r)
			} else {
				// No move reads the scratch: each is a register's copy.
				for _, mv := range lp.w {
					x := w[mv.src]
					w[mv.dst] = x
					if x == rt.BigWord {
						stk.b[fr.wb+int(mv.dst)] = stk.b[fr.wb+int(mv.src)]
					}
				}
				for _, mv := range lp.s {
					s[mv.dst] = s[mv.src]
				}
				for _, mv := range lp.r {
					r[mv.dst] = r[mv.src]
				}
			}
			if fr.trace != nil || fr.stages != nil {
				fr.trace, fr.stages = nil, nil
			}
			pc = c.selfEntry

		case opCall, opTail, opCallO, opTailO:
			if m.fuel != nil {
				if err = m.fuel.burn(fr, pc); err != nil {
					goto failed
				}
			}
			if fr.runtime.Stopping() {
				if err = safePoint(fr.runtime); err != nil {
					goto failed
				}
			}
			callee = m.codeOf(c.callees[code[pc+1]])
			n := int(code[pc+2])
			args = code[pc+3 : pc+3+n]
			op := opcode(ins & 0xff)
			// owned are the arguments handed to the callee as its own.
			owned = 0
			width = 3 + n
			if op >= opCallO {
				owned = handedOver(fr.owned, c.moves[code[pc+3+n]])
				op -= opCallO - opCall
				width++
			}
			if op == opTail && !fr.testBody {
				// A tail call: the callee replaces this activation. With
				// deferred calls pending, the operands are boxed first,
				// because the deferred calls run on this stack before the
				// callee's window replaces this one.
				if callee == c && len(fr.deferred) == 0 && !c.boot && m.dbg == nil {
					// A function's tail call to itself: the window stays,
					// so the operands move into the parameters and the
					// body starts over. A function running there now has
					// no stdlib entry to keep (tailInto) and its exit
					// hooks are installed already if it needs them.
					fr.selfTail(args)
					fr.owned = owned
					pc = c.selfEntry
					continue
				}
				if len(fr.deferred) != 0 {
					next := &tailTransfer{fn: callee.fn, args: make([]any, n)}
					for i, a := range args {
						next.args[i] = fr.boxLoc(loc(a), callee.types[callee.fn.Params()[i].Temp])
					}
					fr.tailInto(next.fn, at)
					if err = m.transfer(fr, next); err != nil {
						return m.finish(fr, err)
					}
				} else {
					fr.tailInto(callee.fn, at)
					fr.moveTailArgs(callee, args)
					fr.owned = owned
					if callee.boot {
						// A tail call into boot runs it on a boot frame.
						fr.runtime = rt.EnterBoot(fr.runtime)
					}
					if m.dbg != nil {
						fr.tail, fr.taps, fr.entered = true, nil, true
					}
				}
				c = fr.c
				code = c.code
				w, s, r = stk.w[fr.wb:fr.wb+c.nW], stk.s[fr.sb:fr.sb+c.nS], stk.r[fr.rb:fr.rb+c.nR]
				pc = 0
				if c.guard && !fr.guarded {
					return errNeedsGuard
				}
				continue
			}
			caps, dst = nil, ir.Temp(d)
			goto enter

		case opCallV:
			// A call whose callee is a value (valuecall.go): entered as a
			// direct call is, or made by the handler.
			vc := c.vcalls[d]
			var ok bool
			if callee, caps, ok = m.valueCallee(fr, vc, r); !ok {
				err = m.irInstr(fr, c.irs[vc.handler])
				w, s, r = stk.w[fr.wb:fr.wb+c.nW], stk.s[fr.sb:fr.sb+c.nS], stk.r[fr.rb:fr.rb+c.nR]
				if err == nil && fr.bad != nil {
					err = fr.bad
				}
				if err != nil {
					goto failed
				}
				pc++
				break
			}
			if m.fuel != nil {
				if err = m.fuel.burn(fr, pc); err != nil {
					goto failed
				}
			}
			if fr.runtime.Stopping() {
				if err = safePoint(fr.runtime); err != nil {
					goto failed
				}
			}
			args, owned, dst, width = vc.args, 0, vc.call.Dst(), 1
			goto enter

		case opLeave:
			// A view's return with its answer in the call's destination
			// (inline.go); every other way out of a view leaves the loop
			// (Machine.exec).
			c, at = fr.leaveView(false)
			code = c.code
			pc = at + 1
		case opTailV:
			// A view's tail call (inline.go): the view leaves, and its
			// caller makes the call into the destination of the call the
			// view stands for, as the callee's tail call would.
			if m.fuel != nil {
				if err = m.fuel.burn(fr, pc); err != nil {
					goto failed
				}
			}
			if fr.runtime.Stopping() {
				if err = safePoint(fr.runtime); err != nil {
					goto failed
				}
			}
			callee = m.codeOf(c.callees[code[pc+1]])
			n := int(code[pc+2])
			args = code[pc+3 : pc+3+n]
			owned = 0
			if mv := code[pc+3+n]; mv != 0 {
				owned = handedOver(fr.owned, c.moves[mv-1])
			}
			caps, dst = nil, c.dst
			c, at = fr.leaveView(false)
			code = c.code
			pc, width = at, 1
			goto enter
		case opSwitch:
			// A view's tail call compiled in (inline.go): the callee's view
			// replaces the view, as a tail call replaces an activation.
			if m.fuel != nil {
				if err = m.fuel.burn(fr, pc); err != nil {
					goto failed
				}
			}
			if fr.runtime.Stopping() {
				if err = safePoint(fr.runtime); err != nil {
					goto failed
				}
			}
			c = fr.switchView(c.views[d])
			code = c.code
			pc = 0
		case opInline:
			// A call compiled into this code (inline.go): its callee's view
			// becomes the activation's code, as a call's entry would make
			// the callee's, with the checks a call's entry makes.
			if m.fuel != nil {
				if err = m.fuel.burn(fr, pc); err != nil {
					goto failed
				}
			}
			if fr.runtime.Stopping() {
				if err = safePoint(fr.runtime); err != nil {
					goto failed
				}
			}
			if fr.depth >= rt.MaxCallDepth {
				err = callDepthExceeded{}
				goto failed
			}
			c = fr.enterView(c.views[d])
			code = c.code
			pc = 0

		case opJmp:
			pc = int(code[pc+1])
			if pc <= at {
				if m.fuel != nil {
					if err = m.fuel.burn(fr, at); err != nil {
						goto failed
					}
				}
				if fr.runtime.Stopping() {
					if err = safePoint(fr.runtime); err != nil {
						goto failed
					}
				}
			}
		case opBr:
			if w[d] != 0 {
				pc = int(code[pc+1])
			} else {
				pc = int(code[pc+2])
			}
			if pc <= at {
				if m.fuel != nil {
					if err = m.fuel.burn(fr, at); err != nil {
						goto failed
					}
				}
				if fr.runtime.Stopping() {
					if err = safePoint(fr.runtime); err != nil {
						goto failed
					}
				}
			}
		case opBrCmpI, opBrCmpF:
			// A comparison and the branch that reads it: opCmpI or opCmpF's
			// test, then opBr's jump.
			var held bool
			if opcode(ins&0xff) == opBrCmpI {
				a, b := int64(w[code[pc+1]]), int64(w[code[pc+2]])
				if a == math.MinInt64 || b == math.MinInt64 {
					a, b = fr.slowCompare(code[pc+1], code[pc+2]), 0
				}
				switch d {
				case condEq:
					held = a == b
				case condNe:
					held = a != b
				case condLt:
					held = a < b
				case condLe:
					held = a <= b
				case condGt:
					held = a > b
				default:
					held = a >= b
				}
			} else {
				a, b := math.Float64frombits(w[code[pc+1]]), math.Float64frombits(w[code[pc+2]])
				switch d {
				case condEq:
					held = rt.EqFloat(a, b)
				case condNe:
					held = !rt.EqFloat(a, b)
				case condLt:
					held = a < b
				case condLe:
					held = a <= b
				case condGt:
					held = a > b
				default:
					held = a >= b
				}
			}
			if held {
				pc = int(code[pc+3])
			} else {
				pc = int(code[pc+4])
			}
			if pc <= at {
				if m.fuel != nil {
					if err = m.fuel.burn(fr, at); err != nil {
						goto failed
					}
				}
				if fr.runtime.Stopping() {
					if err = safePoint(fr.runtime); err != nil {
						goto failed
					}
				}
			}
		case opBrX:
			var cond any
			if cond, err = fr.read(ir.Temp(d)); err != nil {
				return m.finish(fr, err)
			}
			taken, isBool := asBool(cond)
			if !isBool {
				return m.finish(fr, fmt.Errorf("vm: %s: %s branches on %T, which is not a Bool",
					fr.fn.Name(), ir.BlockID(code[pc+3]), cond))
			}
			if taken {
				pc = int(code[pc+1])
			} else {
				pc = int(code[pc+2])
			}
			if pc <= at {
				if m.fuel != nil {
					if err = m.fuel.burn(fr, at); err != nil {
						goto failed
					}
				}
				if fr.runtime.Stopping() {
					if err = safePoint(fr.runtime); err != nil {
						goto failed
					}
				}
			}

		case opRet:
			t := ir.Temp(d)
			l := c.locs[t]
			stk.rcls, stk.rty = l.bank(), c.types[t]
			switch l.bank() {
			case bankW:
				stk.rw = w[l.reg()]
				if stk.rw == rt.BigWord {
					stk.rr = stk.b[fr.wb+l.reg()]
				}
			case bankS:
				stk.rs = s[l.reg()]
			case bankR:
				stk.rr = r[l.reg()]
				if stk.rr == nil {
					_, err = fr.read(t)
					return m.finish(fr, err)
				}
			}
			return m.finish(fr, nil)
		case opRetU:
			stk.rcls, stk.rty = bankNone, nil
			return m.finish(fr, nil)
		case opRetP:
			// A tuple the function kept split, returned in parts, or a
			// return slot holding a Some or an Ok of one in parts
			// (wrapReturns), or any other value boxed when its tag is clear.
			if p := &c.packed[d]; p.kind == packOption && w[p.tag] == 0 {
				stk.setRet(r[c.locs[d].reg()])
			} else {
				stk.setRetParts(fr, p)
			}
			return m.finish(fr, nil)
		case opRetCtl:
			t := c.ctls[d]
			out := &ctlValue{ctl: t.Ctl()}
			if t.HasVal() {
				if out.v, err = fr.read(t.Val()); err != nil {
					return m.finish(fr, err)
				}
			}
			stk.setRet(out)
			return m.finish(fr, nil)

		case opIR:
			err = m.irInstr(fr, c.irs[d])
			if err == nil && fr.bad != nil {
				err = fr.bad
			}
			w, s, r = stk.w[fr.wb:fr.wb+c.nW], stk.s[fr.sb:fr.sb+c.nS], stk.r[fr.rb:fr.rb+c.nR]
			if err == errTailTransfer {
				next := fr.next
				fr.next = nil
				fr.tailInto(next.fn, at)
				if err = m.transfer(fr, next); err != nil {
					return m.finish(fr, err)
				}
				c = fr.c
				code = c.code
				w, s, r = stk.w[fr.wb:fr.wb+c.nW], stk.s[fr.sb:fr.sb+c.nS], stk.r[fr.rb:fr.rb+c.nR]
				pc = 0
				if (c.guard || fr.releases != nil) && !fr.guarded {
					return errNeedsGuard
				}
				continue
			}
			if err != nil {
				goto failed
			}
			pc++

		case opHost:
			h := &c.hostCalls[d]
			if h.regs != nil && !m.hooked {
				// The adapter's register form: operands and answer in
				// registers, nothing boxed (hostslots.go).
				carried, ran, herr := fr.callSlots(h, m.noteGo)
				w, s, r = stk.w[fr.wb:fr.wb+c.nW], stk.s[fr.sb:fr.sb+c.nS], stk.r[fr.rb:fr.rb+c.nR]
				if herr != nil {
					err = herr
					goto failed
				}
				if ran {
					fr.writeAnswer(h, carried)
					if fr.bad != nil {
						err = fr.bad
						goto failed
					}
					pc++
					break
				}
			}
			// The operands go in the activation record's scratch slice: a
			// host reads its operands during the call and keeps none of the
			// slice. A debug machine records them (debugtravel.go), so it
			// takes a fresh slice.
			var args []any
			if m.dbg != nil {
				args = make([]any, len(h.args))
			} else {
				args = fr.hostArgs(len(h.args))
			}
			for i, t := range h.args {
				if args[i], err = fr.read(t); err != nil {
					goto failed
				}
			}
			var v any
			var herr error
			switch {
			case m.hooked:
				v, herr = m.hookedCallHost(fr, h, args)
			case h.inPlace != nil && fr.owned&h.need == h.need:
				// A collection operation whose receiver this activation
				// owns and never reads again writes it in place.
				v, herr = h.inPlace(m.boundAt(fr, h.name), h.call.Pos(), args)
			case h.intr != nil:
				v, herr = h.intr(m.boundAt(fr, h.name), h.call.Pos(), args)
			default:
				v, herr = callAdapter(m.noteGo, fr, h.call.Pos(), h.fn, args)
			}
			clear(args)
			w, s, r = stk.w[fr.wb:fr.wb+c.nW], stk.s[fr.sb:fr.sb+c.nS], stk.r[fr.rb:fr.rb+c.nR]
			if herr != nil {
				err = herr
				goto failed
			}
			fr.write(h.dst, v)
			if fr.bad != nil {
				err = fr.bad
				goto failed
			}
			pc++

		case opHostM:
			// A crossing answering an Option its uses only take apart: the
			// payload (or None) and the tag in registers (optionfuse.go).
			h := &c.hostCalls[d]
			if h.inLoop && !m.hooked && fr.readFused(h, int(code[pc+1])) {
				// A read of the value's storage, done here.
				pc += 2
				break
			}
			err = m.hostOption(fr, h, int(code[pc+1]))
			w, s, r = stk.w[fr.wb:fr.wb+c.nW], stk.s[fr.sb:fr.sb+c.nS], stk.r[fr.rb:fr.rb+c.nR]
			if err == nil && fr.bad != nil {
				err = fr.bad
			}
			if err != nil {
				goto failed
			}
			pc += 2
		case opTagIs:
			w[d] = b2w(w[code[pc+1]] == uint64(code[pc+2]))
			pc += 3
		case opProjM, opDefaultM:
			if w[code[pc+2]] != 0 {
				// The payload's register, which is the fused temporary's own
				// reference register for a payload kept boxed.
				p := &c.packed[code[pc+1]]
				src, l := p.payload, c.locs[d]
				switch {
				case p.parts != nil:
					// A tuple payload: its components moved into a split
					// tuple's registers, or built for any other reader.
					if !fr.moveParts(ir.Temp(d), p) {
						fr.write(ir.Temp(d), fr.boxParts(p))
					}
				case src.bank() == bankW && l.bank() == bankW:
					stk.setWord(fr.wb+l.reg(), w[src.reg()], stk.b[fr.wb+src.reg()])
				case src.bank() == bankS && l.bank() == bankS:
					s[l.reg()] = s[src.reg()]
				case src.bank() != bankR:
					fr.write(ir.Temp(d), fr.boxLoc(src, p.ptype))
				default:
					fr.writeBoxed(ir.Temp(d), r[src.reg()])
				}
			} else if opcode(ins&0xff) == opDefaultM {
				// A None or an Err: the default, which is in a register of
				// the destination's bank (compiler.defaultTake).
				dl, sl := c.locs[d], c.locs[code[pc+3]]
				switch dl.bank() {
				case bankW:
					stk.setWord(fr.wb+dl.reg(), w[sl.reg()], stk.b[fr.wb+sl.reg()])
				case bankS:
					s[dl.reg()] = s[sl.reg()]
				case bankR:
					r[dl.reg()] = r[sl.reg()]
				}
			} else {
				// A None: the handler reads the None value the register
				// holds and reports it.
				err = m.irInstr(fr, c.irs[code[pc+3]])
			}
			if err == nil && fr.bad != nil {
				err = fr.bad
			}
			if err != nil {
				goto failed
			}
			pc += 4
		case opTryM:
			if w[d] == 0 {
				// A None leaves: the handler propagates the None value.
				if err = m.irInstr(fr, c.irs[code[pc+1]]); err != nil {
					goto failed
				}
			}
			pc += 2

		case opFail:
			return m.finish(fr, c.fails[d])

		case opStmt:
			fr.pc = pc
			if m.dbg.active.Load() {
				if err = m.dbg.stmt(fr, int(d)); err != nil {
					fr.entered = false
					goto failed
				}
			}
			fr.entered = false
			pc++
		case opPC:
			fr.pc = pc
			pc++
		case opTap:
			m.dbg.tap(fr, ir.Temp(d))
			pc++
		case opEnter:
			c.entries.Add(1)
			pc++

		default:
			return fmt.Errorf("vm: %s: opcode %d at %d", fr.fn.Name(), ins&0xff, pc)
		}
		continue
	enter:
		// A call of callee from this activation, opCall's or opCallV's: a
		// window on this stack, each operand moved from its register into
		// the parameter register of the same bank, a function value's
		// captures written after them, and the answer delivered into dst.
		{
			if fr.depth >= rt.MaxCallDepth {
				err = callDepthExceeded{}
				goto failed
			}
			cf := stk.newFrame()
			cf.c, cf.fn, cf.runtime, cf.depth, cf.testBody, cf.owned = callee, callee.fn, fr.runtime, fr.depth+1, false, owned
			if callee.boot {
				// A test's call of an entry boot builds the app on a boot
				// frame, as a group's `boot` line does.
				cf.runtime = rt.EnterBoot(cf.runtime)
			}
			cf.wb, cf.sb, cf.rb = stk.push(callee)
			pw, ps, pr := cf.wb, cf.sb, cf.rb
			for _, a := range args {
				l := loc(a)
				switch l.bank() {
				case bankW:
					x := w[l.reg()]
					stk.w[pw] = x
					if x == rt.BigWord {
						stk.b[pw] = stk.b[fr.wb+l.reg()]
					}
					pw++
				case bankS:
					stk.s[ps] = s[l.reg()]
					ps++
				case bankR:
					stk.r[pr] = r[l.reg()]
					pr++
				}
			}
			if caps != nil {
				if err = cf.writeCaptures(len(args), caps); err != nil {
					goto failed
				}
			}
			err = m.exec(cf)
			w, s, r = stk.w[fr.wb:fr.wb+c.nW], stk.s[fr.sb:fr.sb+c.nS], stk.r[fr.rb:fr.rb+c.nR]
			if err != nil {
				goto failed
			}
			fr.deliver(dst)
			if fr.bad != nil {
				err = fr.bad
				goto failed
			}
			pc += width
			continue
		}
	failed:
		fr.bad = nil
		pc, err = m.fault(fr, at, err)
		if pc < 0 {
			return m.finish(fr, err)
		}
		// A fault edge was taken: the handler's block runs next.
		err = nil
	}
}

// slowInt is an Int operation's slow path: an operand is big or
// math.MinInt64, or the int64 result left int64 or is math.MinInt64. It
// answers exactly, in rt, and writes the result and its shadow. Kept out of
// the loop, so the loop's own code stays the fast path. A zero divisor never
// reaches here: the loop faults on it first.
//
//go:noinline
func (fr *frame) slowInt(op opcode, d, a, b uint32) {
	w, sh := fr.stk.w[fr.wb:fr.wb+fr.c.nW], fr.shadows()
	x := intAt(w, sh, a)
	var v any
	switch op {
	case opAddI:
		v = rt.IntAdd(x, intAt(w, sh, b))
	case opSubI:
		v = rt.IntSub(x, intAt(w, sh, b))
	case opMulI:
		v = rt.IntMul(x, intAt(w, sh, b))
	case opDivI:
		v, _ = rt.IntQuo(x, intAt(w, sh, b))
	case opRemI:
		v, _ = rt.IntRem(x, intAt(w, sh, b))
	case opNegI:
		v = rt.IntNeg(x)
	case opAndI:
		v = rt.IntAnd(x, intAt(w, sh, b))
	case opOrI:
		v = rt.IntOr(x, intAt(w, sh, b))
	case opXorI:
		v = rt.IntXor(x, intAt(w, sh, b))
	case opNotI:
		v = rt.IntNot(x)
	}
	fr.stk.setInt(w, sh, d, v)
}

// slowShift is a shift's slow path: an operand is big or math.MinInt64, the
// count is negative or past 62, or the result left int64. A count the shift
// refuses is the fault it answers.
//
//go:noinline
func (fr *frame) slowShift(op opcode, d, a, b uint32, line int) error {
	w, sh := fr.stk.w[fr.wb:fr.wb+fr.c.nW], fr.shadows()
	x, n := intAt(w, sh, a), intAt(w, sh, b)
	var v any
	var ok bool
	if op == opShlI {
		v, ok = rt.IntShl(x, n)
	} else {
		v, ok = rt.IntShr(x, n)
	}
	if !ok {
		return rt.ShiftCountError(line, n, op == opShlI)
	}
	fr.stk.setInt(w, sh, d, v)
	return nil
}

// slowCompare is -1, 0 or 1 for the Ints in word registers a and b, one of
// which is rt.BigWord.
//
//go:noinline
func (fr *frame) slowCompare(a, b uint32) int64 {
	w, sh := fr.stk.w[fr.wb:fr.wb+fr.c.nW], fr.shadows()
	return int64(rt.IntCompare(intAt(w, sh, a), intAt(w, sh, b)))
}

// mulHigh is the high word bits.Mul64 answers for the int64 product a*b when
// that product fits int64: the sign extension of its low word. The unsigned
// high word of two's-complement operands differs from the signed one by the
// operands' signs, which this folds in, so `hi != mulHigh(a, b, lo)` says the
// signed product does not fit.
func mulHigh(a, b int64, lo uint64) uint64 {
	hi := uint64(int64(lo) >> 63)
	if a < 0 {
		hi += uint64(b)
	}
	if b < 0 {
		hi += uint64(a)
	}
	return hi
}

// wrapWord is the low 64 bits of the Int in word register i.
func wrapWord(w []uint64, sh []any, i uint32) uint64 {
	x := w[i]
	if x == rt.BigWord {
		if b := sh[i]; b != nil {
			return uint64(rt.Wrap64(b))
		}
	}
	return x
}

// setWrapped writes a wrapping operation's int64 result into word register
// i: always an int64, so a word of rt.BigWord has a nil shadow.
func (fr *frame) setWrapped(i uint32, x uint64) {
	j := fr.wb + int(i)
	fr.stk.w[j] = x
	if x == rt.BigWord {
		fr.stk.b[j] = nil
	}
}

// shadows is the shadow of fr's word window: the big Int beside each word of
// rt.BigWord. The loop reads it only on a slow path, so it holds no slice of
// its own.
func (fr *frame) shadows() []any { return fr.stk.b[fr.wb : fr.wb+fr.c.nW] }

func b2w(b bool) uint64 {
	if b {
		return 1
	}
	return 0
}

// moveTailArgs is a direct tail call: the caller's deferred calls run after
// the operands are read, then the callee replaces the caller in this frame
// and its parameters receive the operands.
func (fr *frame) moveTailArgs(callee *code, args []uint32) {
	big := fr.takeTailArgs(args)
	fr.enterCode(callee)
	fr.putTailArgs(big)
}

// takeTailArgs reads a tail call's operands into the register stack's
// scratch, before anything writes a parameter one of them may be, and
// reports whether a word among them is a big Int, whose shadow it reads too.
func (fr *frame) takeTailArgs(args []uint32) (big bool) {
	stk := fr.stk
	stk.tw, stk.ts, stk.tr = stk.tw[:0], stk.ts[:0], stk.tr[:0]
	for _, a := range args {
		l := loc(a)
		switch l.bank() {
		case bankW:
			x := stk.w[fr.wb+l.reg()]
			stk.tw = append(stk.tw, x)
			big = big || x == rt.BigWord
		case bankS:
			stk.ts = append(stk.ts, stk.s[fr.sb+l.reg()])
		case bankR:
			stk.tr = append(stk.tr, stk.r[fr.rb+l.reg()])
		}
	}
	if big {
		// Only a word of rt.BigWord has a shadow to carry, so the shadows
		// move only when one of the words is one.
		stk.tb = stk.tb[:0]
		for _, a := range args {
			if l := loc(a); l.bank() == bankW {
				stk.tb = append(stk.tb, stk.b[fr.wb+l.reg()])
			}
		}
	}
	return big
}

// putTailArgs writes the operands takeTailArgs read into the parameters,
// the first registers of their banks.
func (fr *frame) putTailArgs(big bool) {
	stk := fr.stk
	copy(stk.w[fr.wb:], stk.tw)
	if big {
		copy(stk.b[fr.wb:], stk.tb)
		clear(stk.tb)
	}
	copy(stk.s[fr.sb:], stk.ts)
	copy(stk.r[fr.rb:], stk.tr)
	clear(stk.ts)
	clear(stk.tr)
}

// selfTail is a function's direct tail call to itself: the operands, read
// first since a parameter may be one, move into the parameters, which are
// the first registers of their banks. The window keeps its size, so nothing
// is cleared or reserved; a register the next run writes before it reads is
// left as it is.
func (fr *frame) selfTail(args []uint32) {
	if fr.c.wordParams {
		fr.selfTailWords(args)
		return
	}
	stk := fr.stk
	var ws [8]uint64
	var ss [4]string
	var rs [4]any
	nw, ns, nr, big := 0, 0, 0, false
	for _, a := range args {
		switch l := loc(a); l.bank() {
		case bankW:
			if nw == len(ws) {
				fr.selfTailSlow(args)
				return
			}
			ws[nw] = stk.w[fr.wb+l.reg()]
			big = big || ws[nw] == rt.BigWord
			nw++
		case bankS:
			if ns == len(ss) {
				fr.selfTailSlow(args)
				return
			}
			ss[ns] = stk.s[fr.sb+l.reg()]
			ns++
		case bankR:
			if nr == len(rs) {
				fr.selfTailSlow(args)
				return
			}
			rs[nr] = stk.r[fr.rb+l.reg()]
			nr++
		}
	}
	if big {
		fr.selfTailSlow(args)
		return
	}
	copy(stk.w[fr.wb:], ws[:nw])
	copy(stk.s[fr.sb:], ss[:ns])
	copy(stk.r[fr.rb:], rs[:nr])
	if fr.trace != nil || fr.stages != nil {
		fr.trace, fr.stages = nil, nil
	}
}

// selfTailWords is selfTail for a function whose parameters are all words, at
// most eight: an Int, Float or Bool loop. Only the word array is set up.
func (fr *frame) selfTailWords(args []uint32) {
	w := fr.stk.w[fr.wb : fr.wb+fr.c.nW]
	var ws [8]uint64
	big := false
	for i, a := range args {
		ws[i] = w[loc(a).reg()]
		big = big || ws[i] == rt.BigWord
	}
	if big {
		fr.selfTailSlow(args)
		return
	}
	copy(w, ws[:len(args)])
	if fr.trace != nil || fr.stages != nil {
		fr.trace, fr.stages = nil, nil
	}
}

// selfTailSlow is selfTail for operands that do not fit its arrays or that
// carry a big Int: they move through the register stack's scratch, and the
// window stays as selfTail's does. Entering the code again would clear the
// string and reference banks, and the body restarts past the constants
// loaded at entry (consthoist.go), so a hoisted string would read as "".
//
//go:noinline
func (fr *frame) selfTailSlow(args []uint32) {
	fr.putTailArgs(fr.takeTailArgs(args))
	fr.trace, fr.stages = nil, nil
}

// call runs one function to its Return, from Go.
func (m *Machine) call(f *ir.Func, args []any) (any, error) {
	runtime := m.hostFrame
	if runtime == nil {
		runtime = rt.NewFrame(m.background())
	}
	return m.callWithFrame(f, args, runtime)
}

func (m *Machine) callWithFrame(f *ir.Func, args []any, runtime *rt.Frame) (any, error) {
	return m.activate(f, args, nil, runtime, false, m.depth, nil)
}

// callFrom runs f as a callee of the activation fr, on fr's runtime frame and
// register stack.
func (m *Machine) callFrom(fr *frame, f *ir.Func, args []any) (any, error) {
	return m.activate(f, args, nil, fr.runtime, false, fr.depth, fr.stk)
}
