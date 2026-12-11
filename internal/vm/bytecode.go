package vm

// The bytecode: what one `ir.Func` compiles to before this machine runs it.
//
// The graph is compiled once per function, on the function's first call, into
// a flat `[]uint32` whose registers live in three banks of one register stack
// per goroutine (exec.go). The compiler does four things the graph walker did
// on every execution:
//
//  1. It assigns every temporary a register in the bank its stored type's
//     `ValType.Class()` names: `word` (Int, Float, Bool, Byte, a distinct over
//     one), `str` (String, Bytes, a distinct over one) or `ref` (everything
//     else, and every temporary with no stored type). A `none` temporary (Unit,
//     a zero-sized marker) gets no register. Parameters take the first
//     registers of their banks in declaration order, so a caller writes its
//     arguments straight into the callee's window.
//  2. It linearizes the blocks into one instruction array with branch targets
//     as code offsets.
//  3. It resolves every direct, non-crossing callee to an entry in the
//     function's callee table, compiled on first use.
//  4. It records a site per instruction: its position, whether it can fault,
//     and the offset of its block's fault handler. Faults, call-depth errors
//     and `?` propagation read positions from the site table, so a fault's
//     text and line are the instruction's own, as they were in the walker.
//
// # INSTRUCTION FORMAT
//
// Word 0 of an instruction is the opcode in the low 8 bits and an operand in
// the high 24 (usually the destination register). The opcode decides how many
// operand words follow. Register operands index the opcode's bank; `T` below
// marks an operand that is a temporary rather than a register, resolved
// through the function's register map where a value can arrive in any bank.
//
// # WHAT RUNS THROUGH A HANDLER
//
// The scalar core — constants, moves, Int and Float arithmetic, comparisons,
// negation, concatenation, literal and variant tests, a list pattern's
// length tests and its reads from the front, payload and field reads,
// construction of structs, records, tuples and variants, struct
// updates, direct calls and tail calls, calls through a function value or
// an interface value, crossings into Go, and every terminator — has typed
// opcodes. Every other instruction compiles to
// `opIR`, which runs the instruction's handler (`Machine.irInstr`) over
// operands boxed from their banks into rt values and unboxed back into
// the destination's bank. Those handlers are the machine's implementations of
// iteration, assertions, construction of collections and ranges,
// projections, `?`, defers, once cells, app fields, Context, Debug and
// Display rendering, and the dispatched and indirect calls opCallV leaves
// to them (valuecall.go).
// The boxing seam is here so an instruction kind can move from `opIR` to a
// typed opcode one kind at a time.

import (
	"fmt"
	"github.com/nomi-language/nomi/hostadapt"
	"math"
	"strings"
	"sync/atomic"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

type opcode uint8

const (
	opNop    opcode = iota
	opLoadW         // dst | kw           word constant
	opLoadS         // dst | ks           string constant
	opLoadR         // dst | kr           shared value: a payload-free variant
	opLoadI         // dst | kr           Int constant of word rt.BigWord; kr is its shadow
	opOnce          // dstT | cell | idx  a forced once's value, else the handler
	opMovW          // dst | src
	opMovS          // dst | src
	opMovR          // dst | src
	opXMov          // dstT | srcT        a move across banks, through a box
	opAddI          // dst | a | b        exact
	opSubI          // dst | a | b
	opMulI          // dst | a | b
	opDivI          // dst | a | b
	opRemI          // dst | a | b
	opNegI          // dst | a
	opAddIW         // dst | a | b        wrapping
	opSubIW         // dst | a | b
	opMulIW         // dst | a | b
	opNegIW         // dst | a
	opAndI          // dst | a | b        bitwise, exact at any size
	opOrI           // dst | a | b
	opXorI          // dst | a | b
	opNotI          // dst | a
	opShlI          // dst | a | b        faults on a refused count
	opShrI          // dst | a | b
	opAddF          // dst | a | b
	opSubF          // dst | a | b
	opMulF          // dst | a | b
	opDivF          // dst | a | b
	opNegF          // dst | a
	opRemF          // dst | a | b        IEEE fmod
	opCmpI          // dst | a | b | cond
	opCmpF          // dst | a | b | cond
	opEqS           // dst | a | b | negate
	opEqW           // dst | a | b | negate   Bool, Byte and Int identity
	opNot           // dst | a
	opConcat        // dst | n | parts...
	opMatchV        // dst | subj(ref) | ks(enum) | ks(variant) | idx
	opProjP         // dstT | subj(ref) | idx
	opProjF         // dstT | subj(ref) | ks(field) | idx | cache
	opMake          // dst(ref) | desc | tag | n | (field, srcT)...
	opUpdate        // dst(ref) | base(ref) | idx | cache | n | (ks(field), srcT, slot)...
	opCall          // dstT | callee | n | args...
	opTail          // dstT | callee | n | args...
	opJmp           // _ | pc
	opBr            // cond(word) | tpc | fpc
	opBrX           // condT | tpc | fpc | block
	opRet           // srcT
	opRetU          // _
	opRetCtl        // idx                a control return, boxed
	opIR            // idx                an instruction run by its handler
	opHost          // idx                a crossing into a bound host adapter
	opFail          // idx                a compile-time refusal, raised on arrival
	// An Option a crossing answers and its uses only take apart, held as a tag
	// and a payload in registers instead of a record (optionfuse.go).
	opHostM // idx | tag          the crossing: payload to its register (None to the ref register), 1 or 0 to tag
	opTagIs // dst | tag | want   the variant test: tag == want
	opProjM // dstT | srcT | tag | idx the payload read; the handler for a None
	opTryM  // tag | idx          `?`: nothing for a Some, the handler for a None
	opProjS // dstT | subj(ref) | i | idx  a tuple's component i, straight from its slot
	opRetP  // srcT               a split tuple's return, in parts (tuplesplit.go)
	// `Option.with_default` or `Result.with_default` of a fused Option or
	// Result: the payload read, or for a None or an Err the default.
	opDefaultM // dstT | srcT | tag | defT
	// A comparison only its block's branch reads, and the branch, in one
	// dispatch (branchCompare).
	opBrCmpI // cond | a | b | tpc | fpc
	opBrCmpF // cond | a | b | tpc | fpc
	// A struct update that writes into its base, which nothing reads again
	// (inplace.go).
	opUpdateIn // as opUpdate
	// A direct call that hands its callee arguments the caller owns
	// (inplace.go): opCall and opTail, then the index of its moves.
	opCallO // dstT | callee | n | args... | moves
	opTailO // dstT | callee | n | args... | moves
	// A function's tail call to itself as a jump (loop.go): the moves of
	// its plan, then the body again. The opTail or opTailO after it is
	// the call a test body makes instead.
	opLoop // plan
	// A list pattern's questions and reads, straight from the cells: the
	// length test against a count (min 1: at least it), and the element at
	// position i or the cells from i on (suffix 1).
	opMatchL // dst | subj(ref) | count | min | idx
	opProjL  // dstT | subj(ref) | i | suffix | idx
	// A call through a function value or a dispatched call, its operands
	// passed in registers (valuecall.go).
	opCallV // idx
	// The opcodes below are emitted only for a machine with a debugger
	// (debug.go). A machine without one compiles none of them, and its
	// bytecode is what it would be if they did not exist.
	opStmt // idx                a statement boundary: the debugger's hook
	opPC   // _                  saves this pc before an instruction that may call
	opTap  // t                  records what a lazy pipeline stage passes on (debugpipe.go)
	// opEnter is emitted only for a machine counting entries (entries.go),
	// at pc 0 of every function.
	opEnter // _                 counts an entry into the function's body
	// Calls compiled into their callers (inline.go). opInline runs the
	// callee's view in this activation's window; opLeave is a view's
	// return whose answer is in the call's destination already; opTailV is
	// a view's tail call, which the view's caller makes (moves is the
	// index of its moves plus one, or 0); opSwitch is a view's tail call
	// whose callee's view replaces the view.
	opInline // view
	opLeave  // _
	opTailV  // _ | callee | n | args... | moves
	opSwitch // view
)

// Comparison conditions for opCmpI and opCmpF.
const (
	condEq uint32 = iota
	condNe
	condLt
	condLe
	condGt
	condGe
)

// bank is one of the register stack's three banks, or none.
type bank uint32

const (
	bankNone bank = iota
	bankW
	bankS
	bankR
)

// loc is where one temporary lives: its bank in the top two bits and its
// register in the rest. An argument operand of a call is a loc too. A
// register past the thirty bits is a compile panic (compilepanic.go), never
// a register in another bank.
type loc uint32

const locRegMask = 1<<30 - 1

func mkLoc(b bank, reg int) loc {
	if reg < 0 || reg > locRegMask {
		panic(fmt.Sprintf("register %d is past the %d a location holds", reg, locRegMask))
	}
	return loc(uint32(b)<<30 | uint32(reg))
}

func (l loc) bank() bank { return bank(l >> 30) }
func (l loc) reg() int   { return int(l & locRegMask) }

// code is one compiled function.
type code struct {
	fn   *ir.Func
	code []uint32
	// nW, nS and nR are the register counts per bank.
	nW, nS, nR int
	// params are the parameters' locations in declaration order.
	params []loc
	// locs and types are each temporary's location and stored type, indexed
	// by the Temp. A nil type is an untyped temporary, which lives in the ref
	// bank as an rt value.
	locs  []loc
	types []*ir.ValType
	// Constant pools.
	kw []uint64
	ks []string
	kr []any
	// descs are the descriptors opMake builds with; pcache is one field
	// cache per opProjF instruction, and ucache one resolution per opUpdate.
	descs  []*rt.TypeDesc
	pcache []atomic.Pointer[projHit]
	ucache []atomic.Pointer[updateHit]
	// uneed is, per ucache entry, the parameters an opUpdateIn needs the
	// activation to own to write in place (inplace.go).
	uneed []uint64
	// moves are, per opCallO and opTailO, the arguments it may hand its
	// callee as owned.
	moves [][]move
	// loops are the plans of the self tail calls compiled to opLoop.
	loops []loopPlan
	// folds are the folds that may hand their accumulator to their
	// callback as owned (inplace.go).
	folds map[*ir.Iter]ir.Fold
	// callees are the direct callees, resolved at compile time and compiled
	// on first call; vcalls the calls whose callee is a value (valuecall.go).
	callees []*fnSlot
	vcalls  []*valueCall
	// irs are the instructions opIR runs; fails the errors opFail raises.
	irs []ir.Instr
	// packed is, per temporary, how a value kept as registers instead of a
	// record is held (a fused Option, a split tuple), or nil when the
	// function keeps none. A boxed read rebuilds the value (readPacked).
	packed []packedTemp
	// hostCalls are the crossings opHost makes, each resolved to its bound
	// adapter at compile time.
	hostCalls []hostCall
	ctls      []*ir.Return
	onces     []*onceCell
	fails     []error
	// sites is the line and fault table, one entry per instruction in code
	// order. See site.
	sites []site
	// tails is the set of calls that transfer instead of calling.
	tails map[*ir.Call]bool
	// guard says an activation needs its exit hooks: the function registers
	// deferred calls or rebinds the Context, whose deadlines must end.
	guard bool
	// boot says the function is an entry boot this program records: an
	// activation of it runs on a boot frame (rt.EnterBoot), however it was
	// called, so a test that calls boot directly builds the app the way a
	// group's `boot` line does.
	boot bool
	// dbg is the statement and position table of a function compiled for a
	// debugger, or nil. See debug.go.
	dbg *codeDebug
	// entries counts the entries into the body of a function compiled for a
	// machine counting them (entries.go).
	entries atomic.Uint64
	// selfEntry is the pc a self tail call restarts at: past the constants
	// loaded at entry (consthoist.go).
	selfEntry int
	// wordParams says every parameter is a word, at most eight of them, so
	// a self tail call moves words only (selfTailWords).
	wordParams bool
	// views are the callees this code's opInline and opSwitch run, each
	// compiled into the activation's window (inline.go). A view's parent
	// is the code its call is in, callPC that call's pc, dst its
	// destination, level how many views enclose it and itself, and hands
	// the arguments the call may hand it as its own. inlined is every
	// function a view in this code, at any depth, was compiled from.
	views   []*code
	parent  *code
	callPC  int
	dst     ir.Temp
	level   int
	hands   []move
	inlined []*ir.Func
	// refused says a view has a tail call it cannot compile as opTailV,
	// so its call opens an activation instead. switched says the view is
	// one a tail call switches to (opSwitch), which returns where the
	// view it replaces does.
	refused  bool
	switched bool
}

// site is one instruction's entry in the line and fault table.
type site struct {
	pc  int
	pos ir.Pos
	// faults says the instruction can fault at its own position, so an error
	// out of it takes handler, or leaves the function marked as a Fault.
	faults bool
	// handler is the block the instruction's block faults to, or -1.
	handler int
}

// siteAt is the entry of the instruction starting at pc.
func (c *code) siteAt(pc int) *site {
	lo, hi := 0, len(c.sites)
	for lo < hi {
		mid := (lo + hi) / 2
		if c.sites[mid].pc < pc {
			lo = mid + 1
		} else {
			hi = mid
		}
	}
	if lo < len(c.sites) && c.sites[lo].pc == pc {
		return &c.sites[lo]
	}
	return nil
}

// classOf is the bank a value of type ty lives in. An untyped temporary is a
// boxed value in the ref bank.
//
// A distinct over a scalar lives in that scalar's bank, and a zero-sized
// marker has no storage: the value's identity is its stored type's symbol,
// which names the declaring module (`code_points.Codepoint`), and boxing it
// builds a record over that type's descriptor (values.go's boxWord).
func classOf(ty *ir.ValType) bank {
	if ty == nil {
		return bankR
	}
	switch ty.Class() {
	case ir.ClassNone:
		return bankNone
	case ir.ClassWord:
		return bankW
	case ir.ClassStr:
		return bankS
	}
	return bankR
}

// paramBanks is the bank of each of f's parameters, which is what a caller
// needs to write its arguments into a window it has not compiled.
func paramBanks(f *ir.Func) []bank {
	ps := f.Params()
	out := make([]bank, len(ps))
	for i, p := range ps {
		out[i] = classOf(f.TempType(p.Temp))
	}
	return out
}

// compiler is the state of compiling one function.
type compiler struct {
	m      *Machine
	c      *code
	blocks map[ir.BlockID]int
	// patches are code offsets holding a BlockID to replace with its pc.
	patches []int
	ksIndex map[string]uint32
	kwIndex map[uint64]uint32
	calleeI map[*ir.Func]uint32
	// aliased are the reads of a parameter whose destination shares the
	// parameter's register, and the copies whose source was computed
	// straight into the destination's register, so they compile to nothing.
	aliased map[ir.Instr]bool
	// fused are the temporaries holding an Option as a payload and a tag, and
	// each one's tag register (optionfuse.go).
	fused map[ir.Temp]uint32
	// split are the temporaries holding a tuple as its components, and each
	// component's register (tuplesplit.go).
	split map[ir.Temp][]loc
	// retWrap are the Somes and Oks of a split tuple the function only
	// returns, each with its tuple, which the return carries in parts
	// (wrappedReturns).
	retWrap map[ir.Temp]ir.Temp
	// uses and writes count each temporary's reads and definitions.
	uses, writes []int
	// hoisted are the constants loaded at entry (consthoist.go).
	hoisted map[ir.Instr]bool
	// inPlace are the updates that may write into their base, with the
	// parameters each needs owned, and moves the arguments each direct call
	// may hand on (inplace.go).
	inPlace map[*ir.Make]uint64
	moves   map[*ir.Call][]ir.Move
	// takes are the crossings that may write their receiver in place, with
	// the parameters each needs owned.
	takes map[*ir.Call]uint64
	// site is where a view compiles into its caller, or nil for a
	// function's own code; plans are the calls this function compiles into
	// views, with their callees, and viewTails a view's tail calls, which
	// its caller makes (opTailV) (inline.go).
	site      *inlineSite
	plans     map[*ir.Call]*ir.Func
	viewTails map[*ir.Call]bool
}

// compile turns f into bytecode. It cannot fail: an instruction the typed
// opcodes do not cover runs through its handler, and a graph fault the
// walker reported at run time (a missing block, a missing terminator) is an
// opFail raised when control arrives there, with the walker's text. A panic
// while compiling is a compiler bug; the body raises it as a *CompilePanic
// (compilepanic.go).
func (m *Machine) compile(f *ir.Func) (c *code) {
	defer recoverCompile(f, &c)
	if CompileHook != nil {
		CompileHook(f)
	}
	c = m.compileBody(f, nil)
	if len(c.views) > 0 {
		c.settleWindow()
	}
	return c
}

// compileBody compiles f: a function's own code, or with site, a view of f
// compiled into its caller (inline.go). A view's registers start where the
// caller's end, its parameters are the caller's operands' registers, its
// tail calls replace it (opSwitch, opTailV), and it has no entry hooks.
func (m *Machine) compileBody(f *ir.Func, site *inlineSite) *code {
	c := &code{fn: f, boot: site == nil && m.isBootFunc(f), guard: needsExitHooks(f)}
	cp := &compiler{m: m, c: c, site: site, blocks: map[ir.BlockID]int{},
		ksIndex: map[string]uint32{}, kwIndex: map[uint64]uint32{}, calleeI: map[*ir.Func]uint32{}}
	cp.assignRegisters()
	if site == nil {
		c.tails = ir.TailTransfers(f)
	} else {
		cp.viewTails = ir.TailTransfers(f)
	}
	cp.planInlines()
	cp.fuseOptions()
	cp.splitTuples()
	if o := m.ownership(f); o != nil {
		cp.inPlace, cp.moves, cp.takes = o.Updates, o.Moves, o.Takes
		c.folds = o.Folds
	}
	blocks := f.Blocks()
	if len(blocks) == 0 {
		cp.fail(f.Pos(), fmt.Errorf("vm: %s has no entry block", f.Name()))
		return c
	}
	if cp.m.dbg != nil {
		c.dbg = &codeDebug{stageTemps: stageTemps(f)}
	}
	cp.emitEnter(f)
	cp.hoistConstants()
	for _, b := range blocks {
		cp.blocks[b.ID()] = len(c.code)
		handler := -1
		if h, has := b.Fault(); has {
			handler = -2 - int(h) // patched below
		}
		marks := b.Stmts()
		fused := cp.branchCompare(b)
		for i, in := range b.Instrs() {
			if c.dbg != nil {
				marks = cp.debugBefore(b, i, in, marks)
			}
			if in != ir.Instr(fused) {
				cp.instr(in, handler)
			}
			if c.dbg != nil {
				cp.debugAfter(in)
			}
		}
		if c.dbg != nil {
			cp.debugBefore(b, len(b.Instrs()), nil, marks)
		}
		cp.term(b, fused)
	}
	if c.dbg != nil {
		c.dbg.markLineStarts()
	}
	for _, at := range cp.patches {
		id := ir.BlockID(c.code[at])
		pc, ok := cp.blocks[id]
		if !ok {
			// A branch to a block this function does not hold. The walker
			// reported it on arrival; the target becomes a refusal.
			pc = len(c.code)
			cp.fail(f.Pos(), fmt.Errorf("vm: %s: a terminator names %s, which is not a block "+
				"of this function", f.Name(), id))
		}
		c.code[at] = uint32(pc)
	}
	// A jump to a return is the return: the shared exit block every arm of a
	// value-producing `if` or `case` jumps to is one instruction. A jump to
	// a jump is followed, so a chain ending in a return folds too, and so
	// does one ending in a view's opLeave (inline.go).
	for _, st := range c.sites {
		if opcode(c.code[st.pc]&0xff) != opJmp {
			continue
		}
		to := c.code[st.pc+1]
		for hops := 0; hops < 8 && int(to) < len(c.code) && opcode(c.code[to]&0xff) == opJmp; hops++ {
			to = c.code[to+1]
		}
		if int(to) >= len(c.code) {
			continue
		}
		target := c.code[to]
		switch opcode(target & 0xff) {
		case opRet, opRetU, opRetP, opLeave:
			c.code[st.pc], c.code[st.pc+1] = target, uint32(opNop)
		}
	}
	for i := range c.sites {
		if h := c.sites[i].handler; h <= -2 {
			id := ir.BlockID(-2 - h)
			pc, ok := cp.blocks[id]
			if !ok {
				pc = len(c.code)
				cp.fail(f.Pos(), fmt.Errorf("vm: %s: the fault edge names %s, which is not a block "+
					"of this function", f.Name(), id))
			}
			c.sites[i].handler = pc
		}
	}
	return c
}

// assignRegisters gives each temporary its bank and register, parameters
// first. Two kinds of temporary share another's register instead of taking
// their own, and the instruction that would move between them is dropped:
//
//   - a temporary whose one definition reads a parameter shares the
//     parameter's register, because a parameter is written only at entry, so
//     the two hold the same value for the whole activation;
//   - a temporary defined once and used once, by a Copy or Bind that follows
//     its definition directly, is computed straight into the copy's
//     destination, when the defining instruction does not read that
//     destination.
func (cp *compiler) assignRegisters() {
	c, f := cp.c, cp.c.fn
	n := f.NumTemps() + 1
	writes := make([]int, n)
	for _, b := range f.Blocks() {
		for _, in := range b.Instrs() {
			if d := in.Dst(); d != ir.NoTemp && int(d) < n {
				writes[d]++
			}
			if s, isSlot := in.(*ir.Slot); isSlot && s.Slot() != ir.NoTemp && int(s.Slot()) < n {
				writes[s.Slot()] += 2
			}
		}
	}
	c.locs = make([]loc, n)
	c.types = make([]*ir.ValType, n)
	assigned := make([]bool, n)
	counts := [4]int{}
	if cp.site != nil {
		// A view's registers start where its caller's end.
		counts = cp.site.base
	}
	give := func(t ir.Temp) loc {
		ty := f.TempType(t)
		b := classOf(ty)
		c.types[t] = ty
		reg := 0
		if b != bankNone {
			reg = counts[b]
			counts[b]++
		}
		c.locs[t] = mkLoc(b, reg)
		assigned[t] = true
		return c.locs[t]
	}
	for i, p := range f.Params() {
		if p.Temp == ir.NoTemp || int(p.Temp) >= n {
			continue
		}
		if assigned[p.Temp] {
			c.params = append(c.params, c.locs[p.Temp])
			continue
		}
		if cp.site != nil {
			// A view's parameter is the register its caller's operand is
			// in, which nothing in the view writes (inlinableBody).
			c.locs[p.Temp], c.types[p.Temp], assigned[p.Temp] = cp.site.args[i], f.TempType(p.Temp), true
			c.params = append(c.params, cp.site.args[i])
			continue
		}
		c.params = append(c.params, give(p.Temp))
	}
	for _, t := range cp.answers() {
		// A view's answer, computed straight into its call's destination.
		c.locs[t], c.types[t], assigned[t] = cp.site.parent.loc(cp.site.call.Dst()), f.TempType(t), true
	}
	cp.aliased = map[ir.Instr]bool{}
	for _, b := range f.Blocks() {
		for _, in := range b.Instrs() {
			r, isRef := in.(*ir.Ref)
			if !isRef || r.Kind() != ir.RefLocal {
				continue
			}
			p, isParam := paramTemp(f, r.Sym())
			d := r.Dst()
			if !isParam || d == ir.NoTemp || int(d) >= n || int(p) >= n || assigned[d] ||
				writes[d] != 1 || writes[p] != 0 {
				continue
			}
			ty := f.TempType(d)
			if classOf(ty) != c.locs[p].bank() || c.locs[p].bank() == bankNone {
				continue
			}
			c.locs[d], c.types[d], assigned[d] = c.locs[p], ty, true
			cp.aliased[r] = true
		}
	}
	uses := make([]int, n)
	cp.uses, cp.writes = uses, writes
	var buf []ir.Temp
	for _, b := range f.Blocks() {
		for _, in := range b.Instrs() {
			buf = in.AppendUses(buf[:0])
			for _, t := range buf {
				if int(t) < n {
					uses[t]++
				}
			}
		}
		if b.Term() != nil {
			buf = b.Term().AppendUses(buf[:0])
			for _, t := range buf {
				if int(t) < n {
					uses[t]++
				}
			}
		}
	}
	for _, b := range f.Blocks() {
		instrs := b.Instrs()
		for i := 1; i < len(instrs); i++ {
			var src, dst ir.Temp
			switch mv := instrs[i].(type) {
			case *ir.Copy:
				src, dst = mv.Src(), mv.Dst()
			case *ir.Bind:
				src, dst = mv.Src(), mv.Dst()
			default:
				continue
			}
			def := instrs[i-1]
			if src == ir.NoTemp || dst == ir.NoTemp || int(src) >= n || int(dst) >= n || src == dst ||
				def.Dst() != src || assigned[src] || writes[src] != 1 || uses[src] != 1 {
				continue
			}
			if _, isRef := def.(*ir.Ref); isRef && cp.aliased[def] {
				continue
			}
			buf = def.AppendUses(buf[:0])
			readsDst := false
			for _, t := range buf {
				if t == dst {
					readsDst = true
				}
			}
			ty := f.TempType(src)
			if readsDst || classOf(ty) != classOf(f.TempType(dst)) || classOf(ty) == bankNone {
				continue
			}
			if !assigned[dst] {
				give(dst)
			}
			c.locs[src], c.types[src], assigned[src] = c.locs[dst], ty, true
			cp.aliased[instrs[i]] = true
		}
	}
	for t := 1; t < n; t++ {
		if !assigned[t] {
			give(ir.Temp(t))
		}
	}
	c.nW, c.nS, c.nR = counts[bankW], counts[bankS], counts[bankR]
	c.wordParams = len(c.params) <= 8 && len(c.params) == len(f.Params())
	for i, l := range c.params {
		if l.bank() != bankW || l.reg() != i {
			c.wordParams = false
		}
	}
}

func (cp *compiler) emit(words ...uint32) { cp.c.code = append(cp.c.code, words...) }

// op is an instruction word: the opcode in the low eight bits and its first
// operand in the other twenty-four. Every other operand is a word of its
// own. An operand past twenty-four bits is a compile panic
// (compilepanic.go), never a truncated register or table index.
func (cp *compiler) op(o opcode, a uint32) uint32 {
	if a > maxOpOperand {
		panic(fmt.Sprintf("%s's operand %d is past the %d an instruction word holds", opNames[o], a, maxOpOperand))
	}
	return uint32(o) | a<<8
}

const maxOpOperand = 1<<24 - 1

// at records the site of the instruction about to be emitted.
func (cp *compiler) at(pos ir.Pos, faults bool, handler int) {
	cp.c.sites = append(cp.c.sites, site{pc: len(cp.c.code), pos: pos, faults: faults, handler: handler})
}

func (cp *compiler) fail(pos ir.Pos, err error) {
	cp.at(pos, false, -1)
	cp.c.fails = append(cp.c.fails, err)
	cp.emit(cp.op(opFail, uint32(len(cp.c.fails)-1)))
}

// handlerIndex records in as the handler a typed opcode falls back to when
// its operand is not the shape it reads. The handler then reports the
// operand in the words the graph walker did.
func (cp *compiler) handlerIndex(in ir.Instr) uint32 {
	cp.c.irs = append(cp.c.irs, in)
	return uint32(len(cp.c.irs) - 1)
}

func (cp *compiler) viaHandler(in ir.Instr) {
	cp.c.irs = append(cp.c.irs, in)
	cp.emit(cp.op(opIR, uint32(len(cp.c.irs)-1)))
}

func (cp *compiler) str(s string) uint32 {
	if i, ok := cp.ksIndex[s]; ok {
		return i
	}
	i := uint32(len(cp.c.ks))
	cp.c.ks = append(cp.c.ks, s)
	cp.ksIndex[s] = i
	return i
}

func (cp *compiler) word(w uint64) uint32 {
	if i, ok := cp.kwIndex[w]; ok {
		return i
	}
	i := uint32(len(cp.c.kw))
	cp.c.kw = append(cp.c.kw, w)
	cp.kwIndex[w] = i
	return i
}

func (cp *compiler) loc(t ir.Temp) loc {
	if t == ir.NoTemp || int(t) >= len(cp.c.locs) {
		return mkLoc(bankNone, 0)
	}
	return cp.c.locs[t]
}

// kind is t's stored type's kind, or 0 for an untyped temporary.
func (cp *compiler) kind(t ir.Temp) ir.ValKind {
	if t == ir.NoTemp || int(t) >= len(cp.c.types) || cp.c.types[t] == nil {
		return 0
	}
	return cp.c.types[t].Kind()
}

// inBank reports whether every temporary lives in bank b.
func (cp *compiler) inBank(b bank, ts ...ir.Temp) bool {
	for _, t := range ts {
		if t == ir.NoTemp || int(t) >= len(cp.c.locs) || cp.c.locs[t].bank() != b {
			return false
		}
	}
	return true
}

// move copies src into dst, through a box when their banks differ.
func (cp *compiler) move(dst, src ir.Temp) {
	d, s := cp.loc(dst), cp.loc(src)
	switch {
	case d.bank() == bankNone:
		// Nothing to store: the destination is Unit or nothing.
		cp.emit(cp.op(opNop, 0))
	case d.bank() == s.bank() && d.bank() == bankW:
		cp.emit(cp.op(opMovW, uint32(d.reg())), uint32(s.reg()))
	case d.bank() == s.bank() && d.bank() == bankS:
		cp.emit(cp.op(opMovS, uint32(d.reg())), uint32(s.reg()))
	case d.bank() == s.bank() && d.bank() == bankR:
		cp.emit(cp.op(opMovR, uint32(d.reg())), uint32(s.reg()))
	default:
		cp.emit(cp.op(opXMov, uint32(dst)), uint32(src))
	}
}

// instr compiles one instruction.
func (cp *compiler) instr(in ir.Instr, handler int) {
	if _, isSlot := in.(*ir.Slot); isSlot || cp.isHoisted(in) {
		// A declaration: the window already holds the storage. Or a
		// constant loaded at entry.
		return
	}
	cp.at(in.Pos(), ir.InstrFaults(in).Any(), handler)
	if cp.fusedUse(in) || cp.splitUse(in) || cp.typed(in) {
		return
	}
	if n, isCall := in.(*ir.Call); isCall && cp.viewTails[n] {
		cp.c.refused = true
	}
	cp.viaHandler(in)
}

// typed emits a typed opcode for in and reports whether it did.
func (cp *compiler) typed(in ir.Instr) bool {
	switch n := in.(type) {
	case *ir.Const:
		d := cp.loc(n.Dst())
		switch {
		case d.bank() == bankNone && n.Kind() == ir.ConstUnit:
			// No storage; reading the temporary answers Unit.
			cp.emit(cp.op(opNop, 0))
			return true
		case d.bank() == bankW && n.Kind() == ir.ConstInt && cp.kind(n.Dst()) == ir.KindInt:
			if big := n.Big(); big != nil || uint64(n.Int()) == rt.BigWord {
				// The word a big Int occupies, with its value beside it:
				// nil for math.MinInt64 itself.
				var shadow any
				if big != nil {
					shadow = rt.IntFromBig(big)
				}
				cp.c.kr = append(cp.c.kr, shadow)
				cp.emit(cp.op(opLoadI, uint32(d.reg())), uint32(len(cp.c.kr)-1))
				return true
			}
			cp.emit(cp.op(opLoadW, uint32(d.reg())), cp.word(uint64(n.Int())))
			return true
		case d.bank() == bankW && n.Kind() == ir.ConstByte && cp.kind(n.Dst()) == ir.KindByte:
			cp.emit(cp.op(opLoadW, uint32(d.reg())), cp.word(uint64(uint8(n.Int()))))
			return true
		case d.bank() == bankW && n.Kind() == ir.ConstFloat && cp.kind(n.Dst()) == ir.KindFloat:
			cp.emit(cp.op(opLoadW, uint32(d.reg())), cp.word(math.Float64bits(n.Float())))
			return true
		case d.bank() == bankW && n.Kind() == ir.ConstBool && cp.kind(n.Dst()) == ir.KindBool:
			var w uint64
			if n.Bool() {
				w = 1
			}
			cp.emit(cp.op(opLoadW, uint32(d.reg())), cp.word(w))
			return true
		case d.bank() == bankS && n.Kind() == ir.ConstString && cp.kind(n.Dst()) == ir.KindString:
			cp.emit(cp.op(opLoadS, uint32(d.reg())), cp.str(n.Text()))
			return true
		}
		return false

	case *ir.Copy:
		if cp.aliased[n] {
			cp.c.sites = cp.c.sites[:len(cp.c.sites)-1]
			return true
		}
		cp.move(n.Dst(), n.Src())
		return true
	case *ir.Bind:
		if cp.aliased[n] {
			cp.c.sites = cp.c.sites[:len(cp.c.sites)-1]
			return true
		}
		cp.move(n.Dst(), n.Src())
		return true
	case *ir.Ref:
		if n.Kind() == ir.RefOnce {
			cell := cp.m.onces[n.Sym()]
			if cell == nil {
				return false
			}
			cp.c.onces = append(cp.c.onces, cell)
			cp.c.irs = append(cp.c.irs, n)
			cp.emit(cp.op(opOnce, uint32(n.Dst())), uint32(len(cp.c.onces)-1), uint32(len(cp.c.irs)-1))
			return true
		}
		if n.Kind() != ir.RefLocal {
			return false
		}
		if cp.aliased[n] {
			cp.c.sites = cp.c.sites[:len(cp.c.sites)-1]
			return true
		}
		t, isParam := paramTemp(cp.c.fn, n.Sym())
		if !isParam {
			// The handler reports the undeclared local.
			return false
		}
		cp.move(n.Dst(), t)
		return true

	case *ir.Arith:
		return cp.arith(n)

	case *ir.Compare:
		return cp.compare(n)

	case *ir.Not:
		if !cp.inBank(bankW, n.Dst(), n.Val()) || cp.kind(n.Val()) != ir.KindBool {
			return false
		}
		cp.emit(cp.op(opNot, uint32(cp.loc(n.Dst()).reg())), uint32(cp.loc(n.Val()).reg()))
		return true

	case *ir.Concat:
		if !cp.inBank(bankS, n.Dst()) || cp.kind(n.Dst()) != ir.KindString {
			return false
		}
		parts := make([]uint32, n.NumParts())
		for i := range parts {
			if !cp.inBank(bankS, n.Part(i)) || cp.kind(n.Part(i)) != ir.KindString {
				return false
			}
			parts[i] = uint32(cp.loc(n.Part(i)).reg())
		}
		cp.emit(cp.op(opConcat, uint32(cp.loc(n.Dst()).reg())), uint32(len(parts)))
		cp.emit(parts...)
		return true

	case *ir.Match:
		return cp.match(n)

	case *ir.Proj:
		if n.Kind() == ir.ProjInner {
			// A distinct in a scalar register unwraps to the same word or string.
			d, sl := cp.loc(n.Dst()), cp.loc(n.Subject())
			if (d.bank() == bankW || d.bank() == bankS) && d.bank() == sl.bank() {
				cp.move(n.Dst(), n.Subject())
				return true
			}
			return false
		}
		if !cp.inBank(bankR, n.Subject()) {
			return false
		}
		switch {
		case n.Kind() == ir.ProjPayload && n.PayloadEmbeds() == nil && n.PayloadField() == "" && n.Index() == 0:
			cp.emit(cp.op(opProjP, uint32(n.Dst())), uint32(cp.loc(n.Subject()).reg()), cp.handlerIndex(n))
			return true
		case n.Kind() == ir.ProjSlot:
			cp.emit(cp.op(opProjS, uint32(n.Dst())), uint32(cp.loc(n.Subject()).reg()), uint32(n.Index()),
				cp.handlerIndex(n))
			return true
		case (n.Kind() == ir.ProjElem || n.Kind() == ir.ProjSuffix) && n.Index() >= 0:
			// A list pattern's element or tail at a position from the front;
			// the tails counted from the back stay with the handler.
			suffix := uint32(0)
			if n.Kind() == ir.ProjSuffix {
				suffix = 1
			}
			cp.emit(cp.op(opProjL, uint32(n.Dst())), uint32(cp.loc(n.Subject()).reg()), uint32(n.Index()), suffix,
				cp.handlerIndex(n))
			return true
		case n.Kind() == ir.ProjField || n.Kind() == ir.ProjRecordField:
			cp.c.pcache = append(cp.c.pcache, atomic.Pointer[projHit]{})
			cp.emit(cp.op(opProjF, uint32(n.Dst())), uint32(cp.loc(n.Subject()).reg()), cp.str(n.Name()),
				cp.handlerIndex(n), uint32(len(cp.c.pcache)-1))
			return true
		}
		return false

	case *ir.Make:
		return cp.make(n)

	case *ir.Call:
		return cp.call(n)
	}
	return false
}

func (cp *compiler) arith(n *ir.Arith) bool {
	operands := []ir.Temp{n.Dst(), n.Lhs()}
	if !n.Op().Unary() {
		operands = append(operands, n.Rhs())
	}
	if !cp.inBank(bankW, operands...) {
		return false
	}
	for _, t := range operands {
		want := ir.KindInt
		if n.Domain() == ir.DomainFloat {
			want = ir.KindFloat
		}
		if cp.kind(t) != want {
			return false
		}
	}
	var o opcode
	wraps := n.Overflow() == ir.OverflowWraps
	switch n.Domain() {
	case ir.DomainInt:
		switch n.Op() {
		case ir.OpAdd:
			o = opAddI
			if wraps {
				o = opAddIW
			}
		case ir.OpSub:
			o = opSubI
			if wraps {
				o = opSubIW
			}
		case ir.OpMul:
			o = opMulI
			if wraps {
				o = opMulIW
			}
		case ir.OpDiv:
			o = opDivI
		case ir.OpRem:
			o = opRemI
		case ir.OpNeg:
			o = opNegI
			if wraps {
				o = opNegIW
			}
		case ir.OpAnd:
			o = opAndI
		case ir.OpOr:
			o = opOrI
		case ir.OpXor:
			o = opXorI
		case ir.OpNot:
			o = opNotI
		case ir.OpShl:
			o = opShlI
		case ir.OpShr:
			o = opShrI
		default:
			return false
		}
	case ir.DomainFloat:
		switch n.Op() {
		case ir.OpAdd:
			o = opAddF
		case ir.OpSub:
			o = opSubF
		case ir.OpMul:
			o = opMulF
		case ir.OpDiv:
			o = opDivF
		case ir.OpRem:
			o = opRemF
		case ir.OpNeg:
			o = opNegF
		default:
			return false
		}
	default:
		return false
	}
	cp.emit(cp.op(o, uint32(cp.loc(n.Dst()).reg())), uint32(cp.loc(n.Lhs()).reg()))
	if !n.Op().Unary() {
		cp.emit(uint32(cp.loc(n.Rhs()).reg()))
	}
	return true
}

func (cp *compiler) compare(n *ir.Compare) bool {
	o, cond, ok := cp.compareOp(n)
	if !ok {
		return false
	}
	cp.emit(cp.op(o, uint32(cp.loc(n.Dst()).reg())), uint32(cp.loc(n.Lhs()).reg()),
		uint32(cp.loc(n.Rhs()).reg()), cond)
	return true
}

// branchCompare is the Int or Float comparison b's branch tests, when the
// comparison is b's last instruction and its answer is read by the branch
// alone: the branch compiles to opBrCmpI or opBrCmpF, which compares and
// jumps in one dispatch, and the comparison compiles to nothing.
func (cp *compiler) branchCompare(b *ir.Block) *ir.Compare {
	br, isBranch := b.Term().(*ir.Branch)
	instrs := b.Instrs()
	if !isBranch || len(instrs) == 0 {
		return nil
	}
	n, isCompare := instrs[len(instrs)-1].(*ir.Compare)
	t := br.Cond()
	if !isCompare || n.Dst() != t || int(t) >= len(cp.uses) || cp.uses[t] != 1 || cp.writes[t] != 1 {
		return nil
	}
	if o, _, ok := cp.compareOp(n); !ok || (o != opCmpI && o != opCmpF) {
		return nil
	}
	return n
}

// compareOp is the typed opcode and condition n compiles to.
func (cp *compiler) compareOp(n *ir.Compare) (opcode, uint32, bool) {
	if n.Ranked() || !cp.inBank(bankW, n.Dst()) || cp.kind(n.Dst()) != ir.KindBool {
		return 0, 0, false
	}
	var cond uint32
	switch n.Op() {
	case ir.OpEq:
		cond = condEq
	case ir.OpNe:
		cond = condNe
	case ir.OpLt:
		cond = condLt
	case ir.OpLe:
		cond = condLe
	case ir.OpGt:
		cond = condGt
	case ir.OpGe:
		cond = condGe
	default:
		return 0, 0, false
	}
	lk, rk := cp.kind(n.Lhs()), cp.kind(n.Rhs())
	var o opcode
	switch {
	case n.Shape() == ir.ValInt && lk == ir.KindInt && rk == ir.KindInt && cp.inBank(bankW, n.Lhs(), n.Rhs()):
		o = opCmpI
	case n.Shape() == ir.ValFloat && lk == ir.KindFloat && rk == ir.KindFloat && cp.inBank(bankW, n.Lhs(), n.Rhs()):
		o = opCmpF
	case n.Shape() == ir.ValString && lk == ir.KindString && rk == ir.KindString && cp.inBank(bankS, n.Lhs(), n.Rhs()) &&
		(cond == condEq || cond == condNe):
		o = opEqS
	case n.Shape() == ir.ValBool && lk == ir.KindBool && rk == ir.KindBool && cp.inBank(bankW, n.Lhs(), n.Rhs()) &&
		(cond == condEq || cond == condNe):
		o = opEqW
	case n.Shape() == ir.ValBool && lk == ir.KindBool && rk == ir.KindBool && cp.inBank(bankW, n.Lhs(), n.Rhs()):
		// A Bool's word is 0 or 1, so False orders before True as an Int.
		o = opCmpI
	default:
		return 0, 0, false
	}
	return o, cond, true
}

func (cp *compiler) match(n *ir.Match) bool {
	if !n.Answers() || !cp.inBank(bankW, n.Dst()) || cp.kind(n.Dst()) != ir.KindBool {
		return false
	}
	d := uint32(cp.loc(n.Dst()).reg())
	switch n.Kind() {
	case ir.MatchLit:
		sk, lk := cp.kind(n.Subject()), cp.kind(n.Arg())
		switch {
		case sk == lk && (sk == ir.KindInt || sk == ir.KindBool || sk == ir.KindByte) &&
			cp.inBank(bankW, n.Subject(), n.Arg()):
			// rt.Equal on two Ints, two Bools or two Bytes is identity.
			cp.emit(cp.op(opEqW, d), uint32(cp.loc(n.Subject()).reg()), uint32(cp.loc(n.Arg()).reg()), condEq)
			return true
		case sk == ir.KindString && lk == ir.KindString && cp.inBank(bankS, n.Subject(), n.Arg()):
			cp.emit(cp.op(opEqS, d), uint32(cp.loc(n.Subject()).reg()), uint32(cp.loc(n.Arg()).reg()), condEq)
			return true
		}
	case ir.MatchVariant:
		if n.Embeds() != nil || !cp.inBank(bankR, n.Subject()) {
			return false
		}
		cp.emit(cp.op(opMatchV, d), uint32(cp.loc(n.Subject()).reg()), cp.str(n.Sym().Name()), cp.str(n.Variant()),
			cp.handlerIndex(n))
		return true
	case ir.MatchListLen, ir.MatchListMin:
		if !cp.inBank(bankR, n.Subject()) {
			return false
		}
		min := uint32(0)
		if n.Kind() == ir.MatchListMin {
			min = 1
		}
		cp.emit(cp.op(opMatchL, d), uint32(cp.loc(n.Subject()).reg()), uint32(n.Arity()), min, cp.handlerIndex(n))
		return true
	}
	return false
}

// call compiles a direct call to a function this program retains, when every
// argument already lives in the bank its parameter does, and a call through a
// function value or a dispatched call to opCallV (valuecall.go). Every other
// call (crossing into Go and bound to nothing, unresolved, or one whose
// arguments change bank) runs through the handler over boxed operands.
func (cp *compiler) call(n *ir.Call) bool {
	switch n.Form() {
	case ir.CalleeIndirect, ir.CalleeDispatched:
		return cp.valueCall(n)
	case ir.CalleeBound:
		// Only an abstract body holds one, which the effect walk reads and
		// no machine runs (ir.Module.SetAbstract).
		cp.fail(n.Pos(), errBoundCall(cp.c.fn, n))
		return true
	case ir.CalleeDirect:
	default:
		return false
	}
	if n.Crosses() {
		return cp.hostCall(n)
	}
	if cp.hostCall(n) {
		// A call of a function whose whole body is one crossing.
		return true
	}
	callee, err := cp.m.resolveFunc(n.Callee(), cp.c.fn.Name())
	if err != nil {
		return false
	}
	banks := paramBanks(callee)
	if len(banks) != n.NumArgs() {
		return false
	}
	args := make([]uint32, n.NumArgs())
	for i := range args {
		a := cp.loc(n.Arg(i))
		if a.bank() != banks[i] {
			return false
		}
		args[i] = uint32(a)
	}
	if cp.viewTails[n] {
		if cp.switchCall(n, cp.m.slotFor(callee).f, args) {
			return true
		}
		// A view's tail call: its caller makes it, as the callee's own
		// would make the target its caller's callee.
		cp.emit(cp.op(opTailV, 0), cp.calleeIndex(callee), uint32(len(args)))
		cp.emit(args...)
		mv := uint32(0)
		if ms := cp.moves[n]; len(ms) > 0 {
			cp.c.moves = append(cp.c.moves, movesOf(ms))
			mv = uint32(len(cp.c.moves))
		}
		cp.emit(mv)
		return true
	}
	if g := cp.plans[n]; g != nil {
		if cp.inlineCall(n, g, args) {
			return true
		}
		for i := range args {
			if cp.c.packed != nil && cp.c.packed[n.Arg(i)].kind != packNone {
				// An operand fused for the view that did not compile: the
				// handler rebuilds it for the call (readPacked).
				return false
			}
		}
	}
	idx := cp.calleeIndex(callee)
	o := opCall
	if cp.c.tails[n] {
		o = opTail
	}
	ms := cp.moves[n]
	mv := -1
	if len(ms) > 0 {
		o += opCallO - opCall
		cp.c.moves = append(cp.c.moves, movesOf(ms))
		mv = len(cp.c.moves) - 1
	}
	if plan, ok := cp.loopPlanOf(n, callee, args); ok {
		plan.moves = mv + 1
		cp.c.loops = append(cp.c.loops, plan)
		cp.emit(cp.op(opLoop, uint32(len(cp.c.loops)-1)))
		// The tail call a test body makes instead, at the same site.
		st := cp.c.sites[len(cp.c.sites)-1]
		cp.at(st.pos, st.faults, st.handler)
	}
	cp.emit(cp.op(o, uint32(n.Dst())), idx, uint32(len(args)))
	cp.emit(args...)
	if mv >= 0 {
		cp.emit(uint32(mv))
	}
	return true
}

// calleeIndex is callee's entry in the code's callee table.
func (cp *compiler) calleeIndex(callee *ir.Func) uint32 {
	idx, ok := cp.calleeI[callee]
	if !ok {
		idx = uint32(len(cp.c.callees))
		cp.c.callees = append(cp.c.callees, cp.m.slotFor(callee))
		cp.calleeI[callee] = idx
	}
	return idx
}

// hostCall is one opHost site: the call, what it lands on (an intrinsic,
// else a bound adapter), the crossing's name, the operands it reads and the
// register its result goes to.
type hostCall struct {
	call *ir.Call
	intr hostFn
	fn   hostadapt.Func
	name string
	args []ir.Temp
	dst  ir.Temp
	// fast is an opHostM crossing's fast path (optionfuse.go), and inLoop
	// says the dispatch loop runs it, a read of the value's storage
	// (frame.readFused).
	fast   fastPath
	inLoop bool
	// regs is the adapter's register form the crossing runs through, its
	// operands and its answer in registers (hostSlots), or nil for one
	// that runs the adapter over boxed values.
	regs *hostadapt.Regs
	// direct says every operand's register holds it as its slot does
	// (compiler.directSlots).
	direct bool
	// whole says the destination keeps the register form's answer whole,
	// built from its parts (compiler.regsAt).
	whole bool
	// inPlace is the in-place form of a crossing that may write its owned
	// receiver (inplace.go), which runs when the activation owns the
	// parameters in need; nil for any other crossing.
	inPlace hostFn
	need    uint64
}

// hostCall compiles a crossing into opHost, which calls what the crossing
// lands on with no lookup: the intrinsic of its name, else the bound adapter
// that answers it. n is the crossing, or a call of a function whose whole
// body is one (hostSite). A name neither answers runs through the handler,
// which reports it.
func (cp *compiler) hostCall(n *ir.Call) bool {
	site, args, ok := cp.hostSite(n)
	if !ok {
		return false
	}
	name := site.Callee().Name()
	h := hostCall{call: site, name: name, args: args, dst: n.Dst()}
	if h.intr = cp.m.hosts[name].fn; h.intr == nil {
		fn, err := cp.m.adapter(name)
		if err != nil || fn == nil {
			return false
		}
		h.fn = fn
	}
	if need, takes := cp.takes[n]; takes && h.intr != nil {
		h.inPlace, h.need = inPlaceHost(name), need
	}
	if h.intr == nil {
		cp.bindRegs(&h, false)
	}
	cp.c.hostCalls = append(cp.c.hostCalls, h)
	cp.emit(cp.op(opHost, uint32(len(cp.c.hostCalls)-1)))
	return true
}

// hostSite is the crossing call n compiles to and the caller's operands it
// reads: n itself when it crosses, or the one crossing the whole body of
// the function n calls is.
//
// Such a body is one crossing over the function's own parameters, returned
// as it is, and the call compiles into that crossing at the call site:
// opHost reading the caller's arguments, with no activation for the callee.
// `String.split<String>`'s instance is one: its body is `M.split_in(separator,
// s)`, String's host fn with the parameters swapped, and so is
// `Bytes.index_of`, over its private `index_of_from`. Without it each such
// call costs an activation and two more instructions than the crossing it
// forwards to. A fault the crossing raises is reported at the call. The
// crossing must land on an adapter, not an intrinsic.
//
// A tail call in a function with deferred calls keeps its transfer, since the
// transfer runs those calls before the callee and the crossing would run
// them after.
func (cp *compiler) hostSite(n *ir.Call) (*ir.Call, []ir.Temp, bool) {
	if n.Form() != ir.CalleeDirect {
		return nil, nil, false
	}
	if n.Crosses() {
		args := make([]ir.Temp, n.NumArgs())
		for i := range args {
			args[i] = n.Arg(i)
		}
		return n, args, true
	}
	if cp.c.tails[n] && funcDefers(cp.c.fn) {
		return nil, nil, false
	}
	callee, err := cp.m.resolveFunc(n.Callee(), cp.c.fn.Name())
	if err != nil {
		return nil, nil, false
	}
	blocks := callee.Blocks()
	if len(blocks) != 1 || len(callee.Params()) != n.NumArgs() {
		return nil, nil, false
	}
	// param is the caller's argument each of the callee's temporaries holds:
	// a parameter's own, or a local read of a parameter.
	param := map[ir.Temp]ir.Temp{}
	bySym := map[*ir.Symbol]ir.Temp{}
	for i, p := range callee.Params() {
		param[p.Temp] = n.Arg(i)
		if p.Sym != nil {
			bySym[p.Sym] = n.Arg(i)
		}
	}
	var inner *ir.Call
	result := map[ir.Temp]bool{}
	for _, in := range blocks[0].Instrs() {
		switch x := in.(type) {
		case *ir.Slot:
		case *ir.Ref:
			arg, isParam := bySym[x.Sym()]
			if inner != nil || x.Kind() != ir.RefLocal || !isParam {
				return nil, nil, false
			}
			param[x.Dst()] = arg
		case *ir.Call:
			if inner != nil || x.Form() != ir.CalleeDirect || !x.Crosses() {
				return nil, nil, false
			}
			inner = x
			result[x.Dst()] = true
		case *ir.Copy:
			if !result[x.Src()] {
				return nil, nil, false
			}
			result[x.Dst()] = true
		default:
			return nil, nil, false
		}
	}
	ret, isRet := blocks[0].Term().(*ir.Return)
	if inner == nil || !isRet || ret.Ctl() != ir.CtlNone || !ret.HasVal() || !result[ret.Val()] {
		return nil, nil, false
	}
	if cp.m.hosts[inner.Callee().Name()].fn != nil {
		return nil, nil, false
	}
	args := make([]ir.Temp, inner.NumArgs())
	for i := range args {
		arg, isParam := param[inner.Arg(i)]
		if !isParam {
			return nil, nil, false
		}
		args[i] = arg
	}
	return inner, args, true
}

// needsExitHooks reports whether f registers deferred calls or rebinds the
// Context, whose activation runs exit hooks (code.guard).
func needsExitHooks(f *ir.Func) bool {
	for _, b := range f.Blocks() {
		for _, in := range b.Instrs() {
			switch n := in.(type) {
			case *ir.Defer:
				return true
			case *ir.Store:
				if n.Kind() == ir.StoreContext {
					return true
				}
			}
		}
	}
	return false
}

// funcDefers reports whether f registers a deferred call anywhere.
func funcDefers(f *ir.Func) bool {
	for _, b := range f.Blocks() {
		for _, in := range b.Instrs() {
			if _, isDefer := in.(*ir.Defer); isDefer {
				return true
			}
		}
	}
	return false
}

// term compiles a block's terminator. cmp is the comparison its branch
// tests in the same dispatch (branchCompare), or nil.
func (cp *compiler) term(b *ir.Block, cmp *ir.Compare) {
	f := cp.c.fn
	switch t := b.Term().(type) {
	case nil:
		cp.fail(f.Pos(), fmt.Errorf("vm: %s: %s has no terminator", f.Name(), b.ID()))
	case *ir.Jump:
		cp.at(t.Pos(), false, -1)
		cp.emit(cp.op(opJmp, 0), uint32(t.Target()))
		cp.patches = append(cp.patches, len(cp.c.code)-1)
	case *ir.Branch:
		cp.at(t.Pos(), false, -1)
		if cmp != nil {
			o, cond, _ := cp.compareOp(cmp)
			if o == opCmpF {
				o = opBrCmpF
			} else {
				o = opBrCmpI
			}
			cp.emit(cp.op(o, cond), uint32(cp.loc(cmp.Lhs()).reg()), uint32(cp.loc(cmp.Rhs()).reg()),
				uint32(t.IfTrue()), uint32(t.IfFalse()))
			cp.patches = append(cp.patches, len(cp.c.code)-2, len(cp.c.code)-1)
			return
		}
		if cp.inBank(bankW, t.Cond()) && cp.kind(t.Cond()) == ir.KindBool {
			cp.emit(cp.op(opBr, uint32(cp.loc(t.Cond()).reg())))
		} else {
			cp.emit(cp.op(opBrX, uint32(t.Cond())))
		}
		cp.emit(uint32(t.IfTrue()), uint32(t.IfFalse()))
		cp.patches = append(cp.patches, len(cp.c.code)-2, len(cp.c.code)-1)
		if opcode(cp.c.code[len(cp.c.code)-3]&0xff) == opBrX {
			cp.emit(uint32(b.ID()))
		}
	case *ir.Return:
		cp.at(t.Pos(), false, -1)
		if cp.leave(t) {
			return
		}
		switch {
		case t.Ctl() != ir.CtlNone:
			// A signaling callback's control return: the outcome and its
			// value travel boxed to the driver that called the callback.
			cp.c.ctls = append(cp.c.ctls, t)
			cp.emit(cp.op(opRetCtl, uint32(len(cp.c.ctls)-1)))
		case !t.HasVal():
			cp.emit(cp.op(opRetU, 0))
		case cp.split != nil && cp.split[t.Val()] != nil:
			cp.emit(cp.op(opRetP, uint32(t.Val())))
		case cp.retWrap[t.Val()] != ir.NoTemp:
			// A Some or an Ok of a split tuple, returned as the tuple's
			// parts (wrappedReturns).
			cp.emit(cp.op(opRetP, uint32(cp.retWrap[t.Val()])))
		case cp.c.packed != nil && cp.c.packed[t.Val()].wrap != nil:
			// A return slot carrying a Some or an Ok of a tuple in parts.
			cp.emit(cp.op(opRetP, uint32(t.Val())))
		default:
			cp.emit(cp.op(opRet, uint32(t.Val())))
		}
	default:
		cp.fail(f.Pos(), fmt.Errorf("vm: %s: %s ends in %s, which this machine does not run",
			f.Name(), b.ID(), b.Term()))
	}
}

// Disassemble is the bytecode of the function named name in this machine's
// entry module, compiled as a call would compile it, for a test or a
// diagnostic that reads what the compiler produced.
func (m *Machine) Disassemble(name string) (string, error) {
	if m.mod == nil {
		return "", fmt.Errorf("vm: %s is not a function this module retained: the machine has no entry module", name)
	}
	var found *ir.Func
	for _, f := range m.mod.Funcs() {
		if f.Name() == name {
			if found != nil {
				return "", fmt.Errorf("vm: %s names two of this module's declarations", name)
			}
			found = f
		}
	}
	if found == nil {
		return "", fmt.Errorf("vm: %s is not a function this module retained", name)
	}
	return m.codeOf(m.slotFor(found)).String(), nil
}

var opNames = [...]string{
	opNop: "nop", opLoadW: "loadw", opLoadS: "loads", opLoadR: "loadr", opLoadI: "loadi", opOnce: "once",
	opMovW: "movw", opMovS: "movs", opMovR: "movr", opXMov: "xmov",
	opAddI: "addi", opSubI: "subi", opMulI: "muli", opDivI: "divi", opRemI: "remi", opNegI: "negi",
	opAddIW: "addiw", opSubIW: "subiw", opMulIW: "muliw", opNegIW: "negiw",
	opAndI: "andi", opOrI: "ori", opXorI: "xori", opNotI: "noti", opShlI: "shli", opShrI: "shri",
	opAddF: "addf", opSubF: "subf", opMulF: "mulf", opDivF: "divf", opNegF: "negf", opRemF: "remf",
	opCmpI: "cmpi", opCmpF: "cmpf", opEqS: "eqs", opEqW: "eqw", opNot: "not", opConcat: "concat",
	opMatchV: "matchv", opProjP: "projp", opProjF: "projf", opMake: "make", opUpdate: "update",
	opCall: "call", opTail: "tail", opJmp: "jmp", opBr: "br", opBrX: "brx",
	opRet: "ret", opRetU: "retu", opRetCtl: "retctl", opIR: "ir", opHost: "host", opFail: "fail",
	opHostM: "hostm", opTagIs: "tagis", opProjM: "projm", opTryM: "trym", opProjS: "projs", opRetP: "retp", opDefaultM: "defaultm",
	opBrCmpI: "brcmpi", opBrCmpF: "brcmpf", opUpdateIn: "must update", opCallO: "must call", opTailO: "must tail", opLoop: "loop",
	opMatchL: "matchl", opProjL: "projl", opCallV: "callv",
	opStmt: "stmt", opPC: "pc", opTap: "tap", opEnter: "enter", opInline: "inline", opLeave: "leave", opTailV: "tailv", opSwitch: "switch",
}

// String disassembles c, one instruction per line: its offset, opcode, the
// word-0 operand and the operand words, and for an instruction run by its
// handler, the instruction. The site table delimits instructions, so the
// listing needs no per-opcode length.
func (c *code) String() string {
	var b strings.Builder
	fmt.Fprintf(&b, "%s: %d word, %d str, %d ref registers\n", c.fn.Name(), c.nW, c.nS, c.nR)
	for i, st := range c.sites {
		end := len(c.code)
		if i+1 < len(c.sites) {
			end = c.sites[i+1].pc
		}
		if st.pc >= end {
			continue
		}
		ins := c.code[st.pc]
		fmt.Fprintf(&b, "%4d  %-7s %d", st.pc, opNames[ins&0xff], ins>>8)
		for _, w := range c.code[st.pc+1 : end] {
			fmt.Fprintf(&b, " %d", w)
		}
		switch opcode(ins & 0xff) {
		case opIR:
			fmt.Fprintf(&b, "  ; %s", c.irs[ins>>8])
		case opHost, opHostM:
			fmt.Fprintf(&b, "  ; %s", c.hostCalls[ins>>8].call)
			if c.hostCalls[ins>>8].inLoop {
				b.WriteString(", read in the loop")
			}
		case opCallV:
			fmt.Fprintf(&b, "  ; %s", c.vcalls[ins>>8].call)
		case opLoop:
			fmt.Fprintf(&b, "  ; %s", c.loops[ins>>8])
		case opInline, opSwitch:
			v := c.views[ins>>8]
			fmt.Fprintf(&b, "  ; %s = %s, compiled in\n", v.dst, v.fn.Name())
			for _, line := range strings.SplitAfter(strings.TrimSuffix(v.String(), "\n"), "\n") {
				b.WriteString("        | " + line)
			}
		}
		b.WriteString("\n")
	}
	return b.String()
}
